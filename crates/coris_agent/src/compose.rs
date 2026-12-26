//! Drafting a message: tokens, quotes, attachments, mentions, and the prompt
//! parts they become (research R4, R10).
//!
//! Everything here is plain data and pure functions (Principle I). Only
//! `acp.rs` turns a [`PromptPart`] into a protocol content block.

use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::SessionId;

/// Largest text file that can be attached.
pub const MAX_TEXT_FILE_BYTES: u64 = 1024 * 1024;
/// Largest image that can be attached.
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;

/// What the composer holds. Kept per session, in memory, like the draft text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    /// The text as typed; a token's text (`/review`, `@orders.rs:40–43`) is in it.
    pub text: String,
    pub tokens: Vec<DraftToken>,
    pub quotes: Vec<Quote>,
    pub attachments: Vec<Attachment>,
}

/// A skill or a mention inside the draft's text. It moves and deletes as one
/// character (US5.8).
#[derive(Debug, Clone, PartialEq)]
pub struct DraftToken {
    /// Byte range in [`Draft::text`].
    pub range: Range<usize>,
    pub kind: TokenKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    /// One of the session's commands (FR-011).
    Skill(String),
    Mention(Mention),
}

/// Text selected from one agent reply (FR-008).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub text: String,
}

/// A file or an image the user attached (US4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub source: AttachmentSource,
    #[serde(default = "AttachmentState::ok")]
    pub state: AttachmentState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentSource {
    File {
        path: PathBuf,
        /// The first 8 KB are valid UTF-8 with no NUL byte.
        text: bool,
        /// Read when the message is sent. Not saved: a restored message that
        /// is retried reads the file again.
        #[serde(skip)]
        content: Option<Arc<str>>,
    },
    Image {
        mime: String,
        /// In memory only: after a restore the image is "no longer available".
        #[serde(skip)]
        bytes: Option<Arc<[u8]>>,
    },
    /// Text that is in no file, such as the end of a check's log (`074`).
    /// Saved with the message.
    Text { content: String },
}

/// Anything other than `Ok` blocks Send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttachmentState {
    Ok,
    Unsupported { agent: String },
    Unreadable { reason: String },
    Missing,
}

impl AttachmentState {
    fn ok() -> Self {
        Self::Ok
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MentionKind {
    File,
    FileRange,
    Symbol,
    Session,
    Problems,
    Changes,
    Terminal,
    Url,
}

/// What a mention points at. Read when the message is sent, never before
/// (FR-012).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MentionTarget {
    Path(PathBuf),
    Range {
        path: PathBuf,
        lines: RangeInclusive<u32>,
    },
    Session(SessionId),
    Folder(PathBuf),
    Terminal(u64),
    Url(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub kind: MentionKind,
    /// The chip's text, such as "orders.rs:40–43" or "3 in api".
    pub label: String,
    pub target: MentionTarget,
}

/// A message frozen at Send. Retry resends exactly this (FR-001).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingMessage {
    /// The typed text, tokens written as their text.
    pub text: String,
    #[serde(default)]
    pub quotes: Vec<Quote>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub mentions: Vec<Mention>,
    /// What the mentions held when the message was sent.
    #[serde(default)]
    pub resolved: Vec<ResolvedContext>,
    /// Coris's summary of the session a fork came from, sent before the
    /// text to an agent that did not have the conversation (`064` R8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<SessionContext>,
    /// The findings of a code review it asks to fix (`087`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<crate::findings::ToFix>,
    /// The session whose agent wrote it: not the user's word (`089`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<crate::between::FromSession>,
    /// "Fix failing checks" sent it, not the user (`074`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixing: Option<crate::pull_request::FixOf>,
    /// The session whose agent wrote this prompt of a part, which the user
    /// started as it stands (`090`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<Box<crate::between::Peer>>,
    /// What the parts of a split did, from Coris (`090`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub results: Option<Box<crate::split::Results>>,
}

impl OutgoingMessage {
    /// The user wrote it or sent it.
    pub fn is_users(&self) -> bool {
        self.from.is_none() && self.fixing.is_none() && self.results.is_none()
    }

    /// How a message of Coris itself is named, that no session wrote.
    pub fn of_coris(&self) -> Option<String> {
        let results = self.results.as_ref().map(|r| r.title());
        results.or_else(|| self.fixing.as_ref().map(|f| f.text()))
    }

    /// The results of a split, for the session that proposed it.
    pub fn of_results(results: crate::split::Results) -> Self {
        OutgoingMessage {
            text: results.text(),
            results: Some(Box::new(results)),
            ..Default::default()
        }
    }
}

/// A summary of another session, sent as context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionContext {
    /// The session it summarises, for the chip on the message.
    pub title: String,
    /// Markdown.
    pub text: String,
}

/// Where the summary of a forked session is sent from.
const SUMMARY_URI: &str = "coris://session-summary";
/// Where an attached text that is in no file is sent from (`074`).
const TEXT_URI: &str = "coris://attached-text";

/// One mention read at Send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedContext {
    pub mention_index: usize,
    pub uri: String,
    /// `None` means the item is sent as a link.
    pub text: Option<String>,
}

/// What the agent accepts in a prompt (research R1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptCaps {
    pub image: bool,
    pub embedded_context: bool,
}

/// A piece of a prompt, in Coris's own terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptPart {
    Text(String),
    Image {
        mime: String,
        data: Arc<[u8]>,
    },
    Link {
        uri: String,
        name: String,
        mime: Option<String>,
        size: Option<u64>,
    },
    Embedded {
        uri: String,
        mime: Option<String>,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ComposeError {
    #[error("The agent does not take images")]
    ImageUnsupported,
    #[error("Attachment {0} is not ready")]
    AttachmentNotReady(u32),
    #[error("Mention {0} is no longer available")]
    MentionGone(usize),
    #[error("Nothing to send")]
    Empty,
}

impl OutgoingMessage {
    /// A message of plain text.
    pub fn text(text: impl Into<String>) -> Self {
        OutgoingMessage {
            text: text.into(),
            ..Default::default()
        }
    }
}

impl From<&str> for OutgoingMessage {
    fn from(text: &str) -> Self {
        OutgoingMessage::text(text)
    }
}

impl From<String> for OutgoingMessage {
    fn from(text: String) -> Self {
        OutgoingMessage::text(text)
    }
}

/// What an "@" or "/" asks for in the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// "@": a mention.
    Mention,
    /// "/": a skill.
    Skill,
}

/// A trigger being typed: where it starts and what follows it up to the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub kind: TriggerKind,
    /// Byte index of the "@" or "/".
    pub start: usize,
    pub query: String,
}

/// The trigger the caret is in: an "@" or a "/" at the start of the text or
/// after whitespace. A "/" inside a path and an "@" inside an address open
/// nothing (US5.1, US5.5).
pub fn trigger_at(text: &str, caret: usize) -> Option<Trigger> {
    let before = text.get(..caret)?;
    let start = before.rfind(char::is_whitespace).map_or(0, |i| {
        i + before[i..].chars().next().map_or(1, char::len_utf8)
    });
    let word = &before[start..];
    let kind = match word.chars().next()? {
        '@' => TriggerKind::Mention,
        '/' => TriggerKind::Skill,
        _ => return None,
    };
    Some(Trigger {
        kind,
        start,
        query: word[1..].to_owned(),
    })
}

/// A control of Coris that does what a command of an agent's own terminal
/// does (`085` US5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnControl {
    Model,
    Login,
    Logout,
    Folders,
}

/// The control of Coris a message that is only a command means, when the
/// agent does not offer that command itself.
pub fn own_control(text: &str, commands: &[crate::SlashCommand]) -> Option<OwnControl> {
    let name = text.trim().strip_prefix('/')?;
    let control = match name {
        "model" | "effort" | "fast" => OwnControl::Model,
        "login" => OwnControl::Login,
        "logout" => OwnControl::Logout,
        "add-dir" => OwnControl::Folders,
        _ => return None,
    };
    (!commands.iter().any(|c| c.name == name)).then_some(control)
}

/// The skills a query matches: names that start with it, then those that
/// contain it, case ignored; all of them for an empty query.
pub fn filter_skills<'a>(
    commands: &'a [crate::SlashCommand],
    query: &str,
) -> Vec<&'a crate::SlashCommand> {
    let query = query.to_lowercase();
    let (mut first, mut then) = (Vec::new(), Vec::new());
    for command in commands {
        let name = command.name.to_lowercase();
        if name.starts_with(&query) {
            first.push(command);
        } else if name.contains(&query) {
            then.push(command);
        }
    }
    first.extend(then);
    first
}

/// What the workspace can offer behind an "@", filled in by the UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MentionSources {
    pub files: bool,
    pub symbols: bool,
    pub problems: bool,
    pub sessions: bool,
    pub changes: bool,
    pub terminal: bool,
}

/// The kinds an "@" lists: those with a source, and those that need the
/// agent to take embedded context only when it does (US5.1, US5.4). A URL is
/// always there.
pub fn mention_kinds(sources: &MentionSources, caps: PromptCaps) -> Vec<MentionKind> {
    let embedded = caps.embedded_context;
    [
        (sources.files, MentionKind::File),
        (sources.symbols, MentionKind::Symbol),
        (sources.sessions && embedded, MentionKind::Session),
        (sources.problems && embedded, MentionKind::Problems),
        (sources.changes && embedded, MentionKind::Changes),
        (sources.terminal && embedded, MentionKind::Terminal),
        (true, MentionKind::Url),
    ]
    .into_iter()
    .filter_map(|(offered, kind)| offered.then_some(kind))
    .collect()
}

/// Lines copied in the editor: a paste of the same text becomes a range
/// chip (US5.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorCopy {
    pub path: PathBuf,
    pub lines: RangeInclusive<u32>,
    pub text: String,
}

impl EditorCopy {
    pub fn matches(&self, pasted: &str) -> bool {
        !self.text.is_empty() && pasted.trim_end() == self.text.trim_end()
    }

    /// "orders.rs:40–43", or "orders.rs:40" for one line.
    pub fn label(&self) -> String {
        let name = self
            .path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (first, last) = (*self.lines.start(), *self.lines.end());
        if first == last {
            format!("{name}:{first}")
        } else {
            format!("{name}:{first}\u{2013}{last}")
        }
    }
}

/// What the UI gathered for one mention at Send.
#[derive(Debug, Clone)]
pub enum MentionInput {
    /// A file's text.
    Text(String),
    /// The target is gone.
    Missing,
    Session(Box<crate::SavedSession>),
    /// The patch of the changes.
    Diff(String),
    /// The last lines of a terminal.
    Lines(Vec<String>),
}

/// The scrollback lines a terminal mention sends.
pub const TERMINAL_LINES: usize = 200;

/// The revision Changes compares with: the worktree's base branch, else
/// `HEAD`.
pub fn changes_base(worktree_base: Option<&str>) -> &str {
    worktree_base.unwrap_or("HEAD")
}

/// A mention read at Send, as what the agent gets (research R4, R11). A URL
/// never reads its input and goes as a link; a target that is gone is
/// `MentionGone`.
pub fn resolve_mention(
    index: usize,
    mention: &Mention,
    input: MentionInput,
) -> Result<ResolvedContext, ComposeError> {
    let gone = || ComposeError::MentionGone(index);
    let resolved = |uri: String, text: Option<String>| ResolvedContext {
        mention_index: index,
        uri,
        text,
    };
    match (&mention.target, input) {
        (MentionTarget::Url(url), _) => Ok(resolved(url.clone(), None)),
        (_, MentionInput::Missing) => Err(gone()),
        (MentionTarget::Path(path), MentionInput::Text(text)) => {
            Ok(resolved(file_uri(path), Some(text)))
        }
        (MentionTarget::Range { path, lines }, MentionInput::Text(text)) => {
            let (first, last) = (*lines.start() as usize, *lines.end() as usize);
            let slice: Vec<&str> = text
                .lines()
                .skip(first.saturating_sub(1))
                .take(last + 1 - first.max(1))
                .collect();
            Ok(resolved(
                format!("{}#L{first}-L{last}", file_uri(path)),
                Some(slice.join("\n")),
            ))
        }
        (MentionTarget::Session(id), MentionInput::Session(saved)) => Ok(resolved(
            format!("coris://session/{}", id.0),
            Some(crate::transcript::session_context(&saved)),
        )),
        (MentionTarget::Folder(folder), MentionInput::Text(text)) => {
            let uri = match mention.kind {
                MentionKind::Problems => "coris://problems",
                _ => "coris://context",
            };
            let _ = folder;
            Ok(resolved(uri.to_owned(), Some(text)))
        }
        (MentionTarget::Folder(_), MentionInput::Diff(patch)) => {
            Ok(resolved("coris://changes".to_owned(), Some(patch)))
        }
        (MentionTarget::Terminal(n), MentionInput::Lines(lines)) => Ok(resolved(
            format!("coris://terminal/{n}"),
            Some(lines.join("\n")),
        )),
        _ => Err(gone()),
    }
}

/// How many bytes of a file say whether it is text.
const SNIFF_BYTES: usize = 8 * 1024;

/// A file for the attachment row: its size and kind, read from the disk
/// without reading it whole. Too big or unreadable files come back with the
/// reason in their state (data-model.md `Attachment.size` and `.state`).
pub fn check_file(id: u32, path: &Path) -> Attachment {
    use std::io::Read as _;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut attachment = Attachment {
        id,
        name,
        size: 0,
        source: AttachmentSource::File {
            path: path.to_path_buf(),
            text: false,
            content: None,
        },
        state: AttachmentState::Ok,
    };
    let opened = std::fs::File::open(path).and_then(|f| Ok((f.metadata()?, f)));
    let (meta, mut file) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            attachment.state = AttachmentState::Unreadable {
                reason: error.to_string(),
            };
            return attachment;
        }
    };
    attachment.size = meta.len();
    let mut head = vec![0; SNIFF_BYTES];
    let read = file.read(&mut head).unwrap_or(0);
    head.truncate(read);
    let text = is_text(&head);
    if let AttachmentSource::File { text: t, .. } = &mut attachment.source {
        *t = text;
    }
    if text && meta.len() > MAX_TEXT_FILE_BYTES {
        attachment.state = AttachmentState::Unreadable {
            reason: format!("{} is over the 1 MB limit for text files", attachment.name),
        };
    }
    attachment
}

/// An image from the clipboard, for the attachment row.
pub fn check_image(id: u32, name: &str, mime: &str, bytes: Arc<[u8]>) -> Attachment {
    let size = bytes.len() as u64;
    let state = if size > MAX_IMAGE_BYTES {
        AttachmentState::Unreadable {
            reason: format!("{name} is over the 5 MB limit for images"),
        }
    } else {
        AttachmentState::Ok
    };
    Attachment {
        id,
        name: name.to_owned(),
        size,
        source: AttachmentSource::Image {
            mime: mime.to_owned(),
            bytes: Some(bytes),
        },
        state,
    }
}

/// UTF-8 with no NUL byte in the first bytes of a file; a character cut at
/// the end of the sample still counts.
fn is_text(head: &[u8]) -> bool {
    if head.contains(&0) {
        return false;
    }
    match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none(),
    }
}

/// What the attachment is now, for the agent it will go to: an image the
/// agent does not take is `Unsupported`; a size or read failure stays.
pub fn attachment_state(attachment: &Attachment, caps: PromptCaps, agent: &str) -> AttachmentState {
    match (&attachment.state, &attachment.source) {
        (
            AttachmentState::Ok | AttachmentState::Unsupported { .. },
            AttachmentSource::Image { .. },
        ) if !caps.image => AttachmentState::Unsupported {
            agent: agent.to_owned(),
        },
        (AttachmentState::Unsupported { .. }, _) => AttachmentState::Ok,
        (state, _) => state.clone(),
    }
}

/// Reads a text file's content when the message is sent; a file that is
/// gone becomes `Missing`, one that cannot be read `Unreadable`.
pub fn read_attachment(attachment: &mut Attachment) {
    let AttachmentSource::File {
        path,
        text,
        content,
    } = &mut attachment.source
    else {
        return;
    };
    if !*text {
        return;
    }
    match std::fs::read_to_string(&*path) {
        Ok(read) => *content = Some(read.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            attachment.state = AttachmentState::Missing;
        }
        Err(e) => {
            attachment.state = AttachmentState::Unreadable {
                reason: e.to_string(),
            };
        }
    }
}

/// Freezes the draft at Send: its tokens stay in the text, and the mentions
/// among them are listed in order.
pub fn freeze(draft: &Draft) -> OutgoingMessage {
    let mut tokens: Vec<&DraftToken> = draft.tokens.iter().collect();
    tokens.sort_by_key(|t| t.range.start);
    OutgoingMessage {
        from: None,
        fixing: None,
        proposed_by: None,
        results: None,
        text: draft.text.clone(),
        quotes: draft.quotes.clone(),
        attachments: draft.attachments.clone(),
        mentions: tokens
            .into_iter()
            .filter_map(|t| match &t.kind {
                TokenKind::Mention(m) => Some(m.clone()),
                TokenKind::Skill(_) => None,
            })
            .collect(),
        resolved: Vec::new(),
        context: None,
        findings: Vec::new(),
    }
}

/// `file://` URI of an absolute path.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

/// Markdown block quote of one quote.
/// What Quote types into the draft at the caret (`037`): `text` as a block
/// quote on lines of its own, then a blank line, so the reply typed after
/// it is not read as part of the quote. `before` and `after` are the draft's
/// text on each side of the caret.
pub fn quote_insertion(text: &str, before: &str, after: &str) -> String {
    let mut out = String::new();
    if !before.is_empty() && !before.ends_with('\n') {
        out.push_str("\n\n");
    } else if !before.is_empty() && !before.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(&block_quote(text.trim_end_matches('\n')));
    out.push_str(if after.starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    });
    out
}

fn block_quote(text: &str) -> String {
    text.lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text of a prompt: quotes as block quotes, then the typed text. A
/// message of a session begins with where it is from, and its text is as it
/// was written (`089`).
pub fn prompt_text(msg: &OutgoingMessage) -> String {
    if let Some(from) = &msg.from {
        return format!("{}\n\n{}", crate::between::source_line(from), msg.text);
    }
    // Word for word what the user approved, and what Coris measured (`090`).
    if msg.proposed_by.is_some() || msg.results.is_some() {
        return msg.text.clone();
    }
    let mut blocks: Vec<String> = msg.quotes.iter().map(|q| block_quote(&q.text)).collect();
    if !msg.text.trim().is_empty() {
        blocks.push(crate::lists::to_markdown(&msg.text));
    }
    blocks.join("\n\n")
}

/// The parts of a prompt (research R4): quotes first, then the text as one
/// text part, then one part per attachment and per mention.
pub fn compose_prompt(
    msg: &OutgoingMessage,
    caps: PromptCaps,
) -> Result<Vec<PromptPart>, ComposeError> {
    if msg.text.trim().is_empty()
        && msg.quotes.is_empty()
        && msg.attachments.is_empty()
        && msg.mentions.is_empty()
    {
        return Err(ComposeError::Empty);
    }
    let mut parts = Vec::new();

    // The summary first, so the message reads after its context (`064` R8).
    if let Some(context) = &msg.context {
        parts.push(if caps.embedded_context {
            PromptPart::Embedded {
                uri: SUMMARY_URI.to_owned(),
                mime: Some("text/markdown".to_owned()),
                text: context.text.clone(),
            }
        } else {
            PromptPart::Text(context.text.clone())
        });
    }

    let text = prompt_text(msg);
    if !text.is_empty() {
        parts.push(PromptPart::Text(text));
    }

    for attachment in &msg.attachments {
        if attachment.state != AttachmentState::Ok {
            return Err(ComposeError::AttachmentNotReady(attachment.id));
        }
        match &attachment.source {
            AttachmentSource::Image { mime, bytes } => {
                if !caps.image {
                    return Err(ComposeError::ImageUnsupported);
                }
                let Some(data) = bytes else {
                    return Err(ComposeError::AttachmentNotReady(attachment.id));
                };
                parts.push(PromptPart::Image {
                    mime: mime.clone(),
                    data: data.clone(),
                });
            }
            AttachmentSource::Text { content } => parts.push(if caps.embedded_context {
                PromptPart::Embedded {
                    uri: TEXT_URI.to_owned(),
                    mime: Some("text/plain".to_owned()),
                    text: content.clone(),
                }
            } else {
                PromptPart::Text(content.clone())
            }),
            AttachmentSource::File {
                path,
                text,
                content,
            } => {
                let uri = file_uri(path);
                match content {
                    Some(content) if *text && caps.embedded_context => {
                        parts.push(PromptPart::Embedded {
                            uri,
                            mime: Some("text/plain".to_owned()),
                            text: content.to_string(),
                        });
                    }
                    _ => parts.push(PromptPart::Link {
                        uri,
                        name: attachment.name.clone(),
                        mime: None,
                        size: Some(attachment.size),
                    }),
                }
            }
        }
    }

    for (index, mention) in msg.mentions.iter().enumerate() {
        let resolved = msg.resolved.iter().find(|r| r.mention_index == index);
        match mention.kind {
            MentionKind::Url => {
                let MentionTarget::Url(url) = &mention.target else {
                    return Err(ComposeError::MentionGone(index));
                };
                parts.push(PromptPart::Link {
                    uri: url.clone(),
                    name: mention.label.clone(),
                    mime: None,
                    size: None,
                });
            }
            MentionKind::File | MentionKind::FileRange | MentionKind::Symbol => {
                if caps.embedded_context {
                    let Some(ResolvedContext {
                        uri,
                        text: Some(text),
                        ..
                    }) = resolved
                    else {
                        return Err(ComposeError::MentionGone(index));
                    };
                    parts.push(PromptPart::Embedded {
                        uri: uri.clone(),
                        mime: Some("text/plain".to_owned()),
                        text: text.clone(),
                    });
                } else {
                    let uri = match (&mention.target, resolved) {
                        (_, Some(r)) => r.uri.clone(),
                        (MentionTarget::Path(p), None)
                        | (MentionTarget::Range { path: p, .. }, None) => file_uri(p),
                        _ => return Err(ComposeError::MentionGone(index)),
                    };
                    parts.push(PromptPart::Link {
                        uri,
                        name: mention.label.clone(),
                        mime: None,
                        size: None,
                    });
                }
            }
            MentionKind::Session
            | MentionKind::Problems
            | MentionKind::Changes
            | MentionKind::Terminal => {
                // Only offered with embedded context (US5.4); without it, or
                // without what was read at Send, the mention cannot go out.
                let Some(ResolvedContext {
                    uri,
                    text: Some(text),
                    ..
                }) = resolved
                else {
                    return Err(ComposeError::MentionGone(index));
                };
                if !caps.embedded_context {
                    return Err(ComposeError::MentionGone(index));
                }
                parts.push(PromptPart::Embedded {
                    uri: uri.clone(),
                    mime: Some("text/markdown".to_owned()),
                    text: text.clone(),
                });
            }
        }
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: PromptCaps = PromptCaps {
        image: true,
        embedded_context: true,
    };
    const NONE: PromptCaps = PromptCaps {
        image: false,
        embedded_context: false,
    };

    fn text_file(id: u32, content: Option<&str>) -> Attachment {
        Attachment {
            id,
            name: "ci-log.txt".into(),
            size: 48,
            source: AttachmentSource::File {
                path: PathBuf::from("/work/ci-log.txt"),
                text: true,
                content: content.map(Arc::from),
            },
            state: AttachmentState::Ok,
        }
    }

    fn image(id: u32, bytes: Option<&[u8]>) -> Attachment {
        Attachment {
            id,
            name: "shot.png".into(),
            size: 4,
            source: AttachmentSource::Image {
                mime: "image/png".into(),
                bytes: bytes.map(Arc::from),
            },
            state: AttachmentState::Ok,
        }
    }

    fn mention(kind: MentionKind, target: MentionTarget) -> Mention {
        Mention {
            kind,
            label: "label".into(),
            target,
        }
    }

    fn msg(text: &str) -> OutgoingMessage {
        OutgoingMessage {
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_summary_goes_first_embedded_or_as_text() {
        let message = OutgoingMessage {
            context: Some(SessionContext {
                title: "Refund".into(),
                text: "# Refund\n".into(),
            }),
            ..msg("go on")
        };
        let parts = compose_prompt(&message, ALL).unwrap();
        assert_eq!(
            parts,
            [
                PromptPart::Embedded {
                    uri: "coris://session-summary".into(),
                    mime: Some("text/markdown".into()),
                    text: "# Refund\n".into(),
                },
                PromptPart::Text("go on".into()),
            ]
        );
        let parts = compose_prompt(&message, NONE).unwrap();
        assert_eq!(
            parts,
            [
                PromptPart::Text("# Refund\n".into()),
                PromptPart::Text("go on".into()),
            ]
        );
    }

    #[test]
    fn freeze_keeps_token_text_and_lists_mentions_in_order() {
        let draft = Draft {
            text: "fix @b.rs then /review @a.rs".into(),
            tokens: vec![
                DraftToken {
                    range: 22..28,
                    kind: TokenKind::Mention(mention(
                        MentionKind::File,
                        MentionTarget::Path("/a.rs".into()),
                    )),
                },
                DraftToken {
                    range: 4..9,
                    kind: TokenKind::Mention(mention(
                        MentionKind::File,
                        MentionTarget::Path("/b.rs".into()),
                    )),
                },
                DraftToken {
                    range: 15..22,
                    kind: TokenKind::Skill("review".into()),
                },
            ],
            ..Default::default()
        };
        let out = freeze(&draft);
        assert_eq!(out.text, "fix @b.rs then /review @a.rs");
        assert_eq!(out.mentions.len(), 2);
        assert_eq!(out.mentions[0].target, MentionTarget::Path("/b.rs".into()));
        assert_eq!(out.mentions[1].target, MentionTarget::Path("/a.rs".into()));
    }

    #[test]
    fn text_only_is_one_text_part() {
        let parts = compose_prompt(&msg("hello"), NONE).unwrap();
        assert_eq!(parts, vec![PromptPart::Text("hello".into())]);
    }

    #[test]
    fn quotes_come_first_as_block_quotes_in_order() {
        let mut m = msg("Use 422 here instead.");
        m.quotes = vec![
            Quote {
                text: "one\n\ntwo".into(),
            },
            Quote {
                text: "three".into(),
            },
        ];
        let parts = compose_prompt(&m, NONE).unwrap();
        assert_eq!(
            parts,
            vec![PromptPart::Text(
                "> one\n>\n> two\n\n> three\n\nUse 422 here instead.".into()
            )]
        );
    }

    #[test]
    fn a_quote_goes_on_its_own_lines_with_a_blank_line_after() {
        // An empty draft: the quote, then a blank line to type under.
        assert_eq!(quote_insertion("a\nb", "", ""), "> a\n> b\n\n");
        // After text on the same line: a blank line first.
        assert_eq!(quote_insertion("q", "see", ""), "\n\n> q\n\n");
        // At the start of a line under a paragraph: a blank line first.
        assert_eq!(quote_insertion("q", "first\n", ""), "\n> q\n\n");
        // After a blank line already there: nothing more before it.
        assert_eq!(quote_insertion("q", "first\n\n", ""), "> q\n\n");
        // A line break after the caret makes the blank line.
        assert_eq!(quote_insertion("q", "", "\nrest"), "> q\n");
        // A trailing newline in the selection adds no empty quote line.
        assert_eq!(quote_insertion("q\n", "", ""), "> q\n\n");
    }

    #[test]
    fn quotes_alone_are_sent() {
        let mut m = msg("");
        m.quotes = vec![Quote { text: "q".into() }];
        assert_eq!(
            compose_prompt(&m, NONE).unwrap(),
            vec![PromptPart::Text("> q".into())]
        );
    }

    #[test]
    fn nothing_is_empty() {
        assert_eq!(compose_prompt(&msg("  \n"), ALL), Err(ComposeError::Empty));
    }

    #[test]
    fn text_file_is_embedded_with_embedded_context() {
        let mut m = msg("see");
        m.attachments = vec![text_file(1, Some("log"))];
        let parts = compose_prompt(&m, ALL).unwrap();
        assert_eq!(
            parts[1],
            PromptPart::Embedded {
                uri: "file:///work/ci-log.txt".into(),
                mime: Some("text/plain".into()),
                text: "log".into()
            }
        );
    }

    #[test]
    fn text_file_is_a_link_without_embedded_context() {
        let mut m = msg("see");
        m.attachments = vec![text_file(1, Some("log"))];
        let parts = compose_prompt(&m, NONE).unwrap();
        assert!(
            matches!(&parts[1], PromptPart::Link { uri, .. } if uri == "file:///work/ci-log.txt")
        );
    }

    #[test]
    fn binary_file_is_always_a_link() {
        let mut a = text_file(1, None);
        a.source = AttachmentSource::File {
            path: "/work/a.bin".into(),
            text: false,
            content: None,
        };
        let mut m = msg("see");
        m.attachments = vec![a];
        let parts = compose_prompt(&m, ALL).unwrap();
        assert!(matches!(&parts[1], PromptPart::Link { .. }));
    }

    #[test]
    fn image_is_sent_when_the_agent_takes_images() {
        let mut m = msg("look");
        m.attachments = vec![image(1, Some(&[1, 2, 3, 4]))];
        let parts = compose_prompt(&m, ALL).unwrap();
        assert!(matches!(&parts[1], PromptPart::Image { mime, .. } if mime == "image/png"));
    }

    #[test]
    fn image_for_an_agent_without_images_is_an_error() {
        let mut m = msg("look");
        m.attachments = vec![image(1, Some(&[1]))];
        assert_eq!(
            compose_prompt(&m, NONE),
            Err(ComposeError::ImageUnsupported)
        );
    }

    #[test]
    fn image_without_bytes_is_not_ready() {
        let mut m = msg("look");
        m.attachments = vec![image(7, None)];
        assert_eq!(
            compose_prompt(&m, ALL),
            Err(ComposeError::AttachmentNotReady(7))
        );
    }

    #[test]
    fn attachment_not_ok_blocks() {
        let mut a = text_file(3, Some("x"));
        a.state = AttachmentState::Missing;
        let mut m = msg("see");
        m.attachments = vec![a];
        assert_eq!(
            compose_prompt(&m, ALL),
            Err(ComposeError::AttachmentNotReady(3))
        );
    }

    #[test]
    fn url_mention_is_a_link_and_needs_nothing_read() {
        let mut m = msg("read");
        m.mentions = vec![mention(
            MentionKind::Url,
            MentionTarget::Url("https://example.com/a".into()),
        )];
        let parts = compose_prompt(&m, NONE).unwrap();
        assert!(
            matches!(&parts[1], PromptPart::Link { uri, .. } if uri == "https://example.com/a")
        );
    }

    #[test]
    fn file_mention_is_embedded_or_a_link() {
        let mut m = msg("fix");
        m.mentions = vec![mention(
            MentionKind::File,
            MentionTarget::Path("/work/a.rs".into()),
        )];
        m.resolved = vec![ResolvedContext {
            mention_index: 0,
            uri: "file:///work/a.rs".into(),
            text: Some("fn a() {}".into()),
        }];
        let parts = compose_prompt(&m, ALL).unwrap();
        assert!(matches!(&parts[1], PromptPart::Embedded { text, .. } if text == "fn a() {}"));
        let parts = compose_prompt(&m, NONE).unwrap();
        assert!(matches!(&parts[1], PromptPart::Link { uri, .. } if uri == "file:///work/a.rs"));
    }

    #[test]
    fn file_mention_without_its_content_is_gone_with_embedded_context() {
        let mut m = msg("fix");
        m.mentions = vec![mention(
            MentionKind::File,
            MentionTarget::Path("/work/a.rs".into()),
        )];
        assert_eq!(compose_prompt(&m, ALL), Err(ComposeError::MentionGone(0)));
    }

    #[test]
    fn session_changes_terminal_problems_are_embedded_markdown() {
        for kind in [
            MentionKind::Session,
            MentionKind::Changes,
            MentionKind::Terminal,
            MentionKind::Problems,
        ] {
            let mut m = msg("see");
            m.mentions = vec![mention(kind, MentionTarget::Terminal(1))];
            m.resolved = vec![ResolvedContext {
                mention_index: 0,
                uri: "coris://x".into(),
                text: Some("body".into()),
            }];
            let parts = compose_prompt(&m, ALL).unwrap();
            assert!(
                matches!(&parts[1], PromptPart::Embedded { mime, .. } if mime.as_deref() == Some("text/markdown")),
                "{kind:?}"
            );
            assert_eq!(compose_prompt(&m, NONE), Err(ComposeError::MentionGone(0)));
        }
    }

    #[test]
    fn mention_that_could_not_be_read_is_gone() {
        let mut m = msg("see");
        m.mentions = vec![mention(MentionKind::Terminal, MentionTarget::Terminal(1))];
        assert_eq!(compose_prompt(&m, ALL), Err(ComposeError::MentionGone(0)));
    }

    #[test]
    fn outgoing_message_round_trips_without_bytes() {
        let mut m = msg("x");
        m.attachments = vec![image(1, Some(&[9]))];
        let json = serde_json::to_string(&m).unwrap();
        let back: OutgoingMessage = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            &back.attachments[0].source,
            AttachmentSource::Image { bytes: None, .. }
        ));
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn a_text_file_is_text_and_a_nul_byte_makes_it_binary() {
        let tmp = dir();
        let (a, b) = (tmp.path().join("a.rs"), tmp.path().join("b.bin"));
        std::fs::write(&a, "fn main() {}\n").unwrap();
        std::fs::write(&b, b"ab\0cd").unwrap();
        let text = |at: &Attachment| matches!(at.source, AttachmentSource::File { text: true, .. });
        assert!(text(&check_file(1, &a)));
        assert!(!text(&check_file(2, &b)));
        assert_eq!(check_file(1, &a).size, 13);
    }

    #[test]
    fn a_character_cut_at_the_sample_end_is_still_text() {
        let tmp = dir();
        let path = tmp.path().join("long.txt");
        let mut bytes = vec![b'a'; SNIFF_BYTES - 1];
        bytes.extend("\u{e9}".as_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert!(matches!(
            check_file(1, &path).source,
            AttachmentSource::File { text: true, .. }
        ));
        std::fs::write(&path, [0xff, 0xfe, b'x']).unwrap();
        assert!(matches!(
            check_file(1, &path).source,
            AttachmentSource::File { text: false, .. }
        ));
    }

    #[test]
    fn a_text_file_over_one_megabyte_is_refused_with_its_reason() {
        let tmp = dir();
        let path = tmp.path().join("big.txt");
        std::fs::write(&path, vec![b'a'; MAX_TEXT_FILE_BYTES as usize + 1]).unwrap();
        let attachment = check_file(1, &path);
        assert!(matches!(
            attachment.state,
            AttachmentState::Unreadable { ref reason } if reason.contains("1 MB")
        ));
    }

    #[test]
    fn a_missing_file_is_unreadable_at_attach_and_missing_at_send() {
        let tmp = dir();
        let path = tmp.path().join("gone.txt");
        assert!(matches!(
            check_file(1, &path).state,
            AttachmentState::Unreadable { .. }
        ));
        std::fs::write(&path, "x").unwrap();
        let mut attachment = check_file(1, &path);
        std::fs::remove_file(&path).unwrap();
        read_attachment(&mut attachment);
        assert_eq!(attachment.state, AttachmentState::Missing);
    }

    #[test]
    fn a_file_is_read_at_send() {
        let tmp = dir();
        let path = tmp.path().join("a.txt");
        std::fs::write(&path, "one").unwrap();
        let mut attachment = check_file(1, &path);
        std::fs::write(&path, "two").unwrap();
        read_attachment(&mut attachment);
        assert!(matches!(
            attachment.source,
            AttachmentSource::File { content: Some(ref c), .. } if &**c == "two"
        ));
    }

    #[test]
    fn an_image_is_unsupported_until_the_agent_takes_images() {
        let image = check_image(1, "p.png", "image/png", vec![1, 2, 3].into());
        let none = PromptCaps::default();
        let some = PromptCaps {
            image: true,
            embedded_context: false,
        };
        assert_eq!(
            attachment_state(&image, none, "Fake"),
            AttachmentState::Unsupported {
                agent: "Fake".into()
            }
        );
        assert_eq!(attachment_state(&image, some, "Fake"), AttachmentState::Ok);
        // An image added before the capabilities were known is re-checked.
        let mut flagged = image.clone();
        flagged.state = attachment_state(&image, none, "Fake");
        assert_eq!(
            attachment_state(&flagged, some, "Fake"),
            AttachmentState::Ok
        );
    }

    #[test]
    fn an_image_over_five_megabytes_is_refused() {
        let big = vec![0u8; MAX_IMAGE_BYTES as usize + 1];
        let image = check_image(1, "big.png", "image/png", big.into());
        assert!(matches!(image.state, AttachmentState::Unreadable { .. }));
    }
}

#[cfg(test)]
mod mention_tests {
    use super::*;
    use crate::SlashCommand;

    fn command(name: &str) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            description: String::new(),
            hint: None,
        }
    }

    fn mention(kind: MentionKind, target: MentionTarget) -> Mention {
        Mention {
            kind,
            label: "m".into(),
            target,
        }
    }

    #[test]
    fn triggers_open_at_the_start_and_after_whitespace_only() {
        let t = trigger_at("fix @ord", 8).unwrap();
        assert_eq!(
            (t.kind, t.start, t.query.as_str()),
            (TriggerKind::Mention, 4, "ord")
        );
        let t = trigger_at("then /rev", 9).unwrap();
        assert_eq!(
            (t.kind, t.start, t.query.as_str()),
            (TriggerKind::Skill, 5, "rev")
        );
        assert_eq!(trigger_at("@", 1).unwrap().start, 0);
        assert_eq!(trigger_at("a\n/x", 4).unwrap().start, 2);
        // A path and an address open nothing.
        assert_eq!(trigger_at("see src/a", 9), None);
        assert_eq!(trigger_at("me@host", 7), None);
        // The caret before the trigger sees nothing.
        assert_eq!(trigger_at("fix @ord", 3), None);
    }

    #[test]
    fn a_command_the_agent_lacks_means_a_control_of_coris() {
        let offered = [command("review"), command("logout")];
        for (text, control) in [
            ("/model", OwnControl::Model),
            ("/effort", OwnControl::Model),
            ("/fast", OwnControl::Model),
            ("/login", OwnControl::Login),
            (" /logout\n", OwnControl::Logout),
            ("/add-dir", OwnControl::Folders),
        ] {
            assert_eq!(own_control(text, &[]), Some(control), "{text}");
        }
        // The agent has it, or there is more than the command.
        assert_eq!(own_control("/logout", &offered), None);
        assert_eq!(own_control("/login", &offered), Some(OwnControl::Login));
        for text in [
            "/model opus",
            "/add-dir ../web",
            "logout",
            "/review",
            "/",
            "",
        ] {
            assert_eq!(own_control(text, &[]), None, "{text}");
        }
    }

    #[test]
    fn skills_filter_by_prefix_then_substring() {
        let all = [
            command("review"),
            command("init"),
            command("security-review"),
        ];
        let names = |q: &str| {
            filter_skills(&all, q)
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("rev"), ["review", "security-review"]);
        assert_eq!(names(""), ["review", "init", "security-review"]);
        assert!(names("zz").is_empty());
    }

    #[test]
    fn the_kinds_depend_on_sources_and_embedded_context() {
        let sources = MentionSources {
            files: true,
            sessions: true,
            changes: true,
            terminal: true,
            ..Default::default()
        };
        let with = PromptCaps {
            image: false,
            embedded_context: true,
        };
        assert_eq!(
            mention_kinds(&sources, with),
            [
                MentionKind::File,
                MentionKind::Session,
                MentionKind::Changes,
                MentionKind::Terminal,
                MentionKind::Url
            ]
        );
        assert_eq!(
            mention_kinds(&sources, PromptCaps::default()),
            [MentionKind::File, MentionKind::Url]
        );
    }

    #[test]
    fn an_editor_copy_matches_its_text_and_labels_its_lines() {
        let copy = EditorCopy {
            path: "/src/orders.rs".into(),
            lines: 40..=43,
            text: "a\nb\n".into(),
        };
        assert!(copy.matches("a\nb"));
        assert!(!copy.matches("a"));
        assert_eq!(copy.label(), "orders.rs:40\u{2013}43");
        let one = EditorCopy {
            lines: 7..=7,
            ..copy
        };
        assert_eq!(one.label(), "orders.rs:7");
    }

    #[test]
    fn each_kind_resolves_from_its_input() {
        let file = mention(MentionKind::File, MentionTarget::Path("/a/b.rs".into()));
        let r = resolve_mention(0, &file, MentionInput::Text("fn a() {}".into())).unwrap();
        assert_eq!(
            (r.uri.as_str(), r.text.as_deref()),
            ("file:///a/b.rs", Some("fn a() {}"))
        );
        let range = mention(
            MentionKind::FileRange,
            MentionTarget::Range {
                path: "/a/b.rs".into(),
                lines: 2..=3,
            },
        );
        let r = resolve_mention(1, &range, MentionInput::Text("l1\nl2\nl3\nl4".into())).unwrap();
        assert_eq!(r.text.as_deref(), Some("l2\nl3"));
        assert_eq!(r.mention_index, 1);
        let changes = mention(MentionKind::Changes, MentionTarget::Folder("/p".into()));
        let r = resolve_mention(0, &changes, MentionInput::Diff("+x".into())).unwrap();
        assert_eq!(
            (r.uri.as_str(), r.text.as_deref()),
            ("coris://changes", Some("+x"))
        );
        let problems = mention(MentionKind::Problems, MentionTarget::Folder("/p".into()));
        let r = resolve_mention(0, &problems, MentionInput::Text("2 errors".into())).unwrap();
        assert_eq!(r.uri, "coris://problems");
        let terminal = mention(MentionKind::Terminal, MentionTarget::Terminal(3));
        let r = resolve_mention(
            0,
            &terminal,
            MentionInput::Lines(vec!["a".into(), "b".into()]),
        )
        .unwrap();
        assert_eq!(
            (r.uri.as_str(), r.text.as_deref()),
            ("coris://terminal/3", Some("a\nb"))
        );
    }

    #[test]
    fn a_url_never_reads_its_input_and_a_missing_target_is_gone() {
        let url = mention(MentionKind::Url, MentionTarget::Url("https://x.dev".into()));
        let r = resolve_mention(0, &url, MentionInput::Missing).unwrap();
        assert_eq!((r.uri.as_str(), r.text), ("https://x.dev", None));
        let file = mention(MentionKind::File, MentionTarget::Path("/gone".into()));
        assert_eq!(
            resolve_mention(2, &file, MentionInput::Missing).unwrap_err(),
            ComposeError::MentionGone(2)
        );
        assert_eq!(
            resolve_mention(0, &file, MentionInput::Diff(String::new())).unwrap_err(),
            ComposeError::MentionGone(0)
        );
    }

    #[test]
    fn changes_compare_with_the_base_branch_else_head() {
        assert_eq!(changes_base(Some("main")), "main");
        assert_eq!(changes_base(None), "HEAD");
    }
}
