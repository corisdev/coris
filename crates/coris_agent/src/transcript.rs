//! The transcript as Markdown, collapse, session context and context fill (research R7, R13).

use crate::compose::prompt_text;
use crate::conversation::{CompactionStatus, PermissionState, PlanStatus, SendState, ToolStatus};
use crate::{Entry, SavedSession, SessionId, SessionInfo, SessionUsage};

/// Longer user messages than this many lines are collapsed (FR-007).
pub const COLLAPSE_AFTER_LINES: usize = 6;
/// Lines kept at the top of a collapsed message, and at most at its end.
const HEAD_LINES: usize = 2;

/// A long message folded to its first lines, a count and its last
/// sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collapsed {
    pub head: String,
    /// The lines between the head and the last sentence.
    pub hidden: usize,
    pub last: String,
}

/// A message or reply as Markdown, for Copy; none for other entries.
pub fn entry_markdown(entry: &Entry) -> Option<String> {
    match entry {
        Entry::User { message, .. } => {
            let mut text = prompt_text(message);
            if !message.attachments.is_empty() {
                let names: Vec<&str> = message
                    .attachments
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect();
                if !text.is_empty() {
                    text.push_str("\n\n");
                }
                text.push_str(&format!("Attached: {}", names.join(", ")));
            }
            Some(text)
        }
        Entry::Agent { text, .. } => Some(text.clone()),
        _ => None,
    }
}

/// What another session says for a mention (R7): its title, the latest
/// compaction summary it kept, and the last agent reply. Only Coris's saved
/// copy is read; no agent is contacted.
pub fn session_context(saved: &crate::SavedSession) -> String {
    let mut out = format!("# {}", saved.info.title);
    let summary = saved.entries.iter().rev().find_map(|e| match e {
        Entry::Compaction { summary, .. } if !summary.trim().is_empty() => Some(summary),
        _ => None,
    });
    if let Some(summary) = summary {
        out.push_str(&format!("\n\n## Summary\n\n{}", summary.trim()));
    }
    let reply = saved.entries.iter().rev().find_map(|e| match e {
        Entry::Agent { text, .. } if !text.trim().is_empty() => Some(text),
        _ => None,
    });
    if let Some(reply) = reply {
        out.push_str(&format!("\n\n## Last reply\n\n{}", reply.trim()));
    }
    out
}

/// The context fill, in percent, once it is high enough to offer Compact now.
pub const CONTEXT_FILL_WARN: u8 = 85;

/// How full the context window is, only from `CONTEXT_FILL_WARN` percent up.
pub fn context_fill(usage: &SessionUsage) -> Option<u8> {
    let (used, size) = usage.context?;
    if size == 0 {
        return None;
    }
    let pct = (used.saturating_mul(100) / size).min(100) as u8;
    (pct >= CONTEXT_FILL_WARN).then_some(pct)
}

/// A slice of the context window, by what fills it (`040` US7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Category {
    SystemPrompt,
    SystemTools,
    McpTools,
    MemoryFiles,
    Skills,
    Messages,
    Free,
    AutocompactBuffer,
    /// A row the agent names that Coris has no place for.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerUsage {
    pub name: String,
    pub tools: Vec<String>,
    pub tokens: u64,
}

/// What `/context` says, read from its Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextReport {
    pub used: u64,
    pub size: u64,
    /// The size less the buffer kept for compaction.
    pub autocompact_at: Option<u64>,
    /// Rows that fill the window now, in the agent's order.
    pub categories: Vec<(Category, u64)>,
    pub mcp_servers: Vec<McpServerUsage>,
    pub memory_files: Vec<(String, u64)>,
    /// How many skills, and their tokens.
    pub skills: Option<(usize, u64)>,
}

/// One square of the 10 × 10 grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Square {
    Used(Category),
    Free,
    Buffer,
}

/// "26.4k", "739", "1.2M" and "~40" as a count.
fn parse_tokens(text: &str) -> Option<u64> {
    let t = text.trim().trim_start_matches('~').replace(',', "");
    let (number, factor) = match t.chars().last()? {
        'k' | 'K' => (&t[..t.len() - 1], 1_000.),
        'm' | 'M' => (&t[..t.len() - 1], 1_000_000.),
        _ => (t.as_str(), 1.),
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .map(|n| (n * factor).round() as u64)
}

/// The rows of the Markdown table under the heading starting with `title`.
fn table<'a>(text: &'a str, title: &str) -> Vec<Vec<&'a str>> {
    let mut lines = text.lines();
    let mut rows = Vec::new();
    if !lines.any(|l| l.trim_start_matches('#').trim().starts_with(title) && l.starts_with('#')) {
        return rows;
    }
    for line in lines {
        let line = line.trim();
        if line.starts_with('#') {
            break;
        }
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells
            .iter()
            .all(|c| c.chars().all(|ch| ch == '-' || ch == ':'))
        {
            continue;
        }
        rows.push(cells);
    }
    // The first row is the header.
    rows.into_iter().skip(1).collect()
}

/// Reads the answer of `/context`. When it does not look as expected the
/// text comes back as the error, to be shown as it is.
pub fn context_report(text: &str) -> Result<ContextReport, String> {
    let fail = || text.to_owned();
    let tokens_line = text
        .lines()
        .find(|l| l.contains("Tokens:"))
        .ok_or_else(fail)?;
    let (used, size) = tokens_line
        .split("Tokens:")
        .nth(1)
        .and_then(|rest| {
            let (a, b) = rest.trim_start_matches(['*', ' ']).split_once('/')?;
            Some((
                parse_tokens(a)?,
                parse_tokens(b.split_whitespace().next()?)?,
            ))
        })
        .ok_or_else(fail)?;
    let rows = table(text, "Estimated usage by category");
    if rows.is_empty() {
        return Err(fail());
    }
    let mut categories = Vec::new();
    let mut buffer = None;
    for row in rows {
        let (Some(name), Some(tokens)) = (row.first(), row.get(1).and_then(|t| parse_tokens(t)))
        else {
            continue;
        };
        let category = match name.to_ascii_lowercase().as_str() {
            "system prompt" => Category::SystemPrompt,
            "system tools" => Category::SystemTools,
            "mcp tools" => Category::McpTools,
            "memory files" => Category::MemoryFiles,
            "skills" => Category::Skills,
            "messages" => Category::Messages,
            "free space" => Category::Free,
            "autocompact buffer" => {
                buffer = Some(tokens);
                Category::AutocompactBuffer
            }
            _ => Category::Other((*name).to_owned()),
        };
        categories.push((category, tokens));
    }
    let mut servers: Vec<McpServerUsage> = Vec::new();
    for row in table(text, "MCP Tools") {
        let (Some(tool), Some(server), Some(tokens)) = (
            row.first(),
            row.get(1),
            row.get(2).and_then(|t| parse_tokens(t)),
        ) else {
            continue;
        };
        let short = tool
            .strip_prefix(&format!("mcp__{server}__"))
            .unwrap_or(tool)
            .to_owned();
        match servers.iter_mut().find(|s| s.name == *server) {
            Some(s) => {
                s.tools.push(short);
                s.tokens += tokens;
            }
            None => servers.push(McpServerUsage {
                name: (*server).to_owned(),
                tools: vec![short],
                tokens,
            }),
        }
    }
    let memory_files = table(text, "Memory Files")
        .iter()
        .filter_map(|r| Some((r.get(1)?.to_string(), parse_tokens(r.get(2)?)?)))
        .collect();
    let skill_rows = table(text, "Skills");
    let skill_tokens = categories
        .iter()
        .find_map(|(c, t)| (*c == Category::Skills).then_some(*t))
        .unwrap_or_else(|| {
            skill_rows
                .iter()
                .filter_map(|r| parse_tokens(r.get(2)?))
                .sum()
        });
    Ok(ContextReport {
        used,
        size,
        autocompact_at: buffer.map(|b| size.saturating_sub(b)),
        categories,
        mcp_servers: servers,
        memory_files,
        skills: (!skill_rows.is_empty()).then_some((skill_rows.len(), skill_tokens)),
    })
}

/// Rows the agent lists as deferred are not in the window yet.
fn in_window(category: &Category) -> bool {
    !matches!(category, Category::Other(name) if name.to_ascii_lowercase().contains("deferred"))
}

/// The grid: one square per percent of the window, by the largest remainder,
/// so there are exactly 100.
pub fn squares(report: &ContextReport) -> Vec<Square> {
    let parts: Vec<(Square, u64)> = report
        .categories
        .iter()
        .filter(|(c, _)| in_window(c))
        .map(|(c, t)| {
            let square = match c {
                Category::Free => Square::Free,
                Category::AutocompactBuffer => Square::Buffer,
                other => Square::Used(other.clone()),
            };
            (square, *t)
        })
        .collect();
    let total: u64 = parts.iter().map(|(_, t)| *t).sum();
    if total == 0 {
        return vec![Square::Free; 100];
    }
    let mut shares: Vec<(usize, u64, u64)> = parts
        .iter()
        .enumerate()
        .map(|(i, (_, t))| (i, t * 100 / total, t * 100 % total))
        .collect();
    let mut left = 100 - shares.iter().map(|s| s.1).sum::<u64>();
    let mut order: Vec<usize> = (0..shares.len()).collect();
    order.sort_by(|a, b| shares[*b].2.cmp(&shares[*a].2));
    for i in order {
        if left == 0 {
            break;
        }
        shares[i].1 += 1;
        left -= 1;
    }
    shares
        .iter()
        .flat_map(|(i, n, _)| std::iter::repeat_n(parts[*i].0.clone(), *n as usize))
        .collect()
}

/// A kind of tool call and what it put in the context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCount {
    pub name: String,
    pub calls: u32,
    /// An estimate: four characters a token.
    pub tokens: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolUsage {
    /// Sorted by tokens, most first.
    pub tools: Vec<ToolCount>,
    /// The three largest results: entry index, title, tokens.
    pub largest: Vec<(usize, String, u64)>,
    /// What came before the latest compaction (no longer in the window).
    pub before_compaction: Vec<ToolCount>,
}

/// The name a tool call is counted under: an MCP tool by its full name.
pub fn tool_name(call: &crate::ToolCall) -> String {
    if call.title.starts_with("mcp__") {
        call.title.clone()
    } else {
        call.kind.verb().to_owned()
    }
}

pub fn tool_usage(entries: &[Entry]) -> ToolUsage {
    let last_compaction = entries.iter().rposition(|e| {
        matches!(
            e,
            Entry::Compaction {
                status: CompactionStatus::Completed,
                ..
            }
        )
    });
    let mut now: Vec<ToolCount> = Vec::new();
    let mut before: Vec<ToolCount> = Vec::new();
    let mut sizes = Vec::new();
    for (ix, entry) in entries.iter().enumerate() {
        let Entry::Tool(call) = entry else { continue };
        let chars = call.title.chars().count()
            + call.command.as_ref().map_or(0, |c| c.chars().count())
            + call.output.iter().map(|o| o.chars().count()).sum::<usize>();
        let tokens = (chars as u64).div_ceil(4);
        let into = if last_compaction.is_some_and(|c| ix < c) {
            &mut before
        } else {
            sizes.push((ix, call.title.clone(), tokens));
            &mut now
        };
        let name = tool_name(call);
        match into.iter_mut().find(|t| t.name == name) {
            Some(t) => {
                t.calls += 1;
                t.tokens += tokens;
            }
            None => into.push(ToolCount {
                name,
                calls: 1,
                tokens,
            }),
        }
    }
    now.sort_by_key(|t| std::cmp::Reverse(t.tokens));
    before.sort_by_key(|t| std::cmp::Reverse(t.tokens));
    sizes.sort_by_key(|t| std::cmp::Reverse(t.2));
    sizes.truncate(3);
    ToolUsage {
        tools: now,
        largest: sizes,
        before_compaction: before,
    }
}

/// What Coris suggests when the context is crowded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tip {
    /// A server whose tools fill the window and have not been used.
    TurnOff { server: String, tokens: u64 },
    /// The window is nearly full; compacting frees about this much.
    Compact { frees: u64 },
}

pub fn context_tip(report: &ContextReport, usage: &ToolUsage, fill: u8) -> Option<Tip> {
    let used_server = |name: &str| {
        let prefix = format!("mcp__{name}__");
        usage.tools.iter().any(|t| t.name.starts_with(&prefix))
    };
    if let Some(s) = report
        .mcp_servers
        .iter()
        .filter(|s| s.tokens > 0 && !used_server(&s.name))
        .max_by_key(|s| s.tokens)
    {
        return Some(Tip::TurnOff {
            server: s.name.clone(),
            tokens: s.tokens,
        });
    }
    if fill >= 85 {
        let messages = report
            .categories
            .iter()
            .find_map(|(c, t)| (*c == Category::Messages).then_some(*t))
            .unwrap_or(0);
        return Some(Tip::Compact { frees: messages });
    }
    None
}

/// What continuing an ended session sends again (`040` US6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReopenNotice {
    pub tokens: u64,
    pub percent: u8,
    pub cost: Option<String>,
}

/// The notice for a reopened session, when its context is known.
pub fn reopen_notice(usage: &SessionUsage) -> Option<ReopenNotice> {
    let (used, size) = usage.context?;
    if used == 0 || size == 0 {
        return None;
    }
    Some(ReopenNotice {
        tokens: used,
        percent: (used.saturating_mul(100) / size).min(100) as u8,
        cost: usage.cost.clone(),
    })
}

impl ReopenNotice {
    /// "84k" for thousands, the number itself below.
    fn tokens_text(&self) -> String {
        if self.tokens >= 1000 {
            format!("{}k", (self.tokens + 500) / 1000)
        } else {
            self.tokens.to_string()
        }
    }

    /// The two lines of the notice; the second only with a reported cost.
    pub fn lines(&self) -> (String, Option<String>) {
        (
            format!(
                "Continuing this session sends about {} tokens of earlier context ({}% of the window) again, likely without the cache.",
                self.tokens_text(),
                self.percent
            ),
            self.cost
                .as_ref()
                .map(|c| format!("So far this session cost {c}.")),
        )
    }
}

/// The copy kept in the history when a conversation is cleared (R8): the
/// same transcript under a new id, never connected and never in the sidebar.
pub fn before_clear_copy(saved: &SavedSession, new_id: SessionId) -> SavedSession {
    let mut copy = saved.clone();
    copy.info.id = new_id;
    copy.info.title = format!("{} (before clear)", saved.info.title);
    copy.info.read_only = true;
    copy.info.closed = true;
    copy.info.connected = false;
    copy.info.agent_session_id = None;
    copy.info.queue = Default::default();
    copy
}

/// `YYYY-MM-DD` of a Unix time in milliseconds (UTC).
fn date_text(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The whole transcript as Markdown, for Copy transcript and Export (FR-014):
/// a header, then every message in order, one line per tool call, the plan,
/// permission outcomes and turn footers. Thoughts and diffs are left out.
pub fn to_markdown(info: &SessionInfo, entries: &[Entry]) -> String {
    let mut out = format!(
        "# {}\n\n{} · {} · {}\n",
        info.title,
        info.agent_name,
        info.folder.display(),
        date_text(info.created_at)
    );
    for entry in entries {
        let block = match entry {
            Entry::User { message, state, .. } => {
                if matches!(state, SendState::Failed { .. }) {
                    continue;
                }
                let text = entry_markdown(entry).unwrap_or_default();
                let mentions: Vec<&str> =
                    message.mentions.iter().map(|m| m.label.as_str()).collect();
                let mut block = format!("## You\n\n{text}");
                if !mentions.is_empty() {
                    block.push_str(&format!("\n\nMentioned: {}", mentions.join(", ")));
                }
                block
            }
            Entry::Agent { text, .. } => format!("## {}\n\n{}", info.agent_name, text.trim()),
            Entry::Plan { items } => {
                let lines: Vec<String> = items
                    .iter()
                    .map(|i| {
                        let mark = if i.status == PlanStatus::Done {
                            "x"
                        } else {
                            " "
                        };
                        format!("- [{mark}] {}", i.text)
                    })
                    .collect();
                format!("Plan:\n\n{}", lines.join("\n"))
            }
            Entry::Tool(call) => format!(
                "- {} {} · {}",
                call.kind.verb(),
                call.command
                    .clone()
                    .or_else(|| call.locations.first().map(|p| p.display().to_string()))
                    .unwrap_or_else(|| call.title.clone()),
                tool_outcome(call.status)
            ),
            Entry::Permission(request) => match &request.state {
                PermissionState::Decided { option, kind } => format!(
                    "- Permission for {}: {} ({})",
                    request.title,
                    if kind.allows() { "allowed" } else { "rejected" },
                    option
                ),
                _ => continue,
            },
            Entry::Question(request) => {
                let lines = request.folded_lines();
                if lines.is_empty() {
                    continue;
                }
                lines
                    .iter()
                    .map(|l| format!("- Asked {}: {}", l.header, l.answer))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            Entry::TurnEnd { record, .. } => {
                let mut parts = vec![format!("{} steps", record.steps)];
                if let Some(model) = &record.model {
                    parts.push(model.clone());
                }
                parts.push(format!("{} s", record.duration_ms() / 1000));
                format!("_{}_", parts.join(" · "))
            }
            Entry::Compaction {
                status, summary, ..
            } if *status == CompactionStatus::Completed => {
                format!("Context compacted.\n\n{}", summary.trim())
            }
            _ => continue,
        };
        out.push('\n');
        out.push_str(&block);
        out.push('\n');
    }
    out
}

fn tool_outcome(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Completed => "done",
        ToolStatus::Failed => "failed",
        ToolStatus::Cancelled => "cancelled",
        ToolStatus::Pending | ToolStatus::Running => "running",
    }
}

/// The folded form of a long message; none when it fits in 6 lines.
/// Lines are counted as drawn: a line longer than `columns` characters
/// wraps at spaces, so one long paragraph collapses too. The end kept is
/// the last sentence, at most 2 lines of it.
pub fn collapse(text: &str, columns: usize) -> Option<Collapsed> {
    let lines: Vec<String> = text
        .trim_end()
        .lines()
        .flat_map(|line| wrap(line, columns.max(1)))
        .collect();
    if lines.len() <= COLLAPSE_AFTER_LINES {
        return None;
    }
    let tail = wrap(last_sentence(text.trim_end()), columns.max(1));
    let kept = tail.len().clamp(1, HEAD_LINES);
    let mut last = tail[tail.len() - kept..].join(" ");
    if kept < tail.len() {
        last.insert(0, '\u{2026}');
    }
    Some(Collapsed {
        head: lines[..HEAD_LINES].join("\n"),
        hidden: lines.len() - HEAD_LINES - kept,
        last,
    })
}

/// A line broken at spaces into pieces of at most `columns` characters; a
/// word longer than that is cut.
fn wrap(line: &str, columns: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for word in line.split(' ') {
        let mut word = word;
        loop {
            let used = current.chars().count();
            let gap = usize::from(used > 0);
            let len = word.chars().count();
            if used + gap + len <= columns {
                if gap == 1 {
                    current.push(' ');
                }
                current.push_str(word);
                break;
            }
            if used > 0 {
                out.push(std::mem::take(&mut current));
                continue;
            }
            let cut = word
                .char_indices()
                .nth(columns)
                .map_or(word.len(), |(i, _)| i);
            out.push(word[..cut].to_owned());
            word = &word[cut..];
            if word.is_empty() {
                break;
            }
        }
    }
    out.push(current);
    out
}

/// The last sentence of the text's last line: what follows its last ". ",
/// "! " or "? ", or the whole line.
fn last_sentence(text: &str) -> &str {
    let line = text.lines().last().unwrap_or_default().trim();
    let body = line.trim_end_matches(['.', '!', '?']);
    ['.', '!', '?']
        .iter()
        .filter_map(|end| body.rfind(&format!("{end} ")))
        .max()
        .map_or(line, |at| line[at + 2..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::{Attachment, AttachmentSource, AttachmentState, OutgoingMessage, Quote};
    use crate::conversation::SendState;

    fn user(message: OutgoingMessage) -> Entry {
        Entry::User {
            message,
            state: SendState::Sent,
            at: 0,
            message_id: None,
            fork_cursor: None,
            steered: false,
            remote: false,
        }
    }

    #[test]
    fn quotes_become_block_quotes_and_attachments_are_named() {
        let message = OutgoingMessage {
            text: "why?".into(),
            quotes: vec![Quote {
                text: "line one\nline two".into(),
            }],
            attachments: vec![Attachment {
                id: 1,
                name: "a.txt".into(),
                size: 3,
                source: AttachmentSource::File {
                    path: "/a.txt".into(),
                    text: true,
                    content: None,
                },
                state: AttachmentState::Ok,
            }],
            ..Default::default()
        };
        assert_eq!(
            entry_markdown(&user(message)).unwrap(),
            "> line one\n> line two\n\nwhy?\n\nAttached: a.txt"
        );
    }

    #[test]
    fn only_messages_and_replies_have_markdown() {
        assert_eq!(
            entry_markdown(&Entry::Agent {
                text: "**hi**".into(),
                message_id: None,
                at: 0,
            })
            .as_deref(),
            Some("**hi**")
        );
        assert_eq!(entry_markdown(&Entry::TurnSummary { turn: 1 }), None);
    }

    fn saved(entries: Vec<Entry>) -> crate::SavedSession {
        let mut info = crate::saved::tests::info();
        info.title = "Fix rounding".into();
        crate::SavedSession {
            version: 2,
            info,
            entries,
            review: Default::default(),
        }
    }

    fn reply(text: &str) -> Entry {
        Entry::Agent {
            text: text.into(),
            message_id: None,
            at: 0,
        }
    }

    #[test]
    fn a_session_context_is_its_title_summary_and_last_reply() {
        let compaction = |summary: &str| Entry::Compaction {
            id: "c".into(),
            status: crate::CompactionStatus::Completed,
            summary: summary.into(),
            before: None,
            after: None,
        };
        let both = session_context(&saved(vec![
            reply("first"),
            compaction("we fixed A"),
            reply("done"),
        ]));
        assert_eq!(
            both,
            "# Fix rounding\n\n## Summary\n\nwe fixed A\n\n## Last reply\n\ndone"
        );
        let no_summary = session_context(&saved(vec![reply("done")]));
        assert_eq!(no_summary, "# Fix rounding\n\n## Last reply\n\ndone");
        assert_eq!(session_context(&saved(vec![])), "# Fix rounding");
    }

    #[test]
    fn six_lines_stay_whole_and_seven_collapse_to_four_hidden() {
        let lines = |n: usize| {
            (1..=n)
                .map(|i| format!("l{i}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(collapse(&lines(6), 80), None);
        assert_eq!(
            collapse(&lines(7), 80),
            Some(Collapsed {
                head: "l1\nl2".into(),
                hidden: 4,
                last: "l7".into(),
            })
        );
    }

    #[test]
    fn one_long_paragraph_collapses_by_the_lines_it_wraps_to() {
        // 8 sentences of 19 characters, wrapped at 20 columns: 8 lines.
        let text = (1..=8)
            .map(|i| format!("Sentence number {i}."))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(collapse(&text, 200), None);
        assert_eq!(
            collapse(&text, 20),
            Some(Collapsed {
                head: "Sentence number 1.\nSentence number 2.".into(),
                hidden: 5,
                last: "Sentence number 8.".into(),
            })
        );
    }

    #[test]
    fn a_long_last_sentence_keeps_its_last_two_lines() {
        let text = format!(
            "{}the end is one sentence that runs on and on",
            "x\n".repeat(6)
        );
        let folded = collapse(&text, 16).expect("collapses");
        // "the end is one" / "sentence that" / "runs on and on".
        assert_eq!(folded.last, "\u{2026}sentence that runs on and on");
        assert_eq!(folded.hidden, 6 + 3 - 2 - 2);
    }

    #[test]
    fn wrapping_cuts_a_word_longer_than_the_line() {
        assert_eq!(wrap("abcdefgh ij", 3), ["abc", "def", "gh", "ij"]);
        assert_eq!(wrap("", 3), [""]);
    }

    #[test]
    fn context_fill_shows_from_85_percent() {
        let usage = |used| SessionUsage {
            context: Some((used, 1000)),
            ..Default::default()
        };
        assert_eq!(context_fill(&usage(849)), None);
        assert_eq!(context_fill(&usage(850)), Some(85));
        assert_eq!(context_fill(&usage(5000)), Some(100));
        assert_eq!(context_fill(&SessionUsage::default()), None);
    }

    #[test]
    fn the_before_clear_copy_is_closed_read_only_and_renamed() {
        let copy = before_clear_copy(&saved(vec![reply("hi")]), SessionId("s-new".into()));
        assert_eq!(copy.info.id, SessionId("s-new".into()));
        assert_eq!(copy.info.title, "Fix rounding (before clear)");
        assert!(copy.info.read_only && copy.info.closed && !copy.info.connected);
        assert_eq!(copy.entries.len(), 1);
    }

    #[test]
    fn dates_are_written_as_iso_days() {
        assert_eq!(date_text(0), "1970-01-01");
        assert_eq!(date_text(1_709_164_800_000), "2024-02-29");
    }

    #[test]
    fn the_export_lists_messages_tools_plan_and_footers_without_thoughts() {
        use crate::conversation::{PlanItem, ToolCall, ToolKind};
        let tool = ToolCall {
            id: "t".into(),
            kind: ToolKind::Read,
            title: "Read".into(),
            status: ToolStatus::Completed,
            locations: vec!["src/a.rs".into()],
            command: None,
            output: vec!["SECRET OUTPUT".into()],
            diffs: vec![],
            added: 0,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
        };
        let entries = vec![
            user(OutgoingMessage {
                text: "fix it".into(),
                quotes: vec![Quote { text: "bad".into() }],
                ..Default::default()
            }),
            Entry::Thought {
                text: "SECRET THOUGHT".into(),
                message_id: None,
                started_at: 0,
                ended_at: 0,
            },
            Entry::Plan {
                items: vec![PlanItem {
                    text: "step".into(),
                    priority: "high".into(),
                    status: PlanStatus::Done,
                }],
            },
            Entry::Tool(tool),
            reply("done"),
            Entry::TurnEnd {
                at: 0,
                record: crate::conversation::TurnRecord {
                    steps: 1,
                    model: Some("m".into()),
                    ..Default::default()
                },
            },
        ];
        let md = to_markdown(&saved(entries.clone()).info, &entries);
        assert!(md.starts_with("# Fix rounding\n\n"));
        let at = |needle: &str| {
            md.find(needle)
                .unwrap_or_else(|| panic!("{needle} in {md}"))
        };
        assert!(at("> bad") < at("fix it"));
        assert!(at("fix it") < at("- [x] step"));
        assert!(at("- [x] step") < at("- Read src/a.rs · done"));
        assert!(at("- Read src/a.rs · done") < at("done\n"));
        assert!(md.contains("_1 steps · m · 0 s_"));
        assert!(!md.contains("SECRET"));
    }

    #[test]
    fn a_2000_entry_export_is_fast() {
        let entries: Vec<Entry> = (0..2000).map(|i| reply(&format!("reply {i}"))).collect();
        let started = std::time::Instant::now();
        let md = to_markdown(&saved(entries.clone()).info, &entries);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert!(md.contains("reply 1999"));
    }

    #[test]
    fn the_reopen_notice_rounds_and_needs_a_known_context() {
        let usage = |context, cost: Option<&str>| SessionUsage {
            context,
            cost: cost.map(Into::into),
            ..Default::default()
        };
        assert_eq!(reopen_notice(&usage(None, None)), None);
        assert_eq!(reopen_notice(&usage(Some((0, 200_000)), None)), None);
        assert_eq!(reopen_notice(&usage(Some((5, 0)), None)), None);
        let n = reopen_notice(&usage(Some((84_200, 200_000)), None)).unwrap();
        assert_eq!((n.tokens, n.percent), (84_200, 42));
        let (first, second) = n.lines();
        assert!(first.contains("about 84k tokens") && first.contains("(42% of the window)"));
        assert_eq!(second, None);
        let (_, second) = reopen_notice(&usage(Some((900, 1000)), Some("$0.84")))
            .unwrap()
            .lines();
        assert_eq!(second.as_deref(), Some("So far this session cost $0.84."));
        assert!(
            reopen_notice(&usage(Some((900, 1000)), None))
                .unwrap()
                .lines()
                .0
                .contains("about 900 tokens")
        );
    }

    fn fixture() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/context.md"
        ))
        .expect("the fixture")
    }

    #[test]
    fn the_context_report_reads_the_real_answer() {
        let r = context_report(&fixture()).unwrap();
        assert_eq!((r.used, r.size), (26_400, 400_000));
        assert_eq!(r.autocompact_at, Some(367_000));
        let get = |c: Category| r.categories.iter().find(|(k, _)| *k == c).map(|(_, t)| *t);
        assert_eq!(get(Category::SystemTools), Some(17_400));
        assert_eq!(get(Category::McpTools), Some(739));
        assert_eq!(get(Category::Free), Some(340_600));
        assert_eq!(r.mcp_servers.len(), 1);
        assert_eq!(r.mcp_servers[0].name, "claude_ai_Claude_Docs");
        assert_eq!(r.mcp_servers[0].tools.len(), 8);
        assert_eq!(r.mcp_servers[0].tools[0], "batch");
        assert_eq!(
            r.mcp_servers[0].tokens,
            161 + 250 + 364 + 492 + 232 + 178 + 318 + 346
        );
        assert_eq!(
            r.memory_files,
            vec![("/Users/me/.claude/CLAUDE.md".to_owned(), 135)]
        );
        assert_eq!(r.skills.map(|s| s.0), Some(16));
    }

    #[test]
    fn a_context_answer_that_is_not_a_report_comes_back_as_text() {
        assert_eq!(context_report("hello"), Err("hello".to_owned()));
        assert!(context_report("Tokens: nope").is_err());
    }

    #[test]
    fn the_grid_has_exactly_100_squares() {
        let r = context_report(&fixture()).unwrap();
        let grid = squares(&r);
        assert_eq!(grid.len(), 100);
        let free = grid.iter().filter(|s| **s == Square::Free).count();
        let buffer = grid.iter().filter(|s| **s == Square::Buffer).count();
        assert!((84..=86).contains(&free), "{free}");
        assert!((7..=9).contains(&buffer), "{buffer}");
    }

    fn call(id: &str, title: &str, output: &str) -> Entry {
        Entry::Tool(crate::ToolCall {
            id: id.into(),
            kind: crate::ToolKind::Read,
            title: title.into(),
            status: ToolStatus::Completed,
            locations: Vec::new(),
            command: None,
            output: vec![output.into()],
            diffs: Vec::new(),
            added: 0,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
        })
    }

    #[test]
    fn tool_usage_counts_estimates_and_splits_at_the_compaction() {
        let entries = vec![
            call("a", "Read a", &"x".repeat(400)),
            Entry::Compaction {
                id: "c".into(),
                status: CompactionStatus::Completed,
                summary: String::new(),
                before: None,
                after: None,
            },
            call("b", "mcp__docs__read", &"y".repeat(40)),
            call("c", "Read c", &"z".repeat(4000)),
            call("d", "Read d", &"z".repeat(8)),
        ];
        let u = tool_usage(&entries);
        assert_eq!(u.before_compaction.len(), 1);
        assert_eq!(u.before_compaction[0].calls, 1);
        assert_eq!(u.tools[0].name, "Read");
        assert_eq!(u.tools[0].calls, 2);
        assert!(
            u.tools
                .iter()
                .any(|t| t.name == "mcp__docs__read" && t.calls == 1)
        );
        assert_eq!(u.largest.len(), 3);
        assert_eq!(u.largest[0].1, "Read c");
        assert!(u.largest[0].2 >= 1000);
    }

    #[test]
    fn the_tip_turns_off_an_unused_server_or_compacts_when_full() {
        let r = context_report(&fixture()).unwrap();
        let none = ToolUsage::default();
        assert_eq!(
            context_tip(&r, &none, 10),
            Some(Tip::TurnOff {
                server: "claude_ai_Claude_Docs".into(),
                tokens: 2341
            })
        );
        let used = ToolUsage {
            tools: vec![ToolCount {
                name: "mcp__claude_ai_Claude_Docs__read".into(),
                calls: 1,
                tokens: 5,
            }],
            ..Default::default()
        };
        assert_eq!(context_tip(&r, &used, 10), None);
        assert!(matches!(
            context_tip(&r, &used, 90),
            Some(Tip::Compact { .. })
        ));
    }
}
