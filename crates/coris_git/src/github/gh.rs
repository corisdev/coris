//! The process: every way `gh` is run, and what its end means
//! (contracts/gh.md). No shell, outside the user's folders, no prompt; the
//! login stays with `gh`, and nothing of a request or an answer is logged.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::merge::Refused;

/// How long `gh` gets.
const LIMIT: Duration = Duration::from_secs(20);

/// Set for `gh`: no questions, no notices, no colours.
const SET: &[(&str, &str)] = &[
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1"),
    ("GH_SPINNER_DISABLED", "1"),
    ("GH_PAGER", "cat"),
    ("NO_COLOR", "1"),
];

/// Taken out: they would change what is asked or how it is written.
const UNSET: &[&str] = &[
    "GH_REPO",
    "GH_HOST",
    "GH_DEBUG",
    "DEBUG",
    "GH_FORCE_TTY",
    "CLICOLOR_FORCE",
];

/// Why a read brought nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    NoGh,
    NotSignedIn {
        host: String,
    },
    Offline,
    /// Too many requests: until then (Unix milliseconds), if GitHub said.
    Limit {
        until: Option<u64>,
    },
    /// One line of `gh` or GitHub.
    Failed(String),
}

/// GitHub's command line tool, as found on the user's `PATH`.
#[derive(Debug)]
pub struct Gh {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    dir: PathBuf,
    limit: Duration,
    version: OnceLock<Option<(u32, u32)>>,
}

/// How a run ended.
struct Ended {
    code: Option<i32>,
    stderr: String,
}

impl Gh {
    /// `program` with the login environment, run in `dir`, a folder of
    /// Coris's own.
    pub fn new(program: PathBuf, env: &[(OsString, OsString)], dir: PathBuf) -> Gh {
        let set = |key: &OsStr| SET.iter().any(|(k, _)| key == OsStr::new(k));
        let unset = |key: &OsStr| UNSET.iter().any(|k| key == OsStr::new(k));
        let mut env: Vec<_> = env
            .iter()
            .filter(|(key, _)| !set(key) && !unset(key))
            .cloned()
            .collect();
        env.extend(SET.iter().map(|(k, v)| (k.into(), v.into())));
        Gh {
            program,
            env,
            dir,
            limit: LIMIT,
            version: OnceLock::new(),
        }
    }

    /// With another time limit, for tests.
    pub fn with_limit(mut self, limit: Duration) -> Gh {
        self.limit = limit;
        self
    }

    /// Runs `gh` and gives its output to `read`, on a thread of its own.
    fn run<T: Send + 'static>(
        &self,
        args: &[&str],
        input: Option<&[u8]>,
        read: impl FnOnce(&mut dyn Read) -> T + Send + 'static,
    ) -> Result<(T, Ended), Trouble> {
        let failed = |e: std::io::Error| Trouble::Failed(e.to_string());
        let mut child = Command::new(&self.program)
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Trouble::NoGh,
                _ => failed(e),
            })?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let out = std::thread::spawn(move || {
            let mut stdout = stdout?;
            let read = read(&mut stdout);
            // What was not read must not block it.
            std::io::copy(&mut stdout, &mut std::io::sink()).ok();
            Some(read)
        });
        let err = std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(err) = stderr {
                err.take(64 * 1024).read_to_end(&mut text).ok();
            }
            String::from_utf8_lossy(&text).into_owned()
        });
        // A query fits in the pipe, so this does not wait for `gh`. One that
        // ended before it read says why below.
        if let Some(input) = input
            && let Some(mut pipe) = child.stdin.take()
        {
            pipe.write_all(input).ok();
        }
        let deadline = Instant::now() + self.limit;
        let status = loop {
            match child.try_wait().map_err(failed)? {
                Some(status) => break status,
                None if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                None => {
                    child.kill().ok();
                    child.wait().ok();
                    return Err(Trouble::Failed("gh did not answer".into()));
                }
            }
        };
        let gone = || Trouble::Failed("gh did not answer".into());
        let ended = Ended {
            code: status.code(),
            stderr: err.join().unwrap_or_default(),
        };
        let read = out.join().ok().flatten().ok_or_else(gone)?;
        Ok((read, ended))
    }

    /// Asks GitHub's GraphQL interface of `host`. The query and what it is
    /// about go in through standard input, not through the arguments. What
    /// this login cannot see is null in the answer.
    pub(super) fn graphql(
        &self,
        host: &str,
        query: &str,
        variables: Value,
    ) -> Result<Value, Trouble> {
        let args = ["api", "-i", "--hostname", host, "graphql", "--input", "-"];
        let input = json!({ "query": query, "variables": variables }).to_string();
        let (out, ended) = self.run(&args, Some(input.as_bytes()), read_all)?;
        answer(host, &out, &ended, now())
    }

    /// Sends a request that changes something, once. `field` is where its
    /// answer stands.
    pub(super) fn mutate(
        &self,
        host: &str,
        query: &str,
        field: &str,
        variables: Value,
    ) -> Result<(), Refused> {
        let args = ["api", "-i", "--hostname", host, "graphql", "--input", "-"];
        let input = json!({ "query": query, "variables": variables }).to_string();
        let (out, ended) =
            self.run(&args, Some(input.as_bytes()), read_all)
                .map_err(|trouble| match trouble {
                    Trouble::NoGh => Refused::No(trouble),
                    _ => Refused::Lost(trouble),
                })?;
        changed(host, field, &out, &ended, now())
    }

    /// Asks for `path` of GitHub's REST interface.
    pub(super) fn rest<T: Send + 'static>(
        &self,
        host: &str,
        path: &str,
        read: impl FnOnce(&mut dyn Read) -> T + Send + 'static,
    ) -> Result<T, Trouble> {
        let mut args = vec!["api", "--hostname", host];
        if self.refuses_colours() {
            args.push("--allow-escape-sequences");
        }
        args.push(path);
        let (read, ended) = self.run(&args, None, read)?;
        match ended.code {
            Some(0) => Ok(read),
            _ => Err(no_answer(host, &ended)),
        }
    }

    /// `gh` does not write colours of an answer from 2.97 on, unless told
    /// to (research R5).
    fn refuses_colours(&self) -> bool {
        let version = self.version.get_or_init(|| {
            let (out, _) = self.run(&["--version"], None, read_all).ok()?;
            let mut parts = out.strip_prefix("gh version ")?.split('.');
            Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
        });
        version.is_none_or(|v| v >= (2, 97))
    }
}

fn read_all(out: &mut dyn Read) -> String {
    let mut bytes = Vec::new();
    out.read_to_end(&mut bytes).ok();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What an ended `gh api -i` brought: the body first, then its exit.
fn answer(host: &str, out: &str, ended: &Ended, now: u64) -> Result<Value, Trouble> {
    if ended.code == Some(4) {
        return Err(no_answer(host, ended));
    }
    let Some((head, body)) = split_head(out) else {
        return Err(no_answer(host, ended));
    };
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let header = |name: &str| {
        head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let errors = body["errors"].as_array();
    let limited = errors
        .into_iter()
        .flatten()
        .any(|e| e["type"] == "RATE_LIMITED");
    let after = header("Retry-After").and_then(|s| s.parse::<u64>().ok());
    let none_left = header("X-RateLimit-Remaining") == Some("0");
    if limited || (matches!(status, 403 | 429) && (after.is_some() || none_left)) {
        let reset = header("X-RateLimit-Reset").and_then(|s| s.parse::<u64>().ok());
        let until = after
            .map(|s| now + s * 1000)
            .or(reset.filter(|_| none_left || limited).map(|s| s * 1000));
        return Err(Trouble::Limit { until });
    }
    if status == 401 {
        return Err(Trouble::NotSignedIn { host: host.into() });
    }
    if body["data"].is_object() {
        return Ok(body["data"].clone());
    }
    let said = errors
        .and_then(|e| e.first())
        .and_then(|e| e["message"].as_str())
        .or_else(|| body["message"].as_str());
    match said {
        Some(message) => Err(Trouble::Failed(first_line(message))),
        None => Err(no_answer(host, ended)),
    }
}

/// What became of a change. Only what GitHub itself refuses is known not to
/// have happened: without its word the change may have gone through.
fn changed(host: &str, field: &str, out: &str, ended: &Ended, now: u64) -> Result<(), Refused> {
    let (head, body) = split_head(out).unwrap_or_default();
    let body: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if !body["data"][field].is_null() {
        return Ok(());
    }
    let error = body["errors"][0]["message"].as_str();
    let client_error = head
        .split_whitespace()
        .nth(1)
        .is_some_and(|s| s.starts_with('4'));
    let trouble = match (answer(host, out, ended, now), error) {
        // An answer with errors only, beside an empty field.
        (Ok(_), Some(error)) => Trouble::Failed(first_line(error)),
        (Ok(_), None) => return Err(Refused::Lost(Trouble::Failed("GitHub said nothing".into()))),
        (Err(trouble), _) => trouble,
    };
    let known = error.is_some()
        || client_error
        || matches!(trouble, Trouble::NotSignedIn { .. } | Trouble::Limit { .. });
    Err(if known {
        Refused::No(trouble)
    } else {
        Refused::Lost(trouble)
    })
}

/// The headers `-i` writes before the body.
fn split_head(out: &str) -> Option<(&str, &str)> {
    if !out.starts_with("HTTP/") {
        return None;
    }
    let crlf = out.split_once("\r\n\r\n");
    crlf.or_else(|| out.split_once("\n\n"))
}

/// `gh` ended without an answer of GitHub.
fn no_answer(host: &str, ended: &Ended) -> Trouble {
    let said = ended.stderr.trim();
    let offline = [
        "error connecting to",
        "dial tcp",
        "no such host",
        "connection re",
        "network is",
        "i/o timeout",
    ];
    if ended.code == Some(4) || said.contains("(HTTP 401)") {
        Trouble::NotSignedIn { host: host.into() }
    } else if offline.iter().any(|o| said.contains(o)) {
        Trouble::Offline
    } else if said.is_empty() {
        Trouble::Failed("gh ended without an answer".into())
    } else {
        Trouble::Failed(first_line(said))
    }
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    line.chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(out: &str, code: i32, stderr: &str) -> Result<Value, Trouble> {
        let ended = Ended {
            code: Some(code),
            stderr: stderr.into(),
        };
        answer("github.com", out, &ended, 1_000)
    }

    fn failed(text: &str) -> Result<Value, Trouble> {
        Err(Trouble::Failed(text.into()))
    }

    #[test]
    fn a_body_with_data_is_read_whatever_the_exit() {
        let out = "HTTP/2.0 200 OK\r\nX: y\r\n\r\n{\"data\":{\"a\":1,\"b\":null},\"errors\":[{\"type\":\"NOT_FOUND\",\"message\":\"no b\"}]}";
        assert_eq!(read(out, 1, "gh: no b").unwrap()["a"], 1);
    }

    #[test]
    fn each_other_end_is_told_apart() {
        let none = Err(Trouble::NotSignedIn {
            host: "github.com".into(),
        });
        assert_eq!(read("", 4, "To get started with GitHub CLI"), none);
        assert_eq!(
            read(
                "HTTP/2.0 401 Unauthorized\r\n\r\n{\"message\":\"Bad credentials\"}",
                1,
                ""
            ),
            none
        );
        assert_eq!(
            read(
                "",
                1,
                "error connecting to api.github.com\ncheck your internet connection"
            ),
            Err(Trouble::Offline)
        );
        assert_eq!(read("", 1, "first\nsecond"), failed("first"));
        assert_eq!(read("", 1, ""), failed("gh ended without an answer"));
        assert_eq!(
            read(
                "HTTP/2.0 200 OK\r\n\r\n{\"errors\":[{\"message\":\"Field 'x' doesn't exist\"}]}",
                1,
                ""
            ),
            failed("Field 'x' doesn't exist")
        );
        assert_eq!(
            read("HTTP/2.0 502 Bad Gateway\n\n<html>", 1, "gh: HTTP 502"),
            failed("gh: HTTP 502")
        );
    }

    #[test]
    fn a_change_is_refused_only_by_a_word_of_github() {
        let end = |out: &str, code, stderr: &str| {
            let ended = Ended {
                code: Some(code),
                stderr: stderr.into(),
            };
            changed("github.com", "merge", out, &ended, 1_000)
        };
        let no = |text: &str| Err(Refused::No(Trouble::Failed(text.into())));
        let lost = |text: &str| Err(Refused::Lost(Trouble::Failed(text.into())));
        let ok = "HTTP/2.0 200 OK\r\n\r\n";
        assert_eq!(
            end(&format!("{ok}{{\"data\":{{\"merge\":{{}}}}}}"), 0, ""),
            Ok(())
        );
        let refused = "{\"data\":{\"merge\":null},\"errors\":[{\"message\":\"Pull request is in clean status\"}]}";
        assert_eq!(
            end(&format!("{ok}{refused}"), 1, "gh: Pull"),
            no("Pull request is in clean status")
        );
        assert_eq!(
            end("HTTP/2.0 403 Forbidden\r\n\r\n{\"message\":\"no\"}", 1, ""),
            no("no")
        );
        assert!(matches!(end("", 4, ""), Err(Refused::No(_))));
        // It may have gone through.
        assert_eq!(
            end("HTTP/2.0 502 Bad Gateway\r\n\r\n<html>", 1, "gh: HTTP 502"),
            lost("gh: HTTP 502")
        );
        assert_eq!(
            end("", 1, "error connecting to api.github.com"),
            Err(Refused::Lost(Trouble::Offline))
        );
        assert_eq!(
            end(&format!("{ok}{{\"data\":{{}}}}"), 0, ""),
            lost("GitHub said nothing")
        );
    }

    #[test]
    fn a_limit_says_until_when() {
        let limit = |head: &str, body: &str| read(&format!("{head}\r\n\r\n{body}"), 1, "");
        let until = |until| Err(Trouble::Limit { until });
        assert_eq!(
            limit("HTTP/2.0 403 Forbidden\r\nRetry-After: 60", "{}"),
            until(Some(61_000))
        );
        assert_eq!(
            limit(
                "HTTP/2.0 429 Too Many\r\nx-ratelimit-remaining: 0\r\nx-ratelimit-reset: 9",
                "{}"
            ),
            until(Some(9_000))
        );
        let body = "{\"errors\":[{\"type\":\"RATE_LIMITED\",\"message\":\"limit\"}]}";
        assert_eq!(
            limit("HTTP/2.0 200 OK\r\nX-RateLimit-Reset: 9", body),
            until(Some(9_000))
        );
        assert_eq!(limit("HTTP/2.0 200 OK", body), until(None));
        // A refusal is not a limit.
        assert_eq!(
            limit("HTTP/2.0 403 Forbidden", "{\"message\":\"no\"}"),
            failed("no")
        );
    }
}
