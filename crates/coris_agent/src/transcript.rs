//! The transcript as Markdown, collapse, session context and context fill (research R7, R13).

use crate::compose::prompt_text;
use crate::conversation::{
    CompactionStatus, PermissionState, PlanStatus, SendState, ToolKind, ToolStatus,
};
use crate::{
    Entry, PlanState, RunMode, SavedSession, SessionId, SessionInfo, SessionState, SessionUsage,
};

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

/// The line of a turn the agent began by itself (`073` US5).
pub fn self_started_text(reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!("Went on by itself \u{b7} {reason}"),
        None => "Went on by itself".to_owned(),
    }
}

/// A message or reply as Markdown, for Copy; none for other entries.
pub fn entry_markdown(entry: &Entry) -> Option<String> {
    match entry {
        // The words of a session, without Coris's line before them (`089`).
        Entry::User { message, .. } if message.from.is_some() => Some(message.text.clone()),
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
        Entry::PlanReview(plan) => Some(plan.text.clone()),
        Entry::CodeReview(review) => Some(review_markdown(review)),
        _ => None,
    }
}

/// A code review as Markdown (`087`): every finding with its text, without
/// what became of it.
fn review_markdown(review: &crate::CodeReview) -> String {
    let title = match review.asked() {
        Some(asked) => format!("## Code review {asked}"),
        None => "## Code review".to_owned(),
    };
    let mut blocks = vec![title];
    match &review.ended {
        Some(crate::findings::ReviewEnd::Stopped { .. }) => blocks.push("_Stopped_".into()),
        Some(crate::findings::ReviewEnd::Failed { reason }) => {
            blocks.push(format!("_Did not finish: {reason}_"));
        }
        None if review.findings.is_empty() => blocks.push("No findings.".into()),
        None => {}
    }
    for finding in &review.findings {
        let line = finding.line.map(|l| format!(":{l}")).unwrap_or_default();
        let level = finding.level.map(|l| format!("{} · ", l.word()));
        blocks.push(format!(
            "### {}\n\n{}{}{line}\n\n{}",
            finding.title,
            level.unwrap_or_default(),
            finding.file,
            finding.text
        ));
        if let Some(scenario) = &finding.scenario {
            blocks.push(format!("When it goes wrong: {scenario}"));
        }
    }
    blocks.join("\n\n")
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
    /// "MCP server instructions".
    McpInstructions,
    /// Tools the agent loads only when needed: not in the window yet.
    McpToolsDeferred,
    SystemToolsDeferred,
    /// A row the agent names that Coris has no place for.
    Other(String),
}

impl Category {
    /// Listed by the agent but not in the window yet (`048`: shown with "—").
    pub fn deferred(&self) -> bool {
        match self {
            Self::McpToolsDeferred | Self::SystemToolsDeferred => true,
            Self::Other(name) => name.to_ascii_lowercase().contains("deferred"),
            _ => false,
        }
    }
}

/// One MCP tool and what its definition takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolUsage {
    pub server: String,
    /// Without the `mcp__<server>__` prefix.
    pub tool: String,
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
    pub mcp_tools: Vec<McpToolUsage>,
    /// Path and tokens.
    pub memory_files: Vec<(String, u64)>,
    /// Name and tokens.
    pub skills: Vec<(String, u64)>,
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
            "mcp server instructions" => Category::McpInstructions,
            "mcp tools (deferred)" => Category::McpToolsDeferred,
            "system tools (deferred)" => Category::SystemToolsDeferred,
            "autocompact buffer" => {
                buffer = Some(tokens);
                Category::AutocompactBuffer
            }
            _ => Category::Other((*name).to_owned()),
        };
        categories.push((category, tokens));
    }
    let mcp_tools = table(text, "MCP Tools")
        .iter()
        .filter_map(|row| {
            let (tool, server) = (row.first()?, row.get(1)?);
            Some(McpToolUsage {
                tool: tool
                    .strip_prefix(&format!("mcp__{server}__"))
                    .unwrap_or(tool)
                    .to_owned(),
                server: (*server).to_owned(),
                tokens: parse_tokens(row.get(2)?)?,
            })
        })
        .collect();
    let memory_files = table(text, "Memory Files")
        .iter()
        .filter_map(|r| Some((r.get(1)?.to_string(), parse_tokens(r.get(2)?)?)))
        .collect();
    let skills = table(text, "Skills")
        .iter()
        .filter_map(|r| Some((r.first()?.to_string(), parse_tokens(r.get(2)?)?)))
        .collect();
    Ok(ContextReport {
        used,
        size,
        autocompact_at: buffer.map(|b| size.saturating_sub(b)),
        categories,
        mcp_tools,
        memory_files,
        skills,
    })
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
    /// While the session's `cache` clock is warm the context likely comes
    /// from the cache, so the first line says so instead.
    pub fn lines(&self, cache: Option<CacheClock>) -> (String, Option<String>) {
        let cache = match cache {
            Some(clock @ CacheClock::Warm { .. }) => {
                format!("likely from the cache ({})", clock.label())
            }
            _ => "likely without the cache".into(),
        };
        (
            format!(
                "Continuing this session sends about {} tokens of earlier context ({}% of the window) again, {cache}.",
                self.tokens_text(),
                self.percent
            ),
            self.cost
                .as_ref()
                .map(|c| format!("So far this session cost {c}.")),
        )
    }
}

/// Whether the agent's prompt cache is likely still warm (`027` US10): an
/// estimate from the end of the last turn, never asked of the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheClock {
    /// Milliseconds left of the agent's cache window.
    Warm {
        left_ms: u64,
    },
    Expired,
}

/// The clock of a session whose last turn ended at `last_turn_ended_at`,
/// for an agent that keeps its cache `window_minutes`; none without a
/// window or a finished turn (FR-029, FR-031).
pub fn cache_clock(
    window_minutes: Option<u64>,
    last_turn_ended_at: Option<u64>,
    now: u64,
) -> Option<CacheClock> {
    let window = window_minutes?.saturating_mul(60_000);
    let elapsed = now.saturating_sub(last_turn_ended_at?);
    Some(if elapsed < window {
        CacheClock::Warm {
            left_ms: window - elapsed,
        }
    } else {
        CacheClock::Expired
    })
}

/// A session's clock at `now`: none during a turn, whose requests renew
/// the cache, for a terminal session and for a read-only copy (US10.4, 5).
pub fn session_cache_clock(info: &SessionInfo, now: u64) -> Option<CacheClock> {
    if info.state.is_live_turn() || info.run_mode != RunMode::Chat || info.read_only {
        return None;
    }
    cache_clock(
        crate::cache_window_minutes(&info.agent_id),
        info.last_turn_ended_at,
        now,
    )
}

impl CacheClock {
    /// Five minutes or less are left.
    pub fn is_ending(&self) -> bool {
        matches!(self, CacheClock::Warm { left_ms } if *left_ms <= 5 * 60_000)
    }

    /// "warm for about 42 min", "warm for less than a minute", "likely expired".
    pub fn label(&self) -> String {
        match self {
            CacheClock::Warm { left_ms } if *left_ms < 60_000 => {
                "warm for less than a minute".into()
            }
            CacheClock::Warm { left_ms } => format!("warm for about {} min", left_ms / 60_000),
            CacheClock::Expired => "likely expired".into(),
        }
    }

    /// The clock's tooltip.
    pub fn tooltip(&self) -> String {
        match self {
            CacheClock::Warm { .. } => format!("Prompt cache: {}", self.label()),
            CacheClock::Expired => {
                "Prompt cache: likely expired. The next message sends the whole context again."
                    .into()
            }
        }
    }
}

/// The copy kept in the history when a conversation is cleared (R8): the
/// same transcript under a new id, never connected and never in the sidebar.
pub fn before_clear_copy(saved: &SavedSession, new_id: SessionId) -> SavedSession {
    let mut copy = saved.clone();
    copy.info.id = new_id;
    copy.info.title = format!("{} (before clear)", saved.info.title);
    copy.info.read_only = true;
    if !copy.info.state.is_ended() {
        copy.info.state = SessionState::Done;
    }
    copy.info.closed = true;
    copy.info.connected = false;
    copy.info.agent_session_id = None;
    copy.info.queue = Default::default();
    // The session keeps its parts and its place (`090`).
    copy.info.split = None;
    copy.info.part = None;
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
    let plan_calls = crate::plan::plan_calls(entries);
    for entry in entries {
        let block = match entry {
            Entry::User { message, state, .. } => {
                if matches!(state, SendState::Failed { .. }) {
                    continue;
                }
                let text = entry_markdown(entry).unwrap_or_default();
                let mentions: Vec<&str> =
                    message.mentions.iter().map(|m| m.label.as_str()).collect();
                let who = match (&message.from, message.of_coris()) {
                    (Some(from), _) => format!(
                        "Message from \u{201c}{}\u{201d} ({})",
                        from.peer.title, from.peer.agent
                    ),
                    (None, Some(coris)) => coris,
                    (None, None) => match &message.proposed_by {
                        Some(lead) => format!("Prompt by {}, started by you", lead.agent),
                        None => "You".to_owned(),
                    },
                };
                let mut block = format!("## {who}\n\n{text}");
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
            // The plan itself is there.
            Entry::Tool(call) if plan_calls.contains(&call.id.as_str()) => continue,
            Entry::Tool(call) => {
                let mut line = format!(
                    "- {} {} · {}",
                    call.kind.verb(),
                    call.command
                        .clone()
                        .or_else(|| call.locations.first().map(|p| p.display().to_string()))
                        .unwrap_or_else(|| call.title.clone()),
                    tool_outcome(call.status)
                );
                for picture in &call.pictures {
                    line.push_str(&format!("\n  - {}", picture.name()));
                }
                line
            }
            Entry::Permission(request) => match &request.state {
                PermissionState::Decided { option, kind } => format!(
                    "- Permission for {}: {} ({})",
                    request.title,
                    if kind.allows() { "allowed" } else { "rejected" },
                    option
                ),
                _ => continue,
            },
            Entry::PlanReview(plan) => {
                let answer = match plan.state() {
                    PlanState::Shown | PlanState::Waiting => None,
                    PlanState::Approved => Some("Plan approved"),
                    PlanState::ChangesAsked => Some("Changes asked"),
                    PlanState::NotAnswered => Some("Plan not answered"),
                };
                let mut block = format!("## Plan\n\n{}", plan.text.trim());
                if let Some(answer) = answer {
                    block.push_str(&format!("\n\n_{answer}_"));
                }
                block
            }
            Entry::CodeReview(review) => review_markdown(review),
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
            Entry::SelfStarted { reason, .. } => {
                format!("_{}_", self_started_text(reason.as_deref()))
            }
            Entry::Session(step) => {
                let words = step.words();
                let name = words.name.map(|n| format!(" \u{201c}{n}\u{201d}"));
                let mut line = format!("- {}{}", words.before, name.unwrap_or_default());
                for more in [Some(words.after), words.note].into_iter().flatten() {
                    if !more.is_empty() {
                        line.push_str(&format!(" \u{b7} {more}"));
                    }
                }
                line
            }
            Entry::PullRequest(line) => format!("_{}_", line.text()),
            Entry::Tests(line) => format!("_{}_", line.text(crate::now_millis())),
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

/// The longest an agent reply is kept in a summary.
const SUMMARY_REPLY: usize = 600;
/// The longest a summary is.
const SUMMARY_MAX: usize = 24 * 1024;

/// Coris's own summary of a conversation, for an agent that starts a fork
/// without it (`064` R8): every user message in full, each reply cut short,
/// a line per tool call and the files changed. Older replies are cut harder
/// until it fits in 24 KB. No agent is asked.
pub fn fork_summary(title: &str, entries: &[Entry]) -> String {
    let mut reply_limit = SUMMARY_REPLY;
    loop {
        let text = summary_with(title, entries, reply_limit);
        if text.len() <= SUMMARY_MAX || reply_limit == 0 {
            return cut_chars(&text, SUMMARY_MAX);
        }
        reply_limit /= 2;
    }
}

fn summary_with(title: &str, entries: &[Entry], reply_limit: usize) -> String {
    let mut out = format!(
        "# Summary of the session \u{201c}{title}\u{201d}\n\n\
         This is what happened so far in another session; continue from it.\n"
    );
    let mut files: Vec<String> = Vec::new();
    for entry in entries {
        match entry {
            Entry::User {
                state: SendState::Failed { .. },
                ..
            } => {}
            Entry::User { message, .. } => {
                let text = entry_markdown(entry).unwrap_or_default();
                let who = match (&message.from, message.of_coris()) {
                    (Some(from), _) => {
                        format!("Another session, \u{201c}{}\u{201d}", from.peer.title)
                    }
                    (None, Some(coris)) => coris,
                    (None, None) => "User".to_owned(),
                };
                out.push_str(&format!("\n## {who}\n\n{}\n", text.trim()));
            }
            Entry::Agent { text, .. } => {
                let text = text.trim();
                let short = cut_chars(text, reply_limit);
                let more = if short.len() < text.len() { "…" } else { "" };
                out.push_str(&format!("\n## Agent\n\n{short}{more}\n"));
            }
            Entry::Tool(call) => {
                let target = call
                    .command
                    .clone()
                    .or_else(|| call.locations.first().map(|p| p.display().to_string()))
                    .unwrap_or_else(|| call.title.clone());
                out.push_str(&format!("- {} {target}\n", call.kind.verb()));
                if matches!(
                    call.kind,
                    ToolKind::Edit | ToolKind::Create | ToolKind::Delete | ToolKind::Move
                ) {
                    for path in &call.locations {
                        let path = path.display().to_string();
                        if !files.contains(&path) {
                            files.push(path);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !files.is_empty() {
        out.push_str(&format!("\n## Files changed\n\n{}\n", files.join("\n")));
    }
    out
}

/// At most `max` bytes of `text`, cut on a character boundary.
fn cut_chars(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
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

/// The first `lines` lines of a text wrapped at `columns` characters, and
/// how many follow; `None` when it has no more (`089`).
pub fn first_lines(text: &str, columns: usize, lines: usize) -> Option<(String, usize)> {
    let mut head = Vec::new();
    let (mut shown, mut all) = (0, 0);
    for line in text.trim_end().lines() {
        let pieces = wrap(line, columns.max(1));
        let take = pieces.len().min(lines - shown);
        if take > 0 {
            // Whatever draws it wraps it again.
            head.push(pieces[..take].join(" "));
        }
        shown += take;
        all += pieces.len();
    }
    (all > lines).then(|| (head.join("\n"), all - lines))
}

/// A line broken at spaces into pieces of at most `columns` characters; a
/// word longer than that is cut.
pub(crate) fn wrap(line: &str, columns: usize) -> Vec<String> {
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
            rewind_cursor: None,
            checkpoint: None,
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
    fn a_turn_the_agent_began_says_so() {
        assert_eq!(self_started_text(None), "Went on by itself");
        assert_eq!(
            self_started_text(Some("a command ended")),
            "Went on by itself \u{b7} a command ended"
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
            plan_comments: Default::default(),
            findings: Default::default(),
            comments: Default::default(),
            tasks: Vec::new(),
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
        assert_eq!(first_lines(&lines(6), 80, 6), None);
        assert_eq!(
            first_lines(&lines(9), 80, 6),
            Some((lines(6).trim_end().to_owned(), 3))
        );
        // A long paragraph is cut, not broken where it was counted to wrap.
        assert_eq!(
            first_lines("one two three four", 8, 2),
            Some(("one two three".to_owned(), 1))
        );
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
    fn the_cache_clock_counts_down_from_the_end_of_the_last_turn() {
        const MIN: u64 = 60_000;
        let at = |elapsed: u64| cache_clock(Some(60), Some(1_000), 1_000 + elapsed);
        let label = |elapsed: u64| at(elapsed).unwrap().label();
        assert_eq!(label(0), "warm for about 60 min");
        assert_eq!(
            at(0).unwrap().tooltip(),
            "Prompt cache: warm for about 60 min"
        );
        assert_eq!(label(54 * MIN + 1), "warm for about 5 min");
        assert!(!at(54 * MIN + 1).unwrap().is_ending());
        assert_eq!(label(55 * MIN), "warm for about 5 min");
        assert!(at(55 * MIN).unwrap().is_ending());
        assert_eq!(label(56 * MIN), "warm for about 4 min");
        assert_eq!(label(59 * MIN + 30_000), "warm for less than a minute");
        assert!(at(59 * MIN + 30_000).unwrap().is_ending());
        assert_eq!(at(60 * MIN), Some(CacheClock::Expired));
        assert_eq!(label(61 * MIN), "likely expired");
        assert!(!at(61 * MIN).unwrap().is_ending());
        assert_eq!(
            at(61 * MIN).unwrap().tooltip(),
            "Prompt cache: likely expired. The next message sends the whole context again."
        );
        // A clock set back does not lengthen the window.
        assert_eq!(
            cache_clock(Some(60), Some(5_000), 1_000),
            Some(CacheClock::Warm { left_ms: 60 * MIN })
        );
        // No window (Codex, the user's agents) or no finished turn: no clock.
        assert_eq!(cache_clock(None, Some(1_000), 2_000), None);
        assert_eq!(cache_clock(Some(60), None, 2_000), None);
        assert_eq!(
            cache_clock(crate::cache_window_minutes("claude-code"), Some(0), 0),
            Some(CacheClock::Warm { left_ms: 60 * MIN })
        );
        assert_eq!(crate::cache_window_minutes("codex"), None);
        assert_eq!(crate::cache_window_minutes("mine"), None);
    }

    #[test]
    fn a_session_has_no_cache_clock_during_a_turn_in_a_terminal_or_as_a_copy() {
        let mut info = crate::saved::tests::info();
        info.state = SessionState::Idle;
        info.last_turn_ended_at = Some(0);
        let warm = Some(CacheClock::Warm { left_ms: 3_540_000 });
        assert_eq!(session_cache_clock(&info, 60_000), warm);
        // Not connected (restored, idle-stopped): the clock goes on.
        info.connected = false;
        assert_eq!(session_cache_clock(&info, 60_000), warm);
        for live in [SessionState::Running, SessionState::NeedsApproval] {
            let mut running = info.clone();
            running.state = live;
            assert_eq!(session_cache_clock(&running, 60_000), None);
        }
        let mut terminal = info.clone();
        terminal.run_mode = RunMode::Terminal;
        assert_eq!(session_cache_clock(&terminal, 60_000), None);
        let mut copy = info.clone();
        copy.read_only = true;
        assert_eq!(session_cache_clock(&copy, 60_000), None);
        let mut codex = info.clone();
        codex.agent_id = "codex".into();
        assert_eq!(session_cache_clock(&codex, 60_000), None);
        info.last_turn_ended_at = None;
        assert_eq!(session_cache_clock(&info, 60_000), None);
    }

    #[test]
    fn the_before_clear_copy_is_closed_read_only_and_renamed() {
        let copy = before_clear_copy(&saved(vec![reply("hi")]), SessionId("s-new".into()));
        assert_eq!(copy.info.id, SessionId("s-new".into()));
        assert_eq!(copy.info.title, "Fix rounding (before clear)");
        assert!(copy.info.read_only && copy.info.closed && !copy.info.connected);
        assert!(copy.info.state.is_ended(), "a copy is never continued");
        assert_eq!(copy.entries.len(), 1);
    }

    #[test]
    fn dates_are_written_as_iso_days() {
        assert_eq!(date_text(0), "1970-01-01");
        assert_eq!(date_text(1_709_164_800_000), "2024-02-29");
    }

    #[test]
    fn the_export_lists_messages_tools_plan_and_footers_without_thoughts() {
        use crate::conversation::{PlanItem, ToolCall};
        let tool = ToolCall {
            id: "t".into(),
            kind: ToolKind::Read,
            title: "Read".into(),
            status: ToolStatus::Completed,
            locations: vec!["src/a.rs".into()],
            line: None,
            command: None,
            output: vec!["SECRET OUTPUT".into()],
            diffs: vec![],
            added: 0,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
            mcp: None,
            pictures: vec![],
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
        let (first, second) = n.lines(None);
        assert!(first.contains("about 84k tokens") && first.contains("(42% of the window)"));
        assert!(first.ends_with("again, likely without the cache."));
        assert_eq!(second, None);
        assert!(
            n.lines(Some(CacheClock::Expired))
                .0
                .ends_with("again, likely without the cache.")
        );
        assert!(
            n.lines(Some(CacheClock::Warm {
                left_ms: 28 * 60_000 + 30_000
            }))
            .0
            .ends_with("again, likely from the cache (warm for about 28 min).")
        );
        let (_, second) = reopen_notice(&usage(Some((900, 1000)), Some("$0.84")))
            .unwrap()
            .lines(None);
        assert_eq!(second.as_deref(), Some("So far this session cost $0.84."));
        assert!(
            reopen_notice(&usage(Some((900, 1000)), None))
                .unwrap()
                .lines(None)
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
        assert_eq!(r.mcp_tools.len(), 8);
        assert_eq!(
            r.mcp_tools[0],
            McpToolUsage {
                server: "claude_ai_Claude_Docs".into(),
                tool: "batch".into(),
                tokens: 161,
            }
        );
        assert_eq!(
            r.memory_files,
            vec![("/Users/me/.claude/CLAUDE.md".to_owned(), 135)]
        );
        assert_eq!(r.skills.len(), 16);
        assert_eq!(r.skills[0].0, "paseo");
        assert!(r.skills.iter().all(|(_, tokens)| *tokens > 0));
    }

    #[test]
    fn deferred_and_instruction_rows_have_their_own_categories() {
        let r = context_report(&fixture()).unwrap();
        let names: Vec<&Category> = r.categories.iter().map(|(c, _)| c).collect();
        assert!(names.contains(&&Category::McpInstructions));
        assert!(names.contains(&&Category::McpToolsDeferred));
        assert!(names.contains(&&Category::SystemToolsDeferred));
        let deferred: Vec<&Category> = names.into_iter().filter(|c| c.deferred()).collect();
        assert_eq!(
            deferred,
            [&Category::McpToolsDeferred, &Category::SystemToolsDeferred]
        );
    }

    #[test]
    fn a_context_answer_that_is_not_a_report_comes_back_as_text() {
        assert_eq!(context_report("hello"), Err("hello".to_owned()));
        assert!(context_report("Tokens: nope").is_err());
    }

    #[test]
    fn a_summary_keeps_messages_cuts_replies_and_lists_files() {
        let long = "word ".repeat(400);
        let call = crate::ToolCall {
            id: "t1".into(),
            kind: ToolKind::Edit,
            title: "Edit refund.rs".into(),
            status: ToolStatus::Completed,
            locations: vec!["src/refund.rs".into()],
            line: None,
            command: None,
            output: vec![],
            diffs: vec![],
            added: 3,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
            mcp: None,
            pictures: vec![],
        };
        let entries = vec![
            user(OutgoingMessage::text("Add a refund endpoint")),
            Entry::Agent {
                text: long.clone(),
                message_id: None,
                at: 0,
            },
            Entry::Tool(call),
        ];
        let text = fork_summary("Refund", &entries);
        assert!(text.contains("\u{201c}Refund\u{201d}"));
        assert!(text.contains("## User\n\nAdd a refund endpoint"));
        assert!(text.contains("…"));
        assert!(!text.contains(long.trim()));
        assert!(text.contains("- Edit src/refund.rs"));
        assert!(text.contains("## Files changed\n\nsrc/refund.rs"));
    }

    #[test]
    fn a_summary_fits_in_24_kb() {
        let entries: Vec<Entry> = (0..200)
            .flat_map(|i| {
                [
                    user(OutgoingMessage::text(format!("message {i}"))),
                    Entry::Agent {
                        text: "é".repeat(2000),
                        message_id: None,
                        at: 0,
                    },
                ]
            })
            .collect();
        let text = fork_summary("Long", &entries);
        assert!(text.len() <= 24 * 1024);
        assert!(text.contains("message 0"));
    }

    /// `069`: the plan and what was answered, without its call.
    #[test]
    fn a_plan_is_in_the_markdown_with_its_answer() {
        let mut c = crate::Conversation::default();
        c.apply(crate::Update::ToolCall(crate::ToolCallFields {
            id: "t".into(),
            title: Some("Approve Plan".into()),
            ..Default::default()
        }));
        c.apply(crate::Update::PlanRequest {
            request: crate::PermissionRequest {
                id: crate::RequestId(1),
                tool_call: "t".into(),
                title: "Approve Plan".into(),
                kind: crate::PermissionKind::Plan,
                command: None,
                diffs: vec![],
                options: vec![],
                state: PermissionState::Pending,
                reason: None,
            },
            text: "# Refunds\n\n1. test\n".into(),
        });
        c.apply(crate::Update::PermissionDismissed {
            id: crate::RequestId(1),
        });
        let text = to_markdown(&saved(vec![]).info, c.entries());
        assert!(
            text.ends_with("\n## Plan\n\n# Refunds\n\n1. test\n\n_Changes asked_\n"),
            "{text}"
        );
        assert!(!text.contains("Approve Plan"));
    }

    /// `088` FR-009: a picture is named, and its data stays out.
    #[test]
    fn a_picture_is_named_in_the_markdown_without_its_data() {
        let png = crate::testing::png(3, 2);
        let mut c = crate::Conversation::default();
        c.apply(crate::Update::ToolCall(crate::ToolCallFields {
            id: "t".into(),
            title: Some("browser: browser_take_screenshot".into()),
            status: Some(ToolStatus::Completed),
            pictures: Some(vec![
                crate::ToolPicture::read("image/png", &png, 0),
                crate::ToolPicture::read("image/tiff", "AAAA", 0),
            ]),
            ..Default::default()
        }));
        let text = to_markdown(&saved(vec![]).info, c.entries());
        assert!(
            text.contains(
                "- Tool browser: browser_take_screenshot · done\n  - Picture, 3 × 2, 1 KB\n  \
                 - Picture not shown: image/tiff, 1 KB. Coris cannot draw this kind."
            ),
            "{text}"
        );
        assert!(!text.contains(&png[..20]));
    }

    /// `089` FR-011: who wrote a message, and what an agent did with other
    /// sessions, are in the export and in a summary.
    #[test]
    fn a_message_of_a_session_names_it_and_a_step_is_a_line() {
        use crate::between::{By, FromSession, How, Peer, SessionCall, SessionStep, StepState};
        let peer = Peer {
            id: crate::SessionId("a".into()),
            title: "API".into(),
            agent: "Claude Code".into(),
        };
        let message = OutgoingMessage {
            from: Some(FromSession {
                peer: peer.clone(),
                step: 1,
            }),
            ..OutgoingMessage::text("/compact now")
        };
        let step = SessionStep {
            id: crate::RequestId(1),
            at: 1,
            tool_call: None,
            call: SessionCall::Message { text: "x".into() },
            with: Some(peer),
            state: StepState::Done {
                by: By::Once,
                how: How::Started,
            },
        };
        let entries = vec![user(message), Entry::Session(Box::new(step))];
        // Copied as it was written, without Coris's line.
        assert_eq!(entry_markdown(&entries[0]).as_deref(), Some("/compact now"));
        let md = to_markdown(&saved(entries.clone()).info, &entries);
        assert!(
            md.contains("## Message from \u{201c}API\u{201d} (Claude Code)\n\n/compact now"),
            "{md}"
        );
        assert!(
            md.contains("- Sent a message to \u{201c}API\u{201d} \u{b7} You allowed it once"),
            "{md}"
        );
        assert!(!md.contains("## You"));
        let summary = fork_summary("Cart", &entries);
        assert!(
            summary.contains("## Another session, \u{201c}API\u{201d}"),
            "{summary}"
        );
        assert!(!summary.contains("## User"));
    }
}
