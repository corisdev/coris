//! The browser server of `088`: the request for a check of a running app, the
//! server Coris offers, which server is the browser, what a press of the check
//! finds, and what a failed call says.

use super::{Server, ServerEntry, Tool};
use crate::conversation::{Entry, ToolCall, ToolStatus};

/// The server Coris offers: Playwright's, in a window of its own that keeps
/// nothing (research R5).
pub const NAME: &str = "browser";
pub const COMMAND: &str = "npx -y @playwright/mcp@latest --isolated";

/// The options that give the agent a browser of the user's, its profile or
/// its sign-ins; `--config` can hold any of them.
const REAL: [&str; 6] = [
    "--extension",
    "--user-data-dir",
    "--cdp-endpoint",
    "--endpoint",
    "--storage-state",
    "--config",
];
/// The same as variables.
const REAL_ENV: [&str; 5] = [
    "PLAYWRIGHT_MCP_EXTENSION",
    "PLAYWRIGHT_MCP_USER_DATA_DIR",
    "PLAYWRIGHT_MCP_CDP_ENDPOINT",
    "PLAYWRIGHT_MCP_STORAGE_STATE",
    "PLAYWRIGHT_MCP_CONFIG",
];

/// What to say before a server is trusted that may reach the user's
/// accounts (FR-006). Nothing said is no promise that it cannot.
pub fn warning(entry: &ServerEntry, browser: bool) -> Option<&'static str> {
    // In another program the same words mean other things.
    if !browser && !entry.target().contains("playwright") {
        return None;
    }
    let real = |arg: &String| REAL.contains(&arg.split('=').next().unwrap_or_default());
    (entry.args.iter().any(real) || entry.env.keys().any(|k| REAL_ENV.contains(&k.as_str())))
        .then_some(
            "This controls the browser you use yourself, with its sign-ins. \
             The agent could act in your name there.",
        )
}

/// The line under a server that is to be trusted: the warning, or for a
/// browser what every one of them needs.
pub fn caution(entry: &ServerEntry, browser: bool) -> Option<&'static str> {
    let plain = "The browser should not be signed in to your real accounts.";
    warning(entry, browser).or(browser.then_some(plain))
}

/// Whether a server the user has as a browser can be one now: it is on, its
/// entry is whole, and some tool of it is on, as far as its tools are known.
pub fn usable(server: &Server, tools: Option<&[Tool]>) -> bool {
    let off = &server.entry.tools_off;
    server.enabled
        && server.problem.is_none()
        && tools
            .is_none_or(|tools| tools.is_empty() || tools.iter().any(|t| !off.contains(&t.name)))
}

/// What a press of the check finds (data-model.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// The agent takes no servers.
    NoServers,
    /// It has no browser.
    Missing,
    NotTrusted(String),
    Failed {
        name: String,
        reason: String,
    },
    Ready,
}

/// `browser` is the first usable one and whether it is trusted, `left_out`
/// the servers that could not start and why ([`super::McpLaunch`]).
pub fn offer(
    takes_servers: bool,
    browser: Option<(&Server, bool)>,
    left_out: &[(String, String)],
) -> Offer {
    let Some((server, trusted)) = browser.filter(|_| takes_servers) else {
        return if takes_servers {
            Offer::Missing
        } else {
            Offer::NoServers
        };
    };
    let name = server.entry.name.clone();
    if !trusted {
        return Offer::NotTrusted(name);
    }
    match left_out.iter().find(|(n, _)| *n == name) {
        Some((_, reason)) => Offer::Failed {
            name,
            reason: reason.clone(),
        },
        None => Offer::Ready,
    }
}

/// The port in an address of this computer in `text`, after `from`.
fn ports(text: &str) -> impl Iterator<Item = u16> {
    ["localhost:", "127.0.0.1:", "[::1]:"]
        .into_iter()
        .flat_map(move |host| {
            text.match_indices(host)
                .map(move |(i, _)| &text[i + host.len()..])
        })
        .filter_map(|rest| {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            rest[..end].parse().ok()
        })
}

/// Whether the turn that runs, or ran last, is about the app on `port`: the
/// message that began it or a call in it names its address.
pub fn looks_at(entries: &[Entry], port: u16) -> bool {
    for entry in entries.iter().rev() {
        let names = |text: &str| ports(text).any(|p| p == port);
        match entry {
            Entry::User {
                message, steered, ..
            } => {
                if names(&message.text) {
                    return true;
                }
                if !steered {
                    return false;
                }
            }
            Entry::SelfStarted { .. } => return false,
            Entry::Tool(call) if call.mcp.as_ref().is_some_and(|m| names(&m.detail)) => {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// The port of this computer where nothing answered a server's call, when
/// that is why it failed (research R4).
pub fn refused_port(call: &ToolCall) -> Option<u16> {
    let mcp = call.mcp.as_ref()?;
    if call.status != ToolStatus::Failed {
        return None;
    }
    // Claude's adapter escapes an error as Markdown.
    let text = call.output.join("\n").replace('\\', "");
    // Chromium's and Firefox's words, then WebKit's.
    let refused = ["CONNECTION_REFUSED", "Could not connect"];
    if !refused.iter().any(|r| text.contains(r)) {
        return None;
    }
    ports(&text).chain(ports(&mcp.detail)).next()
}

/// What the message box gets for the app on `port`.
pub fn request(port: u16) -> String {
    format!(
        "Open http://localhost:{port} in the browser, try what you changed, \
         and report what works and what does not."
    )
}

/// What goes at the end of `draft` for the request to stand on a line of its
/// own under it; `None` when it has that line.
pub fn to_add(draft: &str, port: u16) -> Option<String> {
    let request = request(port);
    if draft.lines().any(|line| line.trim() == request) {
        return None;
    }
    let below = !draft.trim().is_empty() && !draft.ends_with('\n');
    Some(if below {
        format!("\n{request}")
    } else {
        request
    })
}

/// The port of the request in `text`, when one of its lines is exactly that.
pub fn requested(text: &str) -> Option<u16> {
    text.lines().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix("Open http://localhost:")?;
        let port = rest.split(' ').next()?.parse().ok()?;
        (line == request(port)).then_some(port)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::{Conversation, ToolCallFields, Update};

    #[test]
    fn the_request_goes_under_a_draft_once() {
        let asked = request(5173);
        assert_eq!(
            asked,
            "Open http://localhost:5173 in the browser, try what you changed, \
             and report what works and what does not."
        );
        assert_eq!(to_add("", 5173).as_ref(), Some(&asked));
        assert_eq!(
            to_add("Also with no amount.\n", 5173).as_ref(),
            Some(&asked)
        );
        let below = Some(format!("\n{asked}"));
        assert_eq!(to_add("Also with no amount.", 5173), below);
        assert_eq!(to_add(&asked, 5173), None);
        assert_eq!(to_add(&format!("Also.\n{asked}\nThanks."), 5173), None);
        // Another port, or a line changed by hand, is another request.
        assert!(to_add(&asked, 5174).is_some());
        assert_eq!(to_add(&asked.replace("5173", "5173/refunds"), 5173), below);
    }

    #[test]
    fn the_port_is_read_from_the_whole_line_only() {
        let asked = request(5173);
        assert_eq!(requested(&asked), Some(5173));
        assert_eq!(requested(&format!("a\n  {asked}  \nb")), Some(5173));
        assert_eq!(requested(&format!("Please: {asked}")), None);
        assert_eq!(requested(&asked.replace("report", "say")), None);
        assert_eq!(requested("Open http://localhost:x in"), None);
        assert_eq!(requested(""), None);
    }

    fn server(command: &str, env: &[&str]) -> Server {
        let mut entry = super::super::entry_from(super::super::AddKind::Browser, command, NAME)
            .expect("an entry");
        entry.env = (env.iter()).map(|k| (k.to_string(), "1".into())).collect();
        let level = super::super::Level::User;
        Server {
            entry,
            level: level.clone(),
            file: None,
            enabled: true,
            switch: (level, None),
            problem: None,
        }
    }

    #[test]
    fn the_offered_server_is_a_whole_entry_without_a_warning() {
        let server = server(COMMAND, &[]);
        assert_eq!(server.entry.command.as_deref(), Some("npx"));
        assert_eq!(
            server.entry.args,
            ["-y", "@playwright/mcp@latest", "--isolated"]
        );
        assert_eq!(server.entry.problem(), None);
        assert_eq!(warning(&server.entry, true), None);
        assert_eq!(
            super::super::default_name(super::super::AddKind::Browser, COMMAND),
            NAME
        );
    }

    #[test]
    fn each_way_to_real_accounts_warns() {
        for option in REAL {
            for value in [" x", "=x"] {
                let command = format!("npx @playwright/mcp@latest {option}{value}");
                let entry = server(&command, &[]).entry;
                assert!(warning(&entry, false).is_some(), "{command}");
            }
            // Of another program only when the user has it as a browser.
            let entry = server(&format!("my-browser {option}"), &[]).entry;
            assert!(warning(&entry, false).is_none());
            assert!(warning(&entry, true).is_some());
        }
        for variable in REAL_ENV {
            let entry = server("npx @playwright/mcp@latest", &[variable]).entry;
            assert!(warning(&entry, false).is_some(), "{variable}");
        }
        let entry = server("npx @playwright/mcp --endpoints=1", &["HOME"]).entry;
        assert!(warning(&entry, true).is_none());
    }

    #[test]
    fn a_browser_is_on_whole_and_has_a_tool() {
        let tools = [Tool {
            name: "browser_navigate".into(),
            description: String::new(),
        }];
        let good = server(COMMAND, &[]);
        assert!(usable(&good, None) && usable(&good, Some(&tools)));
        let off = Server {
            enabled: false,
            ..good.clone()
        };
        assert!(!usable(&off, None));
        let broken = Server {
            problem: Some("x".into()),
            ..good.clone()
        };
        assert!(!usable(&broken, None));
        let mut unticked = good;
        unticked.entry.tools_off = vec!["browser_navigate".into()];
        assert!(!usable(&unticked, Some(&tools)));
        assert!(usable(&unticked, None));
    }

    #[test]
    fn a_press_finds_what_is_in_the_way() {
        let browser = server(COMMAND, &[]);
        let failed = [(NAME.to_owned(), "npx was not found.".to_owned())];
        assert_eq!(offer(false, Some((&browser, true)), &[]), Offer::NoServers);
        assert_eq!(offer(true, None, &failed), Offer::Missing);
        assert_eq!(
            offer(true, Some((&browser, false)), &failed),
            Offer::NotTrusted(NAME.into())
        );
        assert_eq!(
            offer(true, Some((&browser, true)), &failed),
            Offer::Failed {
                name: NAME.into(),
                reason: "npx was not found.".into()
            }
        );
        let other = [("other".to_owned(), "x".to_owned())];
        assert_eq!(offer(true, Some((&browser, true)), &other), Offer::Ready);
    }

    fn call(detail: &str, status: ToolStatus, output: &str) -> Conversation {
        let mut c = Conversation::default();
        c.apply(Update::ToolCall(ToolCallFields {
            id: "t".into(),
            status: Some(status),
            mcp: super::super::McpCall::read(Some("mcp__browser__browser_navigate"), None),
            detail: Some(detail.into()),
            output: Some(vec![output.into()]),
            ..ToolCallFields::default()
        }));
        c
    }

    #[test]
    fn a_refused_connection_names_its_port() {
        let refused = |detail: &str, status, output: &str| {
            let c = call(detail, status, output);
            let Entry::Tool(call) = &c.entries()[0] else {
                panic!("a tool call")
            };
            refused_port(call)
        };
        let failed = ToolStatus::Failed;
        for output in [
            "Error: page.goto: net::ERR_CONNECTION_REFUSED at http://localhost:5173/",
            "Error: net::ERR\\_CONNECTION\\_REFUSED at http://localhost:5173/",
            "page.goto: NS_ERROR_CONNECTION_REFUSED",
            "page.goto: Could not connect to server",
        ] {
            assert_eq!(
                refused("localhost:5173", failed, output),
                Some(5173),
                "{output}"
            );
        }
        assert_eq!(refused("localhost:5173", failed, "Timeout"), None);
        let text = "net::ERR_CONNECTION_REFUSED at http://localhost:5173/";
        assert_eq!(refused("", ToolStatus::Completed, text), None);
        assert_eq!(
            refused("a.b", failed, "net::ERR_CONNECTION_REFUSED at http://a.b/"),
            None
        );
    }

    #[test]
    fn a_turn_looks_at_the_app_its_message_or_a_call_names() {
        let mut c = Conversation::default();
        c.apply(Update::UserPrompt(request(5173).as_str().into()));
        assert!(looks_at(c.entries(), 5173));
        c.apply(Update::UserSteer("and hurry".into()));
        assert!(looks_at(c.entries(), 5173));
        c.apply(Update::UserPrompt("Something else".into()));
        assert!(!looks_at(c.entries(), 5173), "an earlier turn");
        let c = call("localhost:5173/refunds", ToolStatus::Running, "");
        assert!(looks_at(c.entries(), 5173));
        assert!(!looks_at(c.entries(), 517));
        assert!(!looks_at(c.entries(), 5174));
    }
}
