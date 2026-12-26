//! How names and commands of a repository are shown: as plain text in which
//! nothing hides, and without values that may be secret (FR-014).

use serde_json::Value;

/// Texts longer than this lose their middle.
const MAX_TEXT: usize = 300;
/// So many spaces in a row are shown; more are counted.
const MAX_SPACES: usize = 4;
const SECRET: &str = "***";

/// Characters that show nothing, look like a space, or change the direction.
fn hides(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

pub(super) fn plain(text: &str) -> String {
    let mut shown = String::new();
    let mut spaces = 0;
    let mut chars = text.trim_end().chars().peekable();
    while let Some(c) = chars.next() {
        if c == ' ' {
            spaces += 1;
            if chars.peek() == Some(&' ') {
                continue;
            }
            match spaces > MAX_SPACES {
                true => shown.push_str(&format!(" ⟨{spaces} spaces⟩ ")),
                false => shown.extend(std::iter::repeat_n(' ', spaces)),
            }
            spaces = 0;
        } else if c == '\n' {
            shown.push_str(" ⏎ ");
        } else if hides(c) {
            shown.push_str(&format!("⟨U+{:04X}⟩", u32::from(c)));
        } else {
            shown.push(c);
        }
        // Enough for both ends; the rest is only counted.
        if shown.len() > 64 * 1024 {
            break;
        }
    }
    let count = shown.chars().count();
    if count <= MAX_TEXT {
        return shown;
    }
    let start: String = shown.chars().take(MAX_TEXT * 2 / 3).collect();
    let end: String = shown.chars().skip(count - MAX_TEXT / 3).collect();
    let whole = text.chars().count();
    format!("{start} … {end} ({whole} characters)")
}

/// Whether the values under this name may be secret.
pub(super) fn is_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['-', '_'], "");
    // `apiKeyHelper` is a command, and the user has to see it.
    if name.ends_with("helper") {
        return false;
    }
    [
        "env",
        "headers",
        "httpheaders",
        "envhttpheaders",
        "set",
        "options",
    ]
    .contains(&&*name)
        || [
            "token",
            "secret",
            "password",
            "apikey",
            "authorization",
            "credential",
        ]
        .iter()
        .any(|word| name.contains(word))
}

/// A value as text, without what may be secret.
pub(super) fn value(name: &str, value: &Value) -> String {
    match redact(name, value) {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

fn redact(name: &str, value: &Value) -> Value {
    if is_secret(name) {
        return match value {
            Value::Object(map) => {
                let hidden = map.keys().map(|k| (k.clone(), SECRET.into()));
                Value::Object(hidden.collect())
            }
            Value::Bool(_) | Value::Null => value.clone(),
            _ => SECRET.into(),
        };
    }
    match value {
        Value::Object(map) => {
            let shown = map.iter().map(|(k, v)| (k.clone(), redact(k, v)));
            Value::Object(shown.collect())
        }
        Value::Array(items) => items.iter().map(|v| redact("", v)).collect(),
        Value::String(text) if name.to_ascii_lowercase().ends_with("url") => address(text).into(),
        other => other.clone(),
    }
}

/// An address without its user part and query.
fn address(url: &str) -> String {
    let (start, rest) = match url.find("://") {
        Some(at) => url.split_at(at + 3),
        None => ("", url),
    };
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let cut = if end < rest.len() { "?…" } else { "" };
    let rest = &rest[..end];
    let host = rest.find('/').unwrap_or(rest.len());
    let user = rest[..host].rfind('@').map_or(0, |at| at + 1);
    format!("{start}{}{cut}", &rest[user..])
}

/// A command with its arguments, else its address, else all there is.
pub(super) fn command(handler: &Value) -> String {
    let field = |name: &str| handler[name].as_str().filter(|t| !t.is_empty());
    if let Some(command) = field("command") {
        let args = handler["args"].as_array().into_iter().flatten();
        let args = args.map(|a| a.as_str().map_or_else(|| a.to_string(), str::to_owned));
        return args.fold(command.to_owned(), |line, arg| {
            match arg.is_empty() || arg.contains(char::is_whitespace) {
                true => format!("{line} '{arg}'"),
                false => format!("{line} {arg}"),
            }
        });
    }
    match field("url").or_else(|| field("httpUrl")) {
        Some(url) => address(url),
        None => value("", handler),
    }
}

/// A server's command or address, what gives its headers, and the names of
/// the variables and headers it gets.
pub(super) fn server(server: &Value) -> String {
    let mut text = command(server);
    if text.starts_with('{') {
        return text;
    }
    for helper in ["headersHelper", "http_headers_helper"] {
        if let Some(helper) = server[helper].as_str() {
            text.push_str(&format!(" · headers from {helper}"));
        }
    }
    for group in ["env", "headers", "http_headers"] {
        for name in server[group].as_object().into_iter().flat_map(|m| m.keys()) {
            text.push_str(&format!(" · {name}={SECRET}"));
        }
    }
    text
}

/// The line of the last of `words`, each looked for after the one before.
/// One that is not found is passed over.
pub(super) fn line(text: &str, words: &[&str]) -> u32 {
    let mut at = 0;
    for word in words.iter().filter(|w| !w.is_empty()) {
        // In JSON and TOML a quote or a line break of it is escaped.
        let escaped = Value::from(*word).to_string();
        let escaped = &escaped[1..escaped.len() - 1];
        let found = text[at..].find(escaped).or_else(|| text[at..].find(word));
        at += found.unwrap_or(0);
    }
    let before = text[..at].bytes().filter(|b| *b == b'\n').count();
    u32::try_from(before).unwrap_or(u32::MAX - 1) + 1
}
