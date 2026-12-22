//! The Create Pull Request dialog (`031` US2): the head, "into" and the
//! base, a drafted title and body, Cancel and "Create pull request".
//!
//! Nothing leaves the machine before Create: the dialog reads the
//! repository, a hidden read-only session drafts the text, and Create
//! pushes with git (through the git panel, so the trust check and the
//! failure dialog are shared) and then opens the provider's compare page.
//! The frame is `dialog::pull_request`.

use std::path::PathBuf;
use std::sync::Arc;

use coris_agent::drafts::{DIFF_LIMIT, DraftState, PullRequestForm};
use coris_git::{CompareRequest, CompareUrl, Forge, PullRequestSource, Repository};
use coris_settings::{PullRequestProvider, PullRequestSettings};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, Subscription, Window};

/// What the dialog asks of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullRequestEvent {
    /// Start the draft in a hidden session of `agent`.
    Draft { agent: String, prompt: String },
    /// Stop the running draft.
    StopDraft,
    /// Push the head to `remote`; [`PullRequest::pushed`] gets the end.
    Push { remote: String, branch: String },
    /// The dialog closed: stop the draft and forget the dialog.
    Closed,
}

/// The remotes a pull request goes between, read when the dialog opens.
#[derive(Debug, Clone)]
struct Remotes {
    /// Where the head is pushed: name and fetch URL.
    source: (String, String),
    /// Where the pull request is opened.
    destination: (String, String),
}

pub struct PullRequest {
    /// The draft's tag, so a late reply of an earlier dialog is dropped.
    pub id: u64,
    pub root: PathBuf,
    repo: Arc<dyn Repository>,
    settings: PullRequestSettings,
    pub form: PullRequestForm,
    pub title: Entity<InputState>,
    pub body: Entity<TextareaState>,
    /// What the dialog itself last put in each field: a change to anything
    /// else is the user's edit.
    filled: (String, String),
    remotes: Option<Remotes>,
    /// The agent for drafts, `(id, name)`, or why there is none.
    agent: Result<(String, String), String>,
    /// The line under the top row: reading, not ahead, why no draft runs.
    pub note: Option<String>,
    /// The base list is open.
    pub choosing_base: bool,
    /// The page Create opens once the push ends.
    pending: Option<CompareUrl>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PullRequestEvent> for PullRequest {}

impl PullRequest {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u64,
        root: PathBuf,
        repo: Arc<dyn Repository>,
        head: String,
        worktree_base: Option<String>,
        settings: PullRequestSettings,
        agent: Result<(String, String), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Title"));
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Description")
                .auto_grow(8, 16)
        });
        let subscriptions = vec![
            cx.subscribe_in(&title, window, |this, field, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = field.read(cx).value().to_string();
                    if value != this.filled.0 {
                        this.form.title_edited = true;
                    }
                    cx.notify();
                }
            }),
            cx.subscribe_in(&body, window, |this, field, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = field.read(cx).value().to_string();
                    if value != this.filled.1 {
                        this.form.body_edited = true;
                    }
                    cx.notify();
                }
            }),
        ];
        let mut this = PullRequest {
            id,
            root,
            repo,
            settings,
            form: PullRequestForm::new(&head, "", Vec::new()),
            title,
            body,
            filled: (String::new(), String::new()),
            remotes: None,
            agent,
            note: Some("Reading the branch\u{2026}".into()),
            choosing_base: false,
            pending: None,
            _subscriptions: subscriptions,
        };
        this.read_remotes(worktree_base, window, cx);
        this
    }

    /// The remotes, the base and its list (US2.3), then the source.
    fn read_remotes(
        &mut self,
        worktree_base: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.repo.clone();
        let settings = self.settings.clone();
        let head = self.form.head.clone();
        let task = cx.background_executor().spawn(async move {
            let remotes = repo.remotes().map_err(|e| e.to_string())?;
            let find = |name: Option<&str>| {
                remotes
                    .iter()
                    .find(|r| Some(r.name.as_str()) == name)
                    .or_else(|| remotes.iter().find(|r| r.default))
                    .or_else(|| remotes.first())
                    .map(|r| (r.name.clone(), r.fetch_url.clone()))
            };
            let source = find(settings.source.as_deref()).ok_or("No remote to push to")?;
            let destination = match settings.destination.as_deref() {
                Some(name) => find(Some(name)).unwrap_or_else(|| source.clone()),
                None => source.clone(),
            };
            let remote_default = repo.remote_default_branch(&destination.0).ok().flatten();
            let base = coris_agent::drafts::initial_base(
                settings.destination_branch.as_deref(),
                worktree_base.as_deref(),
                remote_default.as_deref(),
            );
            let prefix = format!("{}/", destination.0);
            let mut bases: Vec<String> = repo
                .branch_choices()
                .unwrap_or_default()
                .into_iter()
                .filter(|b| b.remote)
                .filter_map(|b| b.name.strip_prefix(&prefix).map(str::to_owned))
                .filter(|name| name != "HEAD" && *name != head)
                .collect();
            if !bases.contains(&base) {
                bases.push(base.clone());
            }
            bases.sort();
            Ok::<_, String>((
                Remotes {
                    source,
                    destination,
                },
                base,
                bases,
            ))
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = task.await;
            this.update_in(cx, |this, window, cx| {
                match read {
                    Ok((remotes, base, bases)) => {
                        this.remotes = Some(remotes);
                        this.form.base = base;
                        this.form.bases = bases;
                        this.read_source(true, window, cx);
                    }
                    Err(reason) => this.note = Some(reason),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads what the draft is made from; drafts when `draft` and the head
    /// is ahead of the base (US2.4).
    fn read_source(&mut self, draft: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(remotes) = &self.remotes else {
            return;
        };
        let repo = self.repo.clone();
        let head = self.form.head.clone();
        let base = self.form.base.clone();
        let tracking = format!("{}/{base}", remotes.destination.0);
        self.note = Some("Reading the branch\u{2026}".into());
        let local = base.clone();
        let task = cx.background_executor().spawn(async move {
            // The destination's branch when fetched, else the local one.
            repo.pull_request_source(&head, &tracking, DIFF_LIMIT)
                .or_else(|_| repo.pull_request_source(&head, &local, DIFF_LIMIT))
        });
        cx.spawn_in(window, async move |this, cx| {
            let source = task.await;
            this.update_in(cx, |this, _, cx| {
                // A later base change reads again.
                if this.form.base != base {
                    return;
                }
                this.source_read(source, draft, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn source_read(
        &mut self,
        source: Result<PullRequestSource, coris_git::GitError>,
        draft: bool,
        cx: &mut Context<Self>,
    ) {
        let source = match source {
            Ok(source) => source,
            Err(error) => {
                self.form.ahead = Some(false);
                self.note = Some(error.to_string());
                return;
            }
        };
        let ahead = source.ahead();
        self.form.ahead = Some(ahead);
        if !ahead {
            self.note = Some(format!(
                "{} has no commits that {} does not have",
                self.form.head, self.form.base
            ));
            return;
        }
        self.note = None;
        if !draft {
            return;
        }
        match self.agent.clone() {
            Ok((agent, name)) => {
                self.form.draft = Some(DraftState::Running);
                self.note = Some(format!("Drafting with {name}\u{2026}"));
                cx.emit(PullRequestEvent::Draft {
                    agent,
                    prompt: coris_agent::drafts::pull_request_prompt(&source),
                });
            }
            Err(reason) => self.note = Some(reason),
        }
    }

    /// The draft's text so far, into each field the user has not edited.
    pub fn draft_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.running() {
            return;
        }
        let (title, body) = self.form.stream(text);
        if let Some(title) = title {
            self.filled.0 = title.clone();
            self.title
                .update(cx, |field, cx| field.set_value(title, window, cx));
        }
        if let Some(body) = body {
            self.filled.1 = body.clone();
            self.body
                .update(cx, |field, cx| field.set_value(body, window, cx));
        }
        cx.notify();
    }

    /// The draft ended with its whole reply, or why it failed.
    pub fn draft_ended(
        &mut self,
        outcome: Result<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.running() {
            return;
        }
        match outcome {
            Ok(reply) => {
                self.draft_text(&reply, window, cx);
                self.form.draft = Some(DraftState::Done);
                self.note = None;
            }
            Err(reason) => {
                self.note = Some(reason.clone());
                self.form.draft = Some(DraftState::Failed(reason));
            }
        }
        cx.notify();
    }

    pub fn running(&self) -> bool {
        self.form.draft == Some(DraftState::Running)
    }

    /// A pick in the base list: reads again, and drafts again unless the
    /// user edited a field (US2.6).
    pub fn change_base(&mut self, base: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing_base = false;
        if base == self.form.base {
            cx.notify();
            return;
        }
        let draft = self.form.change_base(base);
        if self.running() {
            cx.emit(PullRequestEvent::StopDraft);
            self.form.draft = Some(DraftState::Stopped);
        }
        self.read_source(draft, window, cx);
        cx.notify();
    }

    pub fn can_create(&self, cx: &gpui_kit::App) -> bool {
        self.form
            .can_create(&self.title.read(cx).value(), self.pending.is_some())
    }

    /// Create: the page is built first, so a remote off the web pushes
    /// nothing; then the push. `Err` is the reason the page cannot be made.
    pub fn create(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.can_create(cx) {
            return Ok(());
        }
        let Some(remotes) = &self.remotes else {
            return Ok(());
        };
        let provider = match self.settings.provider {
            Some(PullRequestProvider::GitHub) => Forge::GitHub,
            Some(PullRequestProvider::GitLab) => Forge::GitLab,
            None => Forge::guess(&remotes.destination.1),
        };
        let request = CompareRequest {
            provider,
            source_url: remotes.source.1.clone(),
            destination_url: remotes.destination.1.clone(),
            head: self.form.head.clone(),
            base: self.form.base.clone(),
            title: self.title.read(cx).value().trim().to_owned(),
            body: self.body.read(cx).value().trim().to_owned(),
        };
        let url = coris_git::compare_url(&request).ok_or_else(|| {
            format!(
                "{} is not on GitHub or GitLab, so there is no page to open.",
                remotes.destination.0
            )
        })?;
        self.pending = Some(url);
        cx.emit(PullRequestEvent::Push {
            remote: remotes.source.0.clone(),
            branch: self.form.head.clone(),
        });
        cx.notify();
        Ok(())
    }

    /// The push ended. On success, the page to open and whether the body
    /// went to the clipboard; on failure the dialog stays as it was (US2.9).
    pub fn pushed(&mut self, ok: bool, cx: &mut Context<Self>) -> Option<CompareUrl> {
        let url = self.pending.take();
        cx.notify();
        if ok { url } else { None }
    }

    pub fn body_text(&self, cx: &gpui_kit::App) -> String {
        self.body.read(cx).value().trim().to_owned()
    }

    /// The dialog closes: a running draft stops.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            self.form.draft = Some(DraftState::Stopped);
        }
        cx.emit(PullRequestEvent::Closed);
    }
}

impl crate::Shell {
    /// Opens Create Pull Request for local branch `head` of the repository
    /// at `root`, after the trust check (`031` US2.1). `worktree_base` is a
    /// worktree session's base branch.
    pub(crate) fn open_pull_request(
        &mut self,
        root: PathBuf,
        head: String,
        worktree_base: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let at = root.clone();
        let then: crate::dialog::Action = std::rc::Rc::new(move |window, cx| {
            let (root, head, base) = (at.clone(), head.clone(), worktree_base.clone());
            shell
                .update(cx, |shell, cx| {
                    shell.show_pull_request(root, head, base, window, cx)
                })
                .ok();
        });
        let known = self
            .git
            .update(cx, |git, cx| git.with_trust(&root, then, window, cx));
        if !known {
            crate::toast::show(
                crate::toast::Toast::note("No repository is open there"),
                window,
                cx,
            );
        }
    }

    fn show_pull_request(
        &mut self,
        root: PathBuf,
        head: String,
        worktree_base: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let git = self.git.read(cx);
        let Some(block) = git.repos.iter().find(|b| b.root == root) else {
            return;
        };
        let repo = block.repo.clone();
        let settings = self.settings.resolve(Some(&block.folder)).git.pull_request;
        let agent = git.draft_agent.clone();
        self.next_pull_request += 1;
        let id = self.next_pull_request;
        let view = cx.new(|cx| {
            PullRequest::new(
                id,
                root,
                repo,
                head,
                worktree_base,
                settings,
                agent,
                window,
                cx,
            )
        });
        let subscription = cx.subscribe_in(&view, window, Self::on_pull_request_event);
        self.pull_request = Some((view.clone(), subscription));
        crate::dialog::pull_request(view, window, cx);
    }

    fn on_pull_request_event(
        &mut self,
        view: &Entity<PullRequest>,
        event: &PullRequestEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, root) = {
            let pr = view.read(cx);
            (pr.id, pr.root.clone())
        };
        let tag = crate::agent_sessions::DraftTag::PullRequest(id);
        match event {
            PullRequestEvent::Draft { agent, prompt } => {
                let started = self.agents.update(cx, |agents, cx| {
                    agents.start_draft(agent, &root, prompt.clone(), tag, cx)
                });
                if let Err(reason) = started {
                    view.update(cx, |pr, cx| pr.draft_ended(Err(reason), window, cx));
                }
            }
            PullRequestEvent::StopDraft => {
                self.agents
                    .update(cx, |agents, cx| agents.stop_draft(&tag, cx));
            }
            PullRequestEvent::Push { remote, branch } => {
                let (remote, branch) = (remote.clone(), branch.clone());
                self.git
                    .update(cx, |git, cx| git.push_to(&root, remote, branch, window, cx));
            }
            PullRequestEvent::Closed => {
                self.agents
                    .update(cx, |agents, cx| agents.stop_draft(&tag, cx));
                if self.pull_request.as_ref().is_some_and(|(v, _)| v == view) {
                    self.pull_request = None;
                }
            }
        }
    }

    /// The draft of the open dialog, by its tag (`031`).
    pub(crate) fn pull_request_draft(
        &mut self,
        id: u64,
        text: Option<&str>,
        outcome: Option<Result<String, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((view, _)) = &self.pull_request else {
            return;
        };
        if view.read(cx).id != id {
            return;
        }
        view.update(cx, |pr, cx| {
            if let Some(text) = text {
                pr.draft_text(text, window, cx);
            }
            if let Some(outcome) = outcome {
                pr.draft_ended(outcome, window, cx);
            }
        });
    }

    /// The push of Create ended: on success the page opens, the body goes
    /// to the clipboard when it does not fit, the dialog closes and a toast
    /// says what happened (US2.10).
    pub(crate) fn pushed_to(
        &mut self,
        event: &crate::git_panel::PushedTo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.pull_request.as_ref().map(|(v, _)| v.clone()) else {
            return;
        };
        {
            let pr = view.read(cx);
            if pr.root != event.root || pr.form.head != event.branch {
                return;
            }
        }
        let Some(url) = view.update(cx, |pr, cx| pr.pushed(event.ok, cx)) else {
            return;
        };
        let note = if url.body_in_url {
            "Pull request opened in the browser"
        } else {
            let body = view.read(cx).body_text(cx);
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(body));
            "Pull request opened in the browser. The body is on the clipboard; paste it there."
        };
        cx.open_url(&url.url);
        view.update(cx, |pr, cx| pr.close(cx));
        crate::dialog::close_top(window, cx);
        crate::toast::show(crate::toast::Toast::note(note), window, cx);
    }
}

#[cfg(test)]
pub(crate) mod window_tests {
    use std::path::Path;

    use coris_agent::testing::{Script, Step};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::agent_sessions::window_tests::{
        git, open_with, repo, trust_blocks, type_task, wait_until,
    };
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};

    const REPLY: &str = "Add notes\n\n## Summary\nAdds the notes.\n\n## Testing\nRead them.";

    /// `proj` on `feature`, two commits ahead of `main`, with a template;
    /// `origin` reads as GitHub and pushes to a bare repository beside it.
    pub(crate) fn feature(proj: &Path) {
        repo(proj);
        for (key, value) in [
            ("user.name", "T"),
            ("user.email", "t@e"),
            ("commit.gpgsign", "false"),
        ] {
            git(proj, &["config", key, value]);
        }
        let bare = proj.parent().unwrap().join("remote.git");
        git(proj, &["init", "-q", "--bare", bare.to_str().unwrap()]);
        git(
            proj,
            &["remote", "add", "origin", "https://github.com/o/r.git"],
        );
        git(
            proj,
            &["config", "remote.origin.pushurl", bare.to_str().unwrap()],
        );
        git(proj, &["push", "-q", "origin", "main"]);
        git(proj, &["switch", "-q", "-c", "develop"]);
        git(proj, &["push", "-q", "origin", "develop"]);
        git(proj, &["switch", "-q", "-c", "feature", "main"]);
        write(proj, "notes.txt", "remember the milk\n");
        write(
            proj,
            ".github/pull_request_template.md",
            "## Summary\n\n## Testing\n",
        );
        git(proj, &["add", "-A"]);
        git(proj, &["commit", "-q", "-m", "Add notes"]);
        write(proj, "notes.txt", "remember the milk\nand bread\n");
        git(proj, &["commit", "-q", "-am", "Add bread"]);
    }

    fn bare_has(o: &Opened, branch: &str) -> bool {
        let bare = o.proj().parent().unwrap().join("remote.git");
        std::process::Command::new("git")
            .args([
                "rev-parse",
                "-q",
                "--verify",
                &format!("refs/heads/{branch}"),
            ])
            .current_dir(bare)
            .output()
            .unwrap()
            .status
            .success()
    }

    fn open(cx: &mut TestAppContext, script: Script) -> Opened {
        let o = open_with(cx, script, "", feature);
        wait_until(cx, "the repository", |cx| {
            cx.update(|cx| {
                o.shell
                    .read(cx)
                    .git
                    .read(cx)
                    .repos
                    .first()
                    .is_some_and(|b| b.status.is_some())
            })
        });
        trust_blocks(cx, &o, true);
        o
    }

    fn open_dialog(cx: &mut TestAppContext, o: &Opened, head: &str) {
        let (shell, root, head) = (o.shell.clone(), o.proj().to_path_buf(), head.to_owned());
        with(cx, o.window, move |window, cx| {
            shell.update(cx, |s, cx| {
                s.open_pull_request(root, head, None, window, cx)
            })
        });
        cx.run_until_parked();
    }

    pub(crate) fn dialog(cx: &mut TestAppContext, o: &Opened) -> Option<Entity<PullRequest>> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .pull_request
                .as_ref()
                .map(|(v, _)| v.clone())
        })
    }

    fn fields(cx: &mut TestAppContext, o: &Opened) -> (String, String) {
        let pr = dialog(cx, o).expect("the dialog");
        cx.update(|cx| {
            let pr = pr.read(cx);
            (
                pr.title.read(cx).value().to_string(),
                pr.body.read(cx).value().to_string(),
            )
        })
    }

    fn prompts(script: &Script) -> Vec<String> {
        script
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("session/prompt:"))
            .collect()
    }

    /// US2 Independent Test, US2.2–US2.5, US2.7, US2.8, US2.10.
    #[gpui_kit::test]
    fn the_dialog_drafts_from_the_branch_and_creates_on_the_provider(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let log = script.clone();
        let o = open(cx, script);

        // Cancel pushes nothing and opens nothing (US2.7, SC-003).
        open_dialog(cx, &o, "feature");
        wait_until(cx, "the draft", |cx| fields(cx, &o).0 == "Add notes");
        click(cx, o.window, "dialog-cancel");
        assert!(dialog(cx, &o).is_none());
        assert!(!bare_has(&o, "feature"));
        assert_eq!(cx.opened_url(), None);

        open_dialog(cx, &o, "feature");
        assert!(present(cx, o.window, "pr-head"));
        wait_until(cx, "the draft", |cx| fields(cx, &o).0 == "Add notes");
        let pr = dialog(cx, &o).unwrap();
        cx.update(|cx| {
            let pr = pr.read(cx);
            assert_eq!(pr.form.base, "main");
            assert_eq!(pr.form.bases, ["develop", "main"]);
        });
        let (_, body) = fields(cx, &o);
        assert!(body.starts_with("## Summary"), "{body}");
        let prompt = prompts(&log).pop().unwrap();
        assert!(prompt.contains("## Testing"), "{prompt}");
        assert!(prompt.contains("Add bread"), "{prompt}");
        assert!(!prompt.contains("github.com"), "{prompt}");
        assert!(!bare_has(&o, "feature"));

        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the page", |cx| cx.opened_url().is_some());
        let url = cx.opened_url().unwrap();
        assert!(
            url.starts_with("https://github.com/o/r/compare/main...feature?"),
            "{url}"
        );
        assert!(url.contains("title=Add%20notes"), "{url}");
        assert!(bare_has(&o, "feature"));
        assert!(dialog(cx, &o).is_none());
    }

    /// A base change drafts again until the user edits; a head with nothing
    /// new says so and Create is off (US2.6, Edge Cases).
    #[gpui_kit::test]
    fn a_base_change_drafts_again_until_an_edit(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let log = script.clone();
        let o = open(cx, script);
        open_dialog(cx, &o, "feature");
        wait_until(cx, "the draft", |cx| fields(cx, &o).0 == "Add notes");
        assert_eq!(prompts(&log).len(), 1);

        click(cx, o.window, "pr-base");
        click(cx, o.window, "pr-base-develop");
        wait_until(cx, "the second draft", |_| prompts(&log).len() == 2);
        let pr = dialog(cx, &o).unwrap();
        wait_until(cx, "its end", |cx| cx.update(|cx| !pr.read(cx).running()));

        let title = cx.update(|cx| pr.read(cx).title.clone());
        with(cx, o.window, move |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(title.read(cx), cx);
            w.focus(&handle, cx);
        });
        type_task(cx, o.window, "!");
        cx.run_until_parked();
        click(cx, o.window, "pr-base");
        click(cx, o.window, "pr-base-main");
        cx.run_until_parked();
        assert_eq!(prompts(&log).len(), 2);
        assert_eq!(fields(cx, &o).0, "Add notes!");
        click(cx, o.window, "dialog-cancel");

        git(&o.proj(), &["branch", "same", "main"]);
        open_dialog(cx, &o, "same");
        wait_until(cx, "the note", |cx| {
            let pr = dialog(cx, &o).unwrap();
            cx.update(|cx| pr.read(cx).note.clone())
                == Some("same has no commits that main does not have".into())
        });
        let pr = dialog(cx, &o).unwrap();
        cx.update(|cx| assert!(!pr.read(cx).can_create(cx)));
        assert_eq!(prompts(&log).len(), 2);
    }

    /// A push the remote refuses shows git's error and keeps the dialog
    /// with its text (US2.9).
    #[gpui_kit::test]
    fn a_refused_push_keeps_the_dialog(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let o = open(cx, script);
        let proj = o.proj().to_path_buf();
        git(&proj, &["switch", "-q", "-c", "other", "main"]);
        write(&proj, "other.txt", "other\n");
        git(&proj, &["add", "-A"]);
        git(&proj, &["commit", "-q", "-m", "Other"]);
        let bare = proj.parent().unwrap().join("remote.git");
        git(
            &proj,
            &[
                "push",
                "-q",
                bare.to_str().unwrap(),
                "other:refs/heads/feature",
            ],
        );
        git(&proj, &["switch", "-q", "feature"]);

        open_dialog(cx, &o, "feature");
        wait_until(cx, "the draft", |cx| fields(cx, &o).0 == "Add notes");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the failure", |cx| {
            cx.update(|cx| !o.shell.read(cx).git.read(cx).repos[0].busy)
                && present(cx, o.window, "dialog-details")
        });
        assert!(dialog(cx, &o).is_some());
        assert_eq!(fields(cx, &o).0, "Add notes");
        assert_eq!(cx.opened_url(), None);
    }

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| crate::toast::texts(w, cx))
    }

    fn head_and_base(cx: &mut TestAppContext, o: &Opened) -> (String, String) {
        wait_until(cx, "the base", |cx| {
            dialog(cx, o).is_some_and(|pr| cx.update(|cx| !pr.read(cx).form.base.is_empty()))
        });
        let pr = dialog(cx, o).unwrap();
        cx.update(|cx| (pr.read(cx).form.head.clone(), pr.read(cx).form.base.clone()))
    }

    /// The Git menu and the palette take the current branch, or say why
    /// they cannot (US2.1, Edge Cases, spec Deviations).
    #[gpui_kit::test]
    fn the_menu_bar_opens_the_current_branch_or_says_why(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let o = open(cx, script);
        let action = crate::menus::CreatePullRequest;
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(action.clone()), cx)
        });
        cx.run_until_parked();
        assert_eq!(head_and_base(cx, &o), ("feature".into(), "main".into()));
        click(cx, o.window, "dialog-cancel");

        git(&o.proj(), &["switch", "-q", "--detach"]);
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "git-refresh");
        wait_until(cx, "the detached head", |cx| {
            cx.update(|cx| {
                o.shell.read(cx).git.read(cx).repos[0]
                    .status
                    .as_ref()
                    .is_some_and(|s| matches!(s.head, coris_git::Head::Detached { .. }))
            })
        });
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(action.clone()), cx)
        });
        cx.run_until_parked();
        assert!(dialog(cx, &o).is_none());
        assert!(toasts(cx, &o).contains(&"Not on a branch".to_owned()));
    }

    /// Without a remote the menu bar says so and the graph's item is off
    /// (Edge Cases).
    #[gpui_kit::test]
    fn without_a_remote_nothing_opens(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", repo);
        wait_until(cx, "the repository", |cx| {
            cx.update(|cx| {
                o.shell
                    .read(cx)
                    .git
                    .read(cx)
                    .repos
                    .first()
                    .is_some_and(|b| b.status.is_some())
            })
        });
        trust_blocks(cx, &o, true);
        let action = crate::menus::CreatePullRequest;
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(action.clone()), cx)
        });
        cx.run_until_parked();
        assert!(toasts(cx, &o).contains(&"No remote to push to".to_owned()));

        click(cx, o.window, "center-tab-Graph");
        wait_until(cx, "the chip", |cx| {
            present(cx, o.window, "graph-branch-chip-main")
        });
        with(cx, o.window, |w, cx| {
            w.right_click("graph-branch-chip-main", cx)
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "graph-branch-menu-pull-request"));
        click(cx, o.window, "graph-branch-menu-pull-request");
        assert!(dialog(cx, &o).is_none());
    }

    /// The branch menu of a local chip opens the dialog for that branch
    /// (US2.1).
    #[gpui_kit::test]
    fn the_graph_branch_menu_opens_the_dialog(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let o = open(cx, script);
        click(cx, o.window, "center-tab-Graph");
        wait_until(cx, "the chip", |cx| {
            present(cx, o.window, "graph-branch-chip-develop")
        });
        with(cx, o.window, |w, cx| {
            w.right_click("graph-branch-chip-develop", cx)
        });
        cx.run_until_parked();
        click(cx, o.window, "graph-branch-menu-pull-request");
        assert_eq!(head_and_base(cx, &o), ("develop".into(), "main".into()));
    }

    /// Settings › Git › Pull request creation writes the folder's file, and
    /// the dialog follows it: the source remote and the base (US2.3, US2.8).
    #[gpui_kit::test]
    fn the_settings_choose_the_source_and_the_base(cx: &mut TestAppContext) {
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let o = open(cx, script);
        let proj = o.proj();
        let bare = proj.parent().unwrap().join("remote.git");
        git(
            &proj,
            &["remote", "add", "fork", "https://github.com/me/r.git"],
        );
        git(
            &proj,
            &["config", "remote.fork.pushurl", bare.to_str().unwrap()],
        );

        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-git");
        click(cx, o.window, "general-scope-folder-0");
        wait_until(cx, "the remotes", |cx| {
            present(cx, o.window, "git-pr-source-chip")
        });
        click(cx, o.window, "git-pr-source-chip");
        let fork = (0..4)
            .find(|n| {
                let id = format!("git-pr-source-{n}");
                present(cx, o.window, &id) && label(cx, o.window, &id).starts_with("fork")
            })
            .expect("fork in the menu");
        assert_eq!(
            label(cx, o.window, &format!("git-pr-source-{fork}")),
            "fork · me/r"
        );
        click(cx, o.window, &format!("git-pr-source-{fork}"));
        // Unset, the destination is the source.
        assert_eq!(
            label(cx, o.window, "git-pr-destination-chip"),
            "Same as source"
        );
        click(cx, o.window, "git-pr-destination-chip");
        let origin = (0..4)
            .find(|n| label(cx, o.window, &format!("git-pr-destination-{n}")).starts_with("origin"))
            .expect("origin in the menu");
        click(cx, o.window, &format!("git-pr-destination-{origin}"));

        let field = cx.update(|cx| o.shell.read(cx).git_page.pr_branch_field.clone().unwrap());
        with(cx, o.window, move |w, cx| {
            let handle = gpui_kit::Focusable::focus_handle(field.read(cx), cx);
            w.focus(&handle, cx);
            field.update(cx, |s, cx| s.set_value("develop", w, cx));
        });
        with(cx, o.window, |w, cx| w.press("enter", cx));
        cx.run_until_parked();
        let file = std::fs::read_to_string(proj.join(".coris").join("settings.json")).unwrap();
        assert!(file.contains("\"source\": \"fork\""), "{file}");
        assert!(
            file.contains("\"destination_branch\": \"develop\""),
            "{file}"
        );
        assert!(label(cx, o.window, "git-saved-as").contains("\"pull_request\""));

        open_dialog(cx, &o, "feature");
        assert_eq!(head_and_base(cx, &o), ("feature".into(), "develop".into()));
        wait_until(cx, "the draft", |cx| fields(cx, &o).0 == "Add notes");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the page", |cx| cx.opened_url().is_some());
        let url = cx.opened_url().unwrap();
        assert!(
            url.starts_with("https://github.com/o/r/compare/develop...me:feature?"),
            "{url}"
        );
        assert!(bare_has(&o, "feature"));
    }

    /// Every file under `dir` but the repositories' own, as bytes.
    fn files(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() {
                if name != ".git" && name != "remote.git" {
                    files(&path, out);
                }
            } else if let Ok(bytes) = std::fs::read(&path) {
                out.push((path, bytes));
            }
        }
    }

    /// SC-005: a token in the remote URL and a credential helper's password
    /// reach no prompt, page, log or saved file through a commit draft, a
    /// pull request draft, the push and the page.
    #[gpui_kit::test]
    fn no_credential_leaves_the_machine(cx: &mut TestAppContext) {
        const TOKEN: &str = "s3cr3t-token";
        const PASSWORD: &str = "helper-password";
        let script = Script::new().on_prompt("*", vec![Step::say("m", &[REPLY])]);
        let log = script.clone();
        let o = open_with(cx, script, "", |proj| {
            feature(proj);
            let url = format!("https://user:{TOKEN}@github.com/o/r.git");
            git(proj, &["remote", "set-url", "origin", &url]);
            let helper = format!("!f() {{ echo username=user; echo password={PASSWORD}; }}; f");
            git(proj, &["config", "credential.helper", &helper]);
            write(proj, "staged.txt", "staged\n");
            git(proj, &["add", "staged.txt"]);
        });
        wait_until(cx, "the repository", |cx| {
            cx.update(|cx| {
                o.shell
                    .read(cx)
                    .git
                    .read(cx)
                    .repos
                    .first()
                    .is_some_and(|b| b.status.is_some())
            })
        });
        trust_blocks(cx, &o, true);

        click(cx, o.window, "right-tab-Changes");
        wait_until(cx, "the sparkle", |cx| {
            present(cx, o.window, "commit-ai-proj")
        });
        click(cx, o.window, "commit-ai-proj");
        wait_until(cx, "the commit draft", |_| {
            log.calls().iter().any(|c| c.starts_with("session/prompt:"))
        });

        open_dialog(cx, &o, "feature");
        wait_until(cx, "the draft", |cx| fields(cx, &o).0 == "Add notes");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "the page", |cx| cx.opened_url().is_some());
        assert!(bare_has(&o, "feature"));

        let mut seen = log.calls();
        seen.push(cx.opened_url().unwrap());
        assert_eq!(prompts(&log).len(), 2);
        for text in &seen {
            assert!(!text.contains(TOKEN) && !text.contains(PASSWORD), "{text}");
        }
        let mut saved = Vec::new();
        files(o.dir.path(), &mut saved);
        assert!(!saved.is_empty());
        for (path, bytes) in saved {
            let text = String::from_utf8_lossy(&bytes);
            assert!(
                !text.contains(TOKEN) && !text.contains(PASSWORD),
                "{}",
                path.display()
            );
        }
    }
}
