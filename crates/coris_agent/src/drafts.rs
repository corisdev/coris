//! Drafts (`031`): the commit message and the pull request an agent writes
//! in a hidden read-only session. The prompts, the clean-up of the reply and
//! the rules of the commit box and the pull request dialog live here; the
//! session runs through [`AgentProcess::open_draft`](crate::AgentProcess::open_draft).

use crate::AgentEntry;

/// What a draft writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftKind {
    Commit,
    PullRequest,
}

/// Where a draft stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftState {
    Running,
    Done,
    /// By Stop or by the user's typing; the text so far stays.
    Stopped,
    /// With the reason shown under the field.
    Failed(String),
}

/// Why no agent can draft.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DraftAgentError {
    /// The chosen agent is missing or is not a chat agent.
    #[error("{0} is not installed")]
    NotInstalled(String),
    #[error("Install an agent in Settings › Agents")]
    NoAgent,
}

/// The agent for drafts (`031` R9): the chosen one when it is an installed
/// chat agent; with none chosen, the first installed chat agent in the
/// registry's order.
pub fn draft_agent<'a>(
    entries: &'a [AgentEntry],
    chosen: Option<&str>,
) -> Result<&'a AgentEntry, DraftAgentError> {
    match chosen {
        Some(id) => {
            let entry = entries.iter().find(|e| e.definition.id == id);
            entry.filter(|e| e.acp().is_some()).ok_or_else(|| {
                DraftAgentError::NotInstalled(
                    entry.map_or_else(|| id.to_owned(), |e| e.definition.name.clone()),
                )
            })
        }
        None => entries
            .iter()
            .find(|e| e.acp().is_some())
            .ok_or(DraftAgentError::NoAgent),
    }
}

/// The reply as it streams: without a code fence around it (R4).
pub fn streaming(reply: &str) -> String {
    let text = reply.trim_start();
    let text = match text.strip_prefix("```") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, body)| body),
        None => text,
    };
    let text = text.trim_end();
    let text = text.strip_suffix("```").unwrap_or(text);
    text.trim_end().to_owned()
}

/// The diff limit of a draft's prompt (`004` FR-014).
pub const DIFF_LIMIT: usize = 16_000;

fn changed_files(out: &mut String, paths: &[String], what: Option<&str>) {
    match what {
        Some(what) => out.push_str(&format!("Changed files ({}, {what}):\n", paths.len())),
        None => out.push_str(&format!("Changed files ({}):\n", paths.len())),
    }
    for path in paths {
        out.push_str(path);
        out.push('\n');
    }
    out.push('\n');
}

fn diff(out: &mut String, patch: &str, cut: bool) {
    if cut {
        out.push_str(&format!(
            "The diff below was cut at {} bytes; the file list above is complete.\n\n",
            group_thousands(DIFF_LIMIT)
        ));
    }
    out.push_str(patch);
}

fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The commit message prompt (contracts/draft-prompts.md).
pub fn commit_prompt(source: &coris_git::CommitDraftSource) -> String {
    let mut out = String::from(
        "Write a git commit message for the changes below, in the style of this repository's \
         recent commits. Reply with only the commit message: no preamble, no code fence, no \
         explanation.\n\n",
    );
    if !source.subjects.is_empty() {
        out.push_str("Recent commit subjects, newest first:\n");
        for subject in &source.subjects {
            out.push_str(subject);
            out.push('\n');
        }
        out.push('\n');
    }
    let what = if source.staged {
        "staged"
    } else {
        "all uncommitted"
    };
    changed_files(&mut out, &source.paths, Some(what));
    diff(&mut out, &source.patch, source.cut);
    out
}

/// The pull request prompt (contracts/draft-prompts.md).
pub fn pull_request_prompt(source: &coris_git::PullRequestSource) -> String {
    let mut out = format!(
        "Write a pull request title and description for merging {} into {}. Reply with the \
         title on the first line, a blank line, then the description in Markdown. No \
         preamble, no code fence.\n\n",
        source.head, source.base
    );
    if let Some(template) = &source.template {
        out.push_str(
            "Use this pull request template as the outline of the description, keeping its \
             headings:\n",
        );
        out.push_str(template.trim_end());
        out.push_str("\n\n");
    }
    out.push_str("Commits (oldest first):\n");
    for (summary, body) in &source.commits {
        out.push_str(&format!("- {summary}\n"));
        for line in body.lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if source.more > 0 {
        out.push_str(&format!("(and {} more commits)\n", source.more));
    }
    out.push('\n');
    changed_files(&mut out, &source.paths, None);
    diff(&mut out, &source.patch, source.cut);
    out
}

/// The reply without fences or a preamble (R4): the first fenced block when
/// there is one, else the reply without a first line ending in ":" that a
/// blank line follows.
fn clean(reply: &str) -> String {
    let text = reply.trim();
    if let Some(start) = text.find("```") {
        let after = &text[start + 3..];
        if let Some((_, body)) = after.split_once('\n') {
            let body = body.split("```").next().unwrap_or(body);
            return body.trim().to_owned();
        }
    }
    if let Some((first, rest)) = text.split_once('\n')
        && first.trim_end().ends_with(':')
        && rest.starts_with('\n')
    {
        return rest.trim().to_owned();
    }
    text.to_owned()
}

/// The commit message in a finished reply (R4).
pub fn clean_commit(reply: &str) -> String {
    clean(reply)
}

/// The title and body in a pull request reply (R4): the first non-empty
/// line without a heading mark, `Title:` or quotes, then the rest.
pub fn split_pull_request(reply: &str) -> (String, String) {
    let text = clean(reply);
    let text = text.trim_start();
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let mut title = first.trim().trim_start_matches('#').trim();
    for prefix in ["Title:", "title:", "**Title:**"] {
        title = title.strip_prefix(prefix).unwrap_or(title).trim();
    }
    let title = title
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(title);
    let body = rest.trim_start_matches(['\n', '\r']).trim_end();
    (title.to_owned(), body.to_owned())
}

/// One commit box's draft (data-model.md `CommitDraft`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDraft {
    pub agent: String,
    /// The box's text before the draft, for Undo.
    pub before: String,
    /// What the draft last put in the box; another value is the user's.
    pub text: String,
    pub count: usize,
    pub staged: bool,
    pub state: DraftState,
}

impl CommitDraft {
    pub fn start(agent: &str, before: &str, count: usize, staged: bool) -> Self {
        CommitDraft {
            agent: agent.to_owned(),
            before: before.to_owned(),
            text: before.to_owned(),
            count,
            staged,
            state: DraftState::Running,
        }
    }

    /// Again: drafts anew, keeping the text from before the first draft.
    pub fn again(&mut self, agent: &str, count: usize, staged: bool) {
        self.agent = agent.to_owned();
        self.count = count;
        self.staged = staged;
        self.state = DraftState::Running;
    }

    /// The box's new text while the reply streams; `None` once stopped.
    pub fn stream(&mut self, reply: &str) -> Option<String> {
        if self.state != DraftState::Running {
            return None;
        }
        self.text = streaming(reply);
        Some(self.text.clone())
    }

    /// The box's text at the end of the reply; an empty one fails the draft.
    pub fn finish(&mut self, reply: &str) -> Option<String> {
        if self.state != DraftState::Running {
            return None;
        }
        let message = clean_commit(reply);
        if message.is_empty() {
            return self.fail(&format!("{} returned no message", self.agent));
        }
        self.text = message.clone();
        self.state = DraftState::Done;
        Some(message)
    }

    /// The box's text when the draft fails: what was there before.
    pub fn fail(&mut self, reason: &str) -> Option<String> {
        if self.state != DraftState::Running {
            return None;
        }
        self.state = DraftState::Failed(reason.to_owned());
        self.text = self.before.clone();
        Some(self.before.clone())
    }

    pub fn stop(&mut self) {
        if self.state == DraftState::Running {
            self.state = DraftState::Stopped;
        }
    }

    /// The box changed to `value`; true when that was the user typing into
    /// a running draft, which stops it.
    pub fn user_edit(&mut self, value: &str) -> bool {
        if value == self.text {
            return false;
        }
        self.text = value.to_owned();
        let running = self.state == DraftState::Running;
        self.stop();
        running
    }

    pub fn running(&self) -> bool {
        self.state == DraftState::Running
    }

    /// The line under the box.
    pub fn line(&self) -> String {
        match &self.state {
            DraftState::Failed(reason) => reason.clone(),
            DraftState::Running => format!("Drafting with {}\u{2026}", self.agent),
            DraftState::Done | DraftState::Stopped => {
                let files = if self.count == 1 { "file" } else { "files" };
                let kind = if self.staged { "staged" } else { "changed" };
                format!(
                    "Drafted by {} from {} {kind} {files}",
                    self.agent, self.count
                )
            }
        }
    }
}

/// The pull request dialog's rules (data-model.md `PullRequestForm`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestForm {
    pub head: String,
    pub base: String,
    pub bases: Vec<String>,
    pub title_edited: bool,
    pub body_edited: bool,
    pub draft: Option<DraftState>,
    /// `None` while the source is read.
    pub ahead: Option<bool>,
}

impl PullRequestForm {
    pub fn new(head: &str, base: &str, bases: Vec<String>) -> Self {
        PullRequestForm {
            head: head.to_owned(),
            base: base.to_owned(),
            bases,
            title_edited: false,
            body_edited: false,
            draft: None,
            ahead: None,
        }
    }

    /// A new base; true when the draft is made again (US2.6): neither field
    /// was edited.
    pub fn change_base(&mut self, base: &str) -> bool {
        if base == self.base {
            return false;
        }
        self.base = base.to_owned();
        self.ahead = None;
        !(self.title_edited || self.body_edited)
    }

    /// The fields' texts from the reply so far, each only while the user
    /// has not edited it.
    pub fn stream(&self, reply: &str) -> (Option<String>, Option<String>) {
        let (title, body) = split_pull_request(&streaming(reply));
        (
            (!self.title_edited).then_some(title),
            (!self.body_edited).then_some(body),
        )
    }

    pub fn can_create(&self, title: &str, busy: bool) -> bool {
        !title.trim().is_empty() && self.ahead == Some(true) && !busy
    }
}

/// The branch a pull request starts from, or why there is none (R12).
pub fn pull_request_target(
    head: &coris_git::Head,
    has_remote: bool,
) -> Result<String, &'static str> {
    match head {
        coris_git::Head::Branch { name, .. } if has_remote => Ok(name.clone()),
        coris_git::Head::Branch { .. } => Err("No remote to push to"),
        coris_git::Head::Detached { .. } => Err("Not on a branch"),
    }
}

/// The base the dialog opens with (US2.3, R13).
pub fn initial_base(
    setting: Option<&str>,
    worktree_base: Option<&str>,
    remote_default: Option<&str>,
) -> String {
    [setting, worktree_base, remote_default]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|b| !b.is_empty())
        .unwrap_or("main")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentDefinition, AgentSource, Installed, ResolvedCommand, Via};
    use std::path::PathBuf;

    fn entry(id: &str, name: &str, acp: bool, found: bool) -> AgentEntry {
        AgentEntry {
            definition: AgentDefinition {
                id: id.into(),
                name: name.into(),
                acp: None,
                cli: None,
                env: Default::default(),
                install: None,
            },
            installed: if found {
                Installed::Found {
                    acp: acp.then(|| ResolvedCommand {
                        program: PathBuf::from("/bin/agent"),
                        args: Vec::new(),
                        via: Via::Path,
                    }),
                    cli: None,
                }
            } else {
                Installed::Missing {
                    program: id.into(),
                    installable: true,
                }
            },
            source: AgentSource::Builtin,
        }
    }

    #[test]
    fn the_agent_for_drafts_is_the_chosen_one_or_the_first_installed() {
        let entries = [
            entry("claude-code", "Claude Code", true, true),
            entry("codex", "Codex", true, true),
            entry("cli-only", "Cli Only", false, true),
            entry("gone", "Gone", true, false),
        ];
        let id = |r: Result<&AgentEntry, _>| r.map(|e| e.definition.id.clone());
        assert_eq!(id(draft_agent(&entries, None)), Ok("claude-code".into()));
        assert_eq!(id(draft_agent(&entries, Some("codex"))), Ok("codex".into()));
        assert_eq!(
            id(draft_agent(&entries, Some("gone"))),
            Err(DraftAgentError::NotInstalled("Gone".into()))
        );
        assert_eq!(
            id(draft_agent(&entries, Some("cli-only"))),
            Err(DraftAgentError::NotInstalled("Cli Only".into()))
        );
        assert_eq!(
            id(draft_agent(&entries, Some("unknown"))),
            Err(DraftAgentError::NotInstalled("unknown".into()))
        );
        assert_eq!(id(draft_agent(&entries[1..], None)), Ok("codex".into()));
        assert_eq!(
            id(draft_agent(&entries[2..], None)),
            Err(DraftAgentError::NoAgent)
        );
        assert_eq!(
            DraftAgentError::NotInstalled("Codex".into()).to_string(),
            "Codex is not installed"
        );
    }

    #[test]
    fn streaming_text_loses_its_fences() {
        assert_eq!(streaming("Add drafts"), "Add drafts");
        assert_eq!(streaming("```"), "");
        assert_eq!(streaming("```text"), "");
        assert_eq!(streaming("```text\nAdd dr"), "Add dr");
        assert_eq!(
            streaming("```\nAdd drafts\n\nBody\n```"),
            "Add drafts\n\nBody"
        );
        assert_eq!(streaming("```\nAdd drafts\n``"), "Add drafts\n``");
        assert_eq!(streaming("Add `x`"), "Add `x`");
    }

    fn commit_source(cut: bool) -> coris_git::CommitDraftSource {
        coris_git::CommitDraftSource {
            patch: "diff --git a/a.txt b/a.txt\n+a\n".into(),
            cut,
            paths: vec!["a.txt".into(), "b.txt".into()],
            staged: true,
            subjects: vec!["Fix the thing".into(), "Add the other".into()],
        }
    }

    #[test]
    fn the_commit_prompt_holds_the_subjects_files_and_diff() {
        let prompt = commit_prompt(&commit_source(false));
        assert!(prompt.starts_with("Write a git commit message"));
        assert!(
            prompt
                .contains("Recent commit subjects, newest first:\nFix the thing\nAdd the other\n")
        );
        assert!(prompt.contains("Changed files (2, staged):\na.txt\nb.txt\n"));
        assert!(prompt.ends_with("+a\n"));
        assert!(!prompt.contains("was cut"));
        let cut = commit_prompt(&commit_source(true));
        assert!(
            cut.contains(
                "The diff below was cut at 16,000 bytes; the file list above is complete."
            )
        );
        let mut none = commit_source(false);
        none.subjects.clear();
        none.staged = false;
        let prompt = commit_prompt(&none);
        assert!(!prompt.contains("Recent commit subjects"));
        assert!(prompt.contains("(2, all uncommitted)"));
    }

    #[test]
    fn the_pull_request_prompt_uses_the_template_and_counts_the_rest() {
        let mut source = coris_git::PullRequestSource {
            head: "feature".into(),
            base: "main".into(),
            commits: vec![
                ("Add b".into(), "Because b.\nReally.".into()),
                ("Add c".into(), String::new()),
            ],
            more: 0,
            patch: "+b\n".into(),
            cut: false,
            paths: vec!["b.txt".into()],
            template: None,
        };
        let prompt = pull_request_prompt(&source);
        assert!(prompt.starts_with(
            "Write a pull request title and description for merging feature into main."
        ));
        assert!(
            prompt
                .contains("Commits (oldest first):\n- Add b\n  Because b.\n  Really.\n- Add c\n\n")
        );
        assert!(!prompt.contains("template"));
        assert!(!prompt.contains("more commits"));
        source.template = Some("## What changed\n\n## How it was tested\n".into());
        source.more = 3;
        let prompt = pull_request_prompt(&source);
        assert!(
            prompt.contains("keeping its headings:\n## What changed\n\n## How it was tested\n\n")
        );
        assert!(prompt.contains("(and 3 more commits)"));
    }

    #[test]
    fn replies_lose_fences_and_preambles() {
        assert_eq!(clean_commit("Add drafts\n\nBody\n"), "Add drafts\n\nBody");
        assert_eq!(clean_commit("```\nAdd drafts\n```"), "Add drafts");
        assert_eq!(
            clean_commit("Here is the message:\n\n```text\nAdd drafts\n```\nHope it helps"),
            "Add drafts"
        );
        assert_eq!(
            clean_commit("Here is the message:\n\nAdd drafts"),
            "Add drafts"
        );
        assert_eq!(clean_commit("Fix: a thing\nmore"), "Fix: a thing\nmore");
        assert_eq!(clean_commit("  \n"), "");
    }

    #[test]
    fn a_pull_request_reply_splits_into_title_and_body() {
        let split = |r: &str| split_pull_request(r);
        assert_eq!(
            split("Add refunds\n\n## What changed\n- x"),
            ("Add refunds".into(), "## What changed\n- x".into())
        );
        assert_eq!(
            split("# Add refunds\n\nBody"),
            ("Add refunds".into(), "Body".into())
        );
        assert_eq!(
            split("Title: Add refunds\nBody"),
            ("Add refunds".into(), "Body".into())
        );
        assert_eq!(
            split("\"Add refunds\"\n\nBody"),
            ("Add refunds".into(), "Body".into())
        );
        assert_eq!(
            split("```markdown\nAdd refunds\n\nBody\n```"),
            ("Add refunds".into(), "Body".into())
        );
        assert_eq!(split("Add refunds"), ("Add refunds".into(), String::new()));
    }

    #[test]
    fn a_commit_draft_streams_finishes_and_undoes() {
        let mut d = CommitDraft::start("Fake", "", 2, true);
        assert_eq!(d.text, "");
        assert_eq!(d.stream("Add "), Some("Add".into()));
        assert!(!d.user_edit("Add"), "the draft's own text is no edit");
        assert_eq!(d.finish("Add drafts"), Some("Add drafts".into()));
        assert_eq!(d.state, DraftState::Done);
        assert_eq!(d.line(), "Drafted by Fake from 2 staged files");
        assert_eq!(d.before, "");
        assert_eq!(d.stream("late"), None);
        // Again keeps what was there before the first draft.
        d.again("Fake", 1, false);
        assert_eq!(d.stream("Other"), Some("Other".into()));
        d.finish("Other");
        assert_eq!(d.before, "");
        assert_eq!(d.line(), "Drafted by Fake from 1 changed file");
    }

    #[test]
    fn a_commit_draft_stops_on_typing_and_stop() {
        let mut d = CommitDraft::start("Fake", "wip", 1, true);
        assert_eq!(d.text, "wip");
        assert!(!d.user_edit("wip"), "setting the earlier text is no edit");
        d.stream("Add");
        assert!(d.user_edit("Addx"));
        assert_eq!(d.state, DraftState::Stopped);
        assert_eq!(d.finish("Add drafts"), None);
        assert!(
            !d.user_edit("Addxy"),
            "a stopped draft is not stopped again"
        );
        let mut d = CommitDraft::start("Fake", "", 1, true);
        d.stream("Ad");
        d.stop();
        assert_eq!(d.state, DraftState::Stopped);
        assert_eq!(d.text, "Ad");
    }

    #[test]
    fn a_failed_commit_draft_restores_the_text() {
        let mut d = CommitDraft::start("Fake", "wip", 1, true);
        d.stream("Add");
        assert_eq!(d.finish("```\n```"), Some("wip".into()));
        assert_eq!(
            d.state,
            DraftState::Failed("Fake returned no message".into())
        );
        assert_eq!(d.line(), "Fake returned no message");
        let mut d = CommitDraft::start("Fake", "wip", 1, true);
        assert_eq!(d.fail("The agent could not answer"), Some("wip".into()));
        assert_eq!(d.text, "wip");
    }

    #[test]
    fn the_pull_request_form_drafts_again_only_while_untouched() {
        let mut form = PullRequestForm::new("feature", "main", vec!["main".into(), "dev".into()]);
        assert_eq!(
            form.stream("Title\n\nBody"),
            (Some("Title".into()), Some("Body".into()))
        );
        assert!(
            !form.can_create("Title", false),
            "not known to be ahead yet"
        );
        form.ahead = Some(true);
        assert!(form.can_create("Title", false));
        assert!(!form.can_create("  ", false));
        assert!(!form.can_create("Title", true));
        assert!(!form.change_base("main"));
        assert!(form.change_base("dev"));
        assert_eq!(form.ahead, None);
        form.ahead = Some(false);
        assert!(!form.can_create("Title", false));
        form.title_edited = true;
        assert_eq!(form.stream("Title\n\nBody"), (None, Some("Body".into())));
        assert!(!form.change_base("main"));
    }

    #[test]
    fn the_base_and_the_target_follow_their_order() {
        assert_eq!(
            initial_base(Some("release"), Some("dev"), Some("trunk")),
            "release"
        );
        assert_eq!(initial_base(Some(" "), Some("dev"), Some("trunk")), "dev");
        assert_eq!(initial_base(None, None, Some("trunk")), "trunk");
        assert_eq!(initial_base(None, None, None), "main");
        let branch = coris_git::Head::Branch {
            name: "feature".into(),
            upstream: None,
        };
        assert_eq!(pull_request_target(&branch, true), Ok("feature".into()));
        assert_eq!(
            pull_request_target(&branch, false),
            Err("No remote to push to")
        );
        let detached = coris_git::Head::Detached {
            short_id: "abc1234".into(),
        };
        assert_eq!(pull_request_target(&detached, true), Err("Not on a branch"));
    }
}
