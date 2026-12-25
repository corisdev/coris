//! What the running Coris does for the `coris` command (`058`): it takes the
//! steps of `command::route` with the actions the windows have already, and
//! answers. A command run with `--wait` is kept until its tabs are closed.
//!
//! Requests arrive on the foreground, one after another. Opening through
//! here has the rights of the same action in a window and no more (FR-007).

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_workspace::command::route::{Place, Step, WindowInfo, route};
use coris_workspace::command::{
    Answer, FileTarget, Incoming, OpenRequest, Reply, Target, WindowChoice,
};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AsyncApp, ClickEvent, Context, Entity, EntityId, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, TaskExt as _, TestSupportExt as _, Window, div,
};

use crate::editing::Done;
use crate::icons::{Codicon, codicon};
use crate::startup::open_paths;
use crate::theme::{self, color, size};
use crate::windows::{self, AppState, Windows};
use crate::{CenterTab, Shell};

/// How long a Coris started by a command shows no window while none asks
/// for one (research R5).
const FIRST_REQUEST: Duration = Duration::from_secs(10);

/// What is dealt with in order, one after another.
pub(crate) enum Event {
    Incoming(Incoming),
    /// The user is no longer asked whether to quit, and stays.
    Resume,
}

impl From<Incoming> for Event {
    fn from(incoming: Incoming) -> Self {
        Self::Incoming(incoming)
    }
}

/// The commands connected now.
#[derive(Default)]
struct Commands {
    connected: BTreeSet<u64>,
    /// Came while the user was asked whether to quit.
    held: VecDeque<(u64, OpenRequest, Reply)>,
    waiting: Vec<Waiter>,
    /// Coris was started for a command and has shown no window yet.
    starting: bool,
    events: Option<UnboundedSender<Event>>,
}

impl Global for Commands {}

/// A command that returns once its tabs are closed.
struct Waiter {
    id: u64,
    reply: Reply,
    /// Files and comparisons, with the window's shell.
    tabs: Vec<(EntityId, CenterTab)>,
}

pub(crate) fn init(cx: &mut App) {
    let (tx, mut rx) = unbounded();
    cx.default_global::<Commands>().events = Some(tx);
    cx.spawn(async move |cx| {
        while let Some(event) = rx.next().await {
            match event {
                Event::Incoming(incoming) => receive(incoming, cx).await,
                Event::Resume => resume(cx).await,
            }
        }
    })
    .detach();
    // A window takes its tabs along without closing them one by one.
    cx.on_window_closed(|cx, _| drop_tabs(cx, |(shell, _), cx| !Windows::is_open(*shell, cx)))
        .detach();
}

/// Where the commands' messages and [`windows::Asking`]'s go.
pub(crate) fn sender(cx: &mut App) -> UnboundedSender<Event> {
    let events = cx.default_global::<Commands>().events.clone();
    events.unwrap_or_else(|| unbounded().0)
}

/// Coris was started by a command, whose request opens the first window; an
/// ordinary start follows when none comes.
pub(crate) fn wait_for_the_first(cx: &mut App) {
    cx.default_global::<Commands>().starting = true;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_REQUEST).await;
        cx.update(|cx| {
            if std::mem::take(&mut cx.default_global::<Commands>().starting) {
                start_windows(cx);
            }
        });
    })
    .detach();
}

fn start_windows(cx: &mut App) {
    for window in crate::open_start_windows(None, false, cx) {
        window.detach_and_log_err(cx);
    }
}

/// The user stays: the commands held meanwhile are answered.
async fn resume(cx: &mut AsyncApp) {
    loop {
        let next = cx.update(|cx| {
            if windows::quit_is_asked(cx) {
                return None;
            }
            cx.default_global::<Commands>().held.pop_front()
        });
        let Some((id, request, reply)) = next else {
            return;
        };
        handle(id, request, reply, cx).await;
    }
}

async fn receive(incoming: Incoming, cx: &mut AsyncApp) {
    match incoming {
        Incoming::Request {
            id,
            request,
            mut reply,
        } => {
            let hold = cx.update(|cx| {
                let asked = windows::quit_is_asked(cx);
                let commands = cx.default_global::<Commands>();
                commands.connected.insert(id);
                // In order: one that came before may still be held.
                asked || !commands.held.is_empty()
            });
            if hold {
                reply.send(Answer::Held(true));
                let held = (id, request, reply);
                cx.update(|cx| cx.default_global::<Commands>().held.push_back(held));
                return;
            }
            handle(id, request, reply, cx).await;
        }
        Incoming::Gone(id) => cx.update(|cx| {
            let commands = cx.default_global::<Commands>();
            commands.connected.remove(&id);
            commands.held.retain(|(held, ..)| *held != id);
            let before = commands.waiting.len();
            commands.waiting.retain(|w| w.id != id);
            if commands.waiting.len() != before {
                cx.refresh_windows();
            }
        }),
    }
}

/// Opens files as `coris <file>` does when no window has a workspace (File ›
/// Open File… on the welcome screen, `068` US3.10).
pub(crate) fn open_files(files: Vec<PathBuf>, cx: &mut App) {
    let targets = files.into_iter().map(|path| {
        Target::File(FileTarget {
            path,
            line: None,
            column: None,
        })
    });
    let request = OpenRequest {
        targets: targets.collect(),
        ..Default::default()
    };
    cx.spawn(async move |cx| handle(0, request, Reply::new(|_| {}), cx).await)
        .detach();
}

/// The open windows as `route` wants them, last active first.
fn window_infos(cx: &App) -> Vec<WindowInfo> {
    let info = |(handle, shell): (AnyWindowHandle, Entity<Shell>)| {
        let workspace = &shell.read(cx).workspace;
        WindowInfo {
            id: handle.window_id().as_u64(),
            workspace: workspace.key(),
            roots: workspace.projects.iter().map(|p| p.root.clone()).collect(),
            welcome: workspace.projects.is_empty(),
        }
    };
    Windows::by_activity(cx).into_iter().map(info).collect()
}

async fn handle(id: u64, request: OpenRequest, reply: Reply, cx: &mut AsyncApp) {
    let process = std::process::id();
    let (steps, first) = cx.update(|cx| {
        let first = std::mem::take(&mut cx.default_global::<Commands>().starting);
        (route(&request, &window_infos(cx), process), first)
    });
    let run = Run {
        id,
        wait: request.wait,
        add: request.window == WindowChoice::Add,
        agent: request
            .origin
            .is_some_and(|o| o.agent && o.process == process),
        reply: Some(reply),
        opened: None,
        front: None,
        tabs: Vec::new(),
        message: None,
        failure: None,
    };
    run.steps(steps.into(), cx).await;
    // What it named could not be opened: Coris is not left without a window.
    if first {
        cx.update(|cx| {
            if Windows::count(cx) == 0 {
                start_windows(cx);
            }
        });
    }
}

/// One request on its way through its steps.
struct Run {
    id: u64,
    wait: bool,
    /// `--add`, which alone says what it added.
    add: bool,
    /// An agent asks: tabs open behind what the user is doing.
    agent: bool,
    /// `None` once it has its answer.
    reply: Option<Reply>,
    opened: Option<AnyWindowHandle>,
    /// The window to bring forward at the end.
    front: Option<AnyWindowHandle>,
    tabs: Vec<(EntityId, CenterTab)>,
    message: Option<String>,
    /// The first thing that could not be done.
    failure: Option<String>,
}

impl Drop for Run {
    /// Cancelled at a question before it had its answer.
    fn drop(&mut self) {
        self.answer(Answer::Failed {
            reason: "cancelled".into(),
        });
    }
}

impl Run {
    fn answer(&mut self, answer: Answer) {
        if let Some(mut reply) = self.reply.take() {
            reply.send(answer);
        }
    }

    async fn steps(mut self, mut steps: VecDeque<Step>, cx: &mut AsyncApp) {
        let untitled_dir = cx.update(|cx| cx.global::<AppState>().untitled_dir.clone());
        while let Some(step) = steps.pop_front() {
            let done = match step {
                Step::Replace(window, paths) => match open_paths(&paths, &untitled_dir) {
                    Ok(workspace) => {
                        return cx.update(|cx| self.replace(window, workspace, steps, cx));
                    }
                    Err(reason) => Err(reason),
                },
                Step::OpenNew(paths) => self.open_new(&paths, &untitled_dir, cx).await,
                step => cx.update(|cx| self.step(step, cx)),
            };
            if let Err(reason) = done {
                self.failure.get_or_insert(reason);
            }
        }
        cx.update(|cx| self.finish(cx));
    }

    async fn open_new(
        &mut self,
        paths: &[PathBuf],
        untitled_dir: &Path,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        let workspace = open_paths(paths, untitled_dir)?;
        let opening = cx.update(|cx| windows::open_workspace_window(workspace, cx));
        let (handle, _) = opening.await.map_err(|e| e.to_string())?;
        self.opened = Some(handle);
        self.front = self.opened;
        Ok(())
    }

    fn step(&mut self, step: Step, cx: &mut App) -> Result<(), String> {
        match step {
            Step::Front(window) => self.front = Some(find(window, cx)?.0),
            Step::OpenIn(window, paths) => {
                let workspace = open_paths(&paths, &cx.global::<AppState>().untitled_dir)?;
                let handle = act(window, cx, |shell, window, cx| {
                    shell.open_workspace(workspace, window, cx)
                })?
                .0;
                self.front = Some(handle);
            }
            Step::Add(window, folder) => {
                let (handle, message) = act(window, cx, |shell, window, cx| {
                    shell.add_folder_for_command(folder, window, cx)
                })?;
                let message = message?;
                self.message = self.add.then_some(message);
                self.show(handle);
            }
            Step::File(place, file) => {
                let select = !self.agent;
                let (handle, tab) = act(self.at(place)?, cx, |shell, window, cx| {
                    let id = shell.open_file_at(&file, select, window, cx)?;
                    Ok::<_, String>((cx.entity_id(), CenterTab::File(id)))
                })?;
                self.show(handle);
                self.tabs.push(tab?);
            }
            Step::Diff(place, a, b) => {
                let select = !self.agent;
                let (handle, tab) = act(self.at(place)?, cx, |shell, _, cx| {
                    let id = shell.open_comparison(&a, &b, select, cx)?;
                    Ok::<_, String>((cx.entity_id(), CenterTab::Diff(id)))
                })?;
                self.show(handle);
                self.tabs.push(tab?);
            }
            Step::OpenNew(..) | Step::Replace(..) => unreachable!("taken in `steps`"),
        }
        Ok(())
    }

    fn at(&self, place: Place) -> Result<u64, String> {
        match place {
            Place::Window(window) => Ok(window),
            Place::Opened => self
                .opened
                .map(|handle| handle.window_id().as_u64())
                .ok_or_else(|| "no window could be opened".into()),
        }
    }

    /// An agent's tab leaves the windows as they are (US7.4).
    fn show(&mut self, handle: AnyWindowHandle) {
        if !self.agent {
            self.front = Some(handle);
        }
    }

    /// `workspace` in place of the window's, after its usual questions; the
    /// other steps follow when they are answered.
    fn replace(
        mut self,
        window: u64,
        workspace: coris_workspace::Workspace,
        rest: VecDeque<Step>,
        cx: &mut App,
    ) {
        let Ok((handle, shell)) = find(window, cx) else {
            return self.finish(cx);
        };
        self.front = Some(handle);
        let run = Rc::new(RefCell::new(Some((self, rest))));
        let open = run.clone();
        let then: Done = Rc::new(move |_, _, cx| {
            if let Some((run, rest)) = open.borrow_mut().take() {
                cx.spawn(async move |_, cx| run.steps(rest, cx).await)
                    .detach();
            }
        });
        handle
            .update(cx, |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.replace_workspace(Ok(workspace), then, window, cx)
                })
            })
            .ok();
        // Still there: the user is asked, and that is the answer (US5.5).
        if let Some((run, _)) = run.borrow_mut().as_mut() {
            if run.wait {
                if let Some(reply) = &mut run.reply {
                    reply.send(Answer::Held(true));
                }
            } else {
                run.answer(Answer::Accepted { message: None });
            }
            bring_forward(handle, cx);
        }
    }

    fn finish(mut self, cx: &mut App) {
        if let Some(handle) = self.front {
            bring_forward(handle, cx);
        }
        if let Some(reason) = self.failure.take() {
            return self.answer(Answer::Failed { reason });
        }
        let message = self.message.take();
        // Interrupted while a question was up: nobody waits.
        let connected = cx.default_global::<Commands>().connected.contains(&self.id);
        if self.wait && connected && !self.tabs.is_empty() {
            let Some(mut reply) = self.reply.take() else {
                return;
            };
            reply.send(Answer::Accepted { message });
            let tabs = std::mem::take(&mut self.tabs);
            let id = self.id;
            let waiting = &mut cx.default_global::<Commands>().waiting;
            waiting.push(Waiter { id, reply, tabs });
            // The bar, on a tab that may be shown already.
            cx.refresh_windows();
            return;
        }
        self.answer(Answer::Accepted { message });
    }
}

fn find(window: u64, cx: &App) -> Result<(AnyWindowHandle, Entity<Shell>), String> {
    Windows::by_activity(cx)
        .into_iter()
        .find(|(handle, _)| handle.window_id().as_u64() == window)
        .ok_or_else(|| "the window was closed".into())
}

/// Runs `f` on the shell of `window`.
fn act<R>(
    window: u64,
    cx: &mut App,
    f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
) -> Result<(AnyWindowHandle, R), String> {
    let (handle, shell) = find(window, cx)?;
    let done = handle
        .update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| f(shell, window, cx))
        })
        .map_err(|e| e.to_string())?;
    Ok((handle, done))
}

/// `handle` in front of everything, the terminal that asked included
/// (research R7).
fn bring_forward(handle: AnyWindowHandle, cx: &mut App) {
    if cfg!(target_os = "macos") {
        cx.activate(true);
    }
    handle
        .update(cx, |_, window, _| window.activate_window())
        .ok();
}

/// The tabs for which `closed` is true are no longer waited for; a command
/// with none left returns.
fn drop_tabs(cx: &mut App, closed: impl Fn(&(EntityId, CenterTab), &App) -> bool) {
    if cx
        .try_global::<Commands>()
        .is_none_or(|c| c.waiting.is_empty())
    {
        return;
    }
    let mut waiting = std::mem::take(&mut cx.global_mut::<Commands>().waiting);
    waiting.retain_mut(|waiter| {
        waiter.tabs.retain(|tab| !closed(tab, cx));
        if waiter.tabs.is_empty() {
            waiter.reply.send(Answer::Done(true));
        }
        !waiter.tabs.is_empty()
    });
    cx.global_mut::<Commands>().waiting = waiting;
}

/// The tabs of `shell` may have changed.
pub(crate) fn tabs_changed(shell: &Shell, cx: &mut Context<Shell>) {
    let id = cx.entity_id();
    drop_tabs(cx, |(at, tab), cx| {
        *at == id && shell.live_tab(*tab, cx) != *tab
    });
}

/// Coris quits, which closes every tab (US6.5).
pub(crate) fn release_waiting(cx: &mut App) {
    drop_tabs(cx, |_, _| true);
}

fn is_waited(shell: EntityId, tab: CenterTab, cx: &App) -> bool {
    cx.try_global::<Commands>()
        .is_some_and(|c| c.waiting.iter().any(|w| w.tabs.contains(&(shell, tab))))
}

/// What waits for the tab of `path`: git, for the files it opens in its own
/// folder (research R11).
fn waiting_text(path: Option<&Path>) -> (Option<&'static str>, &'static str) {
    let git = path
        .filter(|p| p.components().any(|c| c.as_os_str() == ".git"))
        .and_then(|p| p.file_name()?.to_str())
        .and_then(|name| match name {
            "COMMIT_EDITMSG" => Some("git commit"),
            "MERGE_MSG" => Some("git merge"),
            "TAG_EDITMSG" => Some("git tag"),
            "git-rebase-todo" => Some("git rebase"),
            _ => None,
        });
    match git {
        Some(name) => (Some(name), "is waiting for this tab"),
        None => (None, "A terminal is waiting for this tab"),
    }
}

impl Shell {
    /// Adds a folder as Add Folder to Workspace… does; what the command
    /// prints.
    fn add_folder_for_command(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        use coris_workspace::WorkspaceError::DuplicateFolder;
        let name = folder.file_name().map_or_else(
            || folder.display().to_string(),
            |n| n.to_string_lossy().into(),
        );
        // Named as it was: a second folder makes it Untitled (`060`).
        let workspace = self.workspace.name();
        let added = self.try_add_folder(folder, window, cx);
        match added {
            Ok(()) => Ok(format!("Added {name} to {workspace}.")),
            Err(DuplicateFolder(_)) => Ok(format!("{name} is already in {workspace}.")),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The bar of a tab a command waits for (`CommandLine.dc.html`, card 8).
    pub(crate) fn waiting_bar(&self, tab: CenterTab, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !is_waited(cx.entity_id(), tab, cx) {
            return None;
        }
        let path = match tab {
            CenterTab::File(id) => self.editors.read(cx).doc(id).map(|d| d.path.clone()),
            _ => None,
        };
        let (name, text) = waiting_text(path.as_deref());
        let label = name.map_or_else(|| text.to_owned(), |name| format!("{name} {text}"));
        let mono = crate::widgets::Fonts::mono(cx);
        let bar = div()
            .id("waiting-bar")
            .aria_label(label)
            .h(size(theme::WAITING_BAR_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .px(size(theme::SPACE_12))
            .bg(color(theme::WAITING_BAR))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(codicon(
                Codicon::Watch,
                theme::WAITING_BAR_ICON,
                theme::PRIMARY,
            ))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .gap(size(theme::SPACE_4))
                    .when_some(name, |el, name| {
                        el.child(
                            div()
                                .font_family(mono)
                                .text_size(theme::code(theme::TEXT_SM))
                                .child(name),
                        )
                    })
                    .child(text),
            )
            .child(
                div()
                    .id("waiting-bar-close")
                    .cursor_pointer()
                    .text_color(color(theme::PRIMARY))
                    .child("Close and continue")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_waited(tab, window, cx)
                    }))
                    .test_support(),
            )
            .test_support();
        Some(bar.into_any_element())
    }

    /// "Close and continue": saves, and closes only what was saved.
    fn close_waited(&mut self, tab: CenterTab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            CenterTab::File(id) => {
                let saved = self
                    .editors
                    .update(cx, |e, cx| !e.is_modified(id) || e.save_reporting(id, cx));
                if saved {
                    self.close_doc(id, cx);
                    self.focus_center(window, cx);
                }
            }
            CenterTab::Diff(id) => self.close_diff(id, cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use coris_agent::testing::Script;
    use coris_workspace::command::Origin;
    use gpui_kit::component::Root;
    use gpui_kit::{AppContext as _, TestAppContext, WindowHandle};

    use super::*;
    use crate::agent_sessions::window_tests::{open_second_with, open_with};
    use crate::diff_view::DiffKey;
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};

    /// What a command was told, and whether its connection is still open.
    struct Told {
        answers: Arc<Mutex<Vec<Answer>>>,
        id: u64,
    }

    impl Told {
        fn all(&self) -> Vec<Answer> {
            self.answers.lock().unwrap().clone()
        }

        fn open(&self) -> bool {
            Arc::strong_count(&self.answers) > 1
        }

        fn gone(&self, cx: &mut TestAppContext) {
            let id = self.id;
            send(cx, Incoming::Gone(id));
            cx.run_until_parked();
        }
    }

    fn send(cx: &mut TestAppContext, incoming: Incoming) {
        let events = cx.update(sender);
        events.unbounded_send(incoming.into()).unwrap();
    }

    fn ask(cx: &mut TestAppContext, request: OpenRequest) -> Told {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let answers = Arc::new(Mutex::new(Vec::new()));
        let told = answers.clone();
        let reply = Reply::new(move |answer| told.lock().unwrap().push(answer));
        send(cx, Incoming::Request { id, request, reply });
        cx.run_until_parked();
        Told { answers, id }
    }

    fn accepted() -> Answer {
        Answer::Accepted { message: None }
    }

    fn folders(paths: &[&Path]) -> OpenRequest {
        OpenRequest {
            targets: paths.iter().map(|p| Target::Folder((*p).into())).collect(),
            ..Default::default()
        }
    }

    fn file_at(path: &Path, line: Option<u32>, column: Option<u32>) -> OpenRequest {
        OpenRequest {
            targets: vec![Target::File(FileTarget {
                path: path.into(),
                line,
                column,
            })],
            ..Default::default()
        }
    }

    fn files(paths: &[&Path], wait: bool) -> OpenRequest {
        let targets = paths.iter().flat_map(|p| file_at(p, None, None).targets);
        OpenRequest {
            targets: targets.collect(),
            wait,
            ..Default::default()
        }
    }

    fn one(cx: &mut TestAppContext) -> Opened {
        open_with(cx, Script::new(), "", |proj| {
            write(proj, "a.rs", "// one\n// two\n// three");
            write(proj, "b.rs", "// b\n");
        })
    }

    /// A second window, in front of the first, over a folder with `c.rs`.
    fn two(cx: &mut TestAppContext) -> (Opened, Opened) {
        let o1 = one(cx);
        let o2 = open_second_with(cx, &o1, Script::new());
        write(&o2.proj(), "c.rs", "// c\n");
        (o1, o2)
    }

    fn count(cx: &mut TestAppContext) -> usize {
        cx.update(|cx| Windows::count(cx))
    }

    fn front(cx: &mut TestAppContext) -> Option<AnyWindowHandle> {
        cx.run_until_parked();
        cx.update(|cx| cx.active_window())
    }

    fn roots(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<PathBuf> {
        let projects = |cx: &mut App| shell.read(cx).workspace.projects.clone();
        cx.update(projects).into_iter().map(|p| p.root).collect()
    }

    /// The window opened, or active, last.
    fn newest(cx: &mut TestAppContext) -> (WindowHandle<Root>, Entity<Shell>) {
        let last = |cx: &mut App| Windows::by_activity(cx).into_iter().next();
        let (handle, shell) = cx.update(last).unwrap();
        (handle.downcast().unwrap(), shell)
    }

    fn open_files(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            let docs = o.shell.read(cx).editors.read(cx).docs();
            docs.iter()
                .map(|d| d.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        })
    }

    fn center(cx: &mut TestAppContext, o: &Opened) -> CenterTab {
        cx.update(|cx| o.shell.read(cx).center)
    }

    /// One-based, as the status bar shows it.
    fn cursor(cx: &mut TestAppContext, o: &Opened) -> (u32, u32) {
        cx.update(|cx| o.shell.read(cx).cursor_position(cx))
            .unwrap()
    }

    fn edit(cx: &mut TestAppContext, o: &Opened, text: &'static str) {
        let CenterTab::File(id) = center(cx, o) else {
            panic!("no file is shown")
        };
        let state = cx.update(|cx| {
            let editors = o.shell.read(cx).editors.read(cx);
            editors.doc(id).unwrap().state.clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |state, cx| state.insert(text, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn close(cx: &mut TestAppContext, window: AnyWindowHandle) {
        cx.update_window(window, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
    }

    fn from(o: &Opened, agent: bool) -> Option<Origin> {
        Some(Origin {
            process: std::process::id(),
            window: AnyWindowHandle::from(o.window).window_id().as_u64(),
            agent,
        })
    }

    // User Story 1.

    #[gpui_kit::test]
    fn an_open_folder_comes_forward_and_another_opens_a_window(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        let told = ask(cx, folders(&[&o1.proj()]));
        assert_eq!(told.all(), [accepted()]);
        assert!(!told.open(), "the command returns");
        assert_eq!(count(cx), 2);
        assert_eq!(front(cx), Some(o1.window.into()));
        // Whatever `-n` says (US5.6).
        let told = ask(
            cx,
            OpenRequest {
                window: WindowChoice::New,
                ..folders(&[&o2.proj()])
            },
        );
        assert_eq!(told.all(), [accepted()]);
        assert_eq!(count(cx), 2);
        assert_eq!(front(cx), Some(o2.window.into()));

        let other = o1.dir.path().canonicalize().unwrap().join("other");
        write(&other, ".coris/settings.json", "{}");
        assert_eq!(ask(cx, folders(&[&other])).all(), [accepted()]);
        assert_eq!(count(cx), 3);
        let (window, shell) = newest(cx);
        assert_eq!(roots(cx, &shell), std::slice::from_ref(&other));
        assert_eq!(front(cx), Some(window.into()));
        // Opening it gave it nothing (FR-007).
        cx.update(|cx| {
            let shell = shell.read(cx);
            assert!(!shell.state.is_trusted(&other).unwrap());
            assert!(shell.agents.read(cx).sessions().is_empty());
            assert!(shell.terminals.tabs.is_empty());
        });
    }

    #[gpui_kit::test]
    fn a_folder_opens_in_the_welcome_window(cx: &mut TestAppContext) {
        let o = one(cx);
        cx.update(windows::new_window);
        cx.run_until_parked();
        let (window, shell) = newest(cx);
        // It is the one the user was in last.
        ask(cx, OpenRequest::default());
        assert_eq!(front(cx), Some(window.into()));
        let other = o.dir.path().canonicalize().unwrap().join("other");
        std::fs::create_dir(&other).unwrap();
        assert_eq!(ask(cx, folders(&[&other])).all(), [accepted()]);
        assert_eq!(count(cx), 2);
        assert_eq!(roots(cx, &shell), [other]);
    }

    #[gpui_kit::test]
    fn with_no_window_a_command_opens_one(cx: &mut TestAppContext) {
        let o = one(cx);
        let proj = o.proj();
        close(cx, o.window.into());
        assert_eq!(ask(cx, OpenRequest::default()).all(), [accepted()]);
        assert_eq!(count(cx), 1);
        let (window, _) = newest(cx);
        assert!(present(cx, window, "welcome"));
        close(cx, window.into());
        assert_eq!(ask(cx, folders(&[&proj])).all(), [accepted()]);
        let (_, shell) = newest(cx);
        assert_eq!(roots(cx, &shell), [proj]);
    }

    #[gpui_kit::test]
    fn a_workspace_file_opens_or_says_why_not(cx: &mut TestAppContext) {
        let o = one(cx);
        let dir = o.dir.path().canonicalize().unwrap();
        write(
            &dir,
            "s.coris-workspace",
            r#"{"folders":[{"path":"proj"}]}"#,
        );
        write(&dir, "bad.coris-workspace", "{");
        let open = |name: &str| OpenRequest {
            targets: vec![Target::WorkspaceFile(dir.join(name))],
            ..Default::default()
        };
        assert_eq!(ask(cx, open("s.coris-workspace")).all(), [accepted()]);
        assert_eq!(count(cx), 2, "a file and its folder are two workspaces");
        let told = ask(cx, open("bad.coris-workspace")).all();
        assert!(matches!(&told[..], [Answer::Failed { .. }]), "{told:?}");
        assert_eq!(count(cx), 2);
    }

    #[gpui_kit::test]
    fn a_coris_started_for_a_command_opens_one_window(cx: &mut TestAppContext) {
        let o = one(cx);
        let proj = o.proj();
        close(cx, o.window.into());
        cx.update(wait_for_the_first);
        cx.run_until_parked();
        assert_eq!(count(cx), 0);
        ask(cx, folders(&[&proj]));
        assert_eq!(count(cx), 1);
        cx.executor().advance_clock(FIRST_REQUEST * 2);
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        // The command never came, or what it named does not open.
        let (window, _) = newest(cx);
        close(cx, window.into());
        cx.update(wait_for_the_first);
        cx.executor().advance_clock(FIRST_REQUEST * 2);
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        let (window, _) = newest(cx);
        close(cx, window.into());
        cx.update(wait_for_the_first);
        let told = ask(cx, folders(&[Path::new("/nowhere")])).all();
        assert!(matches!(&told[..], [Answer::Failed { .. }]), "{told:?}");
        assert_eq!(count(cx), 1);
    }

    #[gpui_kit::test]
    fn an_ordinary_start_brings_the_last_windows_back(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        cx.update(|cx| {
            let open = Windows::open_windows(cx);
            o1.shell.read(cx).state.save_open_windows(&open).unwrap();
        });
        let mut before = [o1.proj(), o2.proj()];
        close(cx, o1.window.into());
        close(cx, o2.window.into());
        let opening = cx.update(|cx| crate::open_start_windows(None, true, cx));
        cx.run_until_parked();
        assert_eq!(opening.len(), 2);
        let mut after: Vec<_> = cx
            .update(|cx| window_infos(cx))
            .into_iter()
            .flat_map(|w| w.roots)
            .collect();
        before.sort();
        after.sort();
        assert_eq!(after, before);
    }

    /// A request that comes while Coris asks whether to quit, once the
    /// question is gone without quitting.
    fn held_until(
        cx: &mut TestAppContext,
        o: &Opened,
        start: impl FnOnce(&mut TestAppContext),
        end: impl FnOnce(&mut TestAppContext),
    ) {
        start(cx);
        cx.run_until_parked();
        let proj = o.proj();
        let first = ask(cx, files(&[&proj.join("a.rs")], false));
        let second = ask(cx, files(&[&proj.join("b.rs")], false));
        assert_eq!(first.all(), [Answer::Held(true)]);
        assert_eq!(second.all(), [Answer::Held(true)]);
        end(cx);
        cx.run_until_parked();
        assert_eq!(first.all(), [Answer::Held(true), accepted()]);
        assert_eq!(second.all(), [Answer::Held(true), accepted()]);
        assert_eq!(open_files(cx, o), ["a.rs", "b.rs"], "in order");
    }

    #[gpui_kit::test]
    fn a_command_waits_while_quitting_is_asked(cx: &mut TestAppContext) {
        let o = one(cx);
        let window = o.window;
        held_until(
            cx,
            &o,
            |cx| cx.update(windows::quit),
            |cx| {
                // Asked again: the same question.
                cx.update(windows::quit);
                cx.run_until_parked();
                click(cx, window, "dialog-cancel")
            },
        );
    }

    #[gpui_kit::test]
    fn a_quit_that_cannot_go_on_lets_commands_in(cx: &mut TestAppContext) {
        // "Don't ask again" cannot be saved.
        let o = one(cx);
        let window = o.window;
        let settings = o.dir.path().join("user/settings.json");
        held_until(
            cx,
            &o,
            |cx| cx.update(windows::quit),
            |cx| {
                std::fs::remove_file(&settings).unwrap();
                std::fs::create_dir(&settings).unwrap();
                click(cx, window, "dialog-dont-ask");
                click(cx, window, "dialog-confirm");
                std::fs::remove_dir(&settings).unwrap();
            },
        );
        assert!(!cx.update(|cx| windows::quit_is_asked(cx)));
    }

    #[gpui_kit::test]
    fn a_dialog_in_the_way_of_quitting_holds_nothing(cx: &mut TestAppContext) {
        let o = one(cx);
        with(cx, o.window, crate::dialog::about);
        cx.update(windows::quit);
        cx.run_until_parked();
        let told = ask(cx, files(&[&o.proj().join("a.rs")], false));
        assert_eq!(told.all(), [accepted()]);
    }

    #[gpui_kit::test]
    fn a_restart_that_fails_holds_nothing(cx: &mut TestAppContext) {
        let o = one(cx);
        crate::update_model::tests::ready_to_install(cx, &o.proj().join(".."));
        cx.update(|cx| {
            let model = crate::update_model::UpdateModel::global(cx).unwrap();
            let ready = model.read(cx).dir.ready();
            std::fs::remove_dir_all(ready).unwrap();
        });
        cx.update(windows::restart_for_update);
        cx.run_until_parked();
        let told = ask(cx, files(&[&o.proj().join("a.rs")], false));
        assert_eq!(told.all(), [accepted()]);
    }

    // User Story 5.

    #[gpui_kit::test]
    fn a_file_opens_at_its_line_in_the_window_that_has_it(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        let a = o1.proj().join("a.rs");
        for (line, column, at) in [
            (None, None, (1, 1)),
            (Some(2), None, (2, 1)),
            (Some(2), Some(4), (2, 4)),
            (Some(2), Some(99), (2, 7)),
            (Some(99), None, (3, 1)),
            (Some(0), Some(0), (1, 1)),
        ] {
            assert_eq!(ask(cx, file_at(&a, line, column)).all(), [accepted()]);
            assert_eq!(cursor(cx, &o1), at, "{line:?} {column:?}");
        }
        assert_eq!(open_files(cx, &o1), ["a.rs"]);
        assert!(open_files(cx, &o2).is_empty());
        assert_eq!(front(cx), Some(o1.window.into()));
        // In no workspace: the last active window (US5.2).
        let outside = o2.dir.path().join("outside.rs");
        std::fs::write(&outside, "").unwrap();
        ask(cx, files(&[&outside], false));
        assert_eq!(open_files(cx, &o1), ["a.rs", "outside.rs"]);
    }

    #[gpui_kit::test]
    fn a_file_with_no_workspace_open_brings_its_folder(cx: &mut TestAppContext) {
        let o = one(cx);
        let a = o.proj().join("a.rs");
        close(cx, o.window.into());
        assert_eq!(ask(cx, files(&[&a], false)).all(), [accepted()]);
        let (_, shell) = newest(cx);
        assert_eq!(roots(cx, &shell), [o.proj()]);
        cx.update(|cx| assert_eq!(shell.read(cx).editors.read(cx).docs().len(), 1));
    }

    #[gpui_kit::test]
    fn a_file_the_editor_refuses_fails_and_is_shown(cx: &mut TestAppContext) {
        let o = one(cx);
        std::fs::write(o.proj().join("x.bin"), [0, 1, 2]).unwrap();
        for wait in [false, true] {
            let told = ask(cx, files(&[&o.proj().join("x.bin")], wait));
            let reason = "x.bin is a binary file.".to_owned();
            assert_eq!(told.all(), [Answer::Failed { reason }]);
            assert!(!told.open());
        }
        let shown = with(cx, o.window, |w, cx| crate::toast::texts(w, cx));
        assert_eq!(shown, ["x.bin is a binary file."]);
    }

    #[gpui_kit::test]
    fn several_folders_open_together(cx: &mut TestAppContext) {
        let o = one(cx);
        let dir = o.dir.path().canonicalize().unwrap();
        let [api, web] = ["api", "web"].map(|name| {
            write(&dir, &format!("{name}/x.rs"), "");
            dir.join(name)
        });
        ask(cx, folders(&[&web, &api]));
        assert_eq!(count(cx), 2);
        let (_, shell) = newest(cx);
        assert_eq!(roots(cx, &shell), [web.clone(), api.clone()]);
        // One is open already: the others join it, and the file opens there.
        let mut request = folders(&[&api, &o.proj()]);
        let file = api.join("x.rs");
        request.targets.extend(files(&[&file], false).targets);
        // Only `--add` says what it added.
        assert_eq!(ask(cx, request).all(), [accepted()]);
        assert_eq!(count(cx), 2);
        assert_eq!(roots(cx, &o.shell), [o.proj(), api]);
        assert_eq!(open_files(cx, &o), ["x.rs"]);
    }

    #[gpui_kit::test]
    fn add_says_what_it_added(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        let infra = o1.dir.path().canonicalize().unwrap().join("infra");
        std::fs::create_dir(&infra).unwrap();
        let add = |path: &Path, window| OpenRequest {
            window,
            ..folders(&[path])
        };
        for message in ["Added infra to proj.", "infra is already in Untitled."] {
            let told = ask(cx, add(&infra, WindowChoice::Add));
            let message = Some(message.to_owned());
            assert_eq!(told.all(), [Answer::Accepted { message }]);
        }
        assert_eq!(roots(cx, &o2.shell), [o2.proj(), infra]);
        assert_eq!(roots(cx, &o1.shell), [o1.proj()]);
    }

    #[gpui_kit::test]
    fn reuse_replaces_after_the_usual_questions(cx: &mut TestAppContext) {
        let o = one(cx);
        let other = o.dir.path().canonicalize().unwrap().join("other");
        write(&other, "x.rs", "");
        let request = |wait| OpenRequest {
            window: WindowChoice::Reuse,
            wait,
            targets: vec![
                Target::Folder(other.clone()),
                file_at(&other.join("x.rs"), None, None).targets.remove(0),
            ],
            ..Default::default()
        };
        ask(cx, files(&[&o.proj().join("a.rs")], false));
        edit(cx, &o, "// edit\n");

        // Asked: that is the answer. Cancel changes nothing.
        let told = ask(cx, request(false));
        assert_eq!(told.all(), [accepted()]);
        click(cx, o.window, "dialog-cancel");
        assert_eq!(roots(cx, &o.shell), [o.proj()]);

        // With `--wait` there is a tab to wait for only later.
        let told = ask(cx, request(true));
        assert_eq!(told.all(), [Answer::Held(true)]);
        click(cx, o.window, "dialog-cancel");
        let reason = "cancelled".to_owned();
        assert_eq!(told.all()[1..], [Answer::Failed { reason }]);

        let told = ask(cx, request(true));
        click(cx, o.window, "dialog-discard");
        assert_eq!(count(cx), 1);
        assert_eq!(roots(cx, &o.shell), [other]);
        assert_eq!(open_files(cx, &o), ["x.rs"]);
        assert_eq!(told.all(), [Answer::Held(true), accepted()]);
        assert!(present(cx, o.window, "waiting-bar"));
    }

    #[gpui_kit::test]
    fn diff_compares_two_files(cx: &mut TestAppContext) {
        let o = one(cx);
        let [a, b] = ["a.rs", "b.rs"].map(|name| o.proj().join(name));
        let request = |a: &Path, b: &Path| OpenRequest {
            diff: true,
            ..files(&[a, b], false)
        };
        assert_eq!(ask(cx, request(&a, &b)).all(), [accepted()]);
        let CenterTab::Diff(id) = center(cx, &o) else {
            panic!("no comparison is shown")
        };
        cx.update(|cx| {
            let diffs = o.shell.read(cx).diffs.read(cx);
            let DiffKey::Texts {
                title, old, new, ..
            } = &diffs.tab(id).unwrap().key
            else {
                panic!("not a comparison")
            };
            assert_eq!(title, "a.rs \u{2194} b.rs");
            assert_eq!(old.as_deref(), Some("// one\n// two\n// three"));
            assert_eq!(new.as_deref(), Some("// b\n"));
        });
        std::fs::write(&b, [0]).unwrap();
        let reason = "b.rs is a binary file.".to_owned();
        assert_eq!(ask(cx, request(&a, &b)).all(), [Answer::Failed { reason }]);
    }

    // User Story 6.

    const DONE: Answer = Answer::Done(true);

    #[gpui_kit::test]
    fn a_waiting_command_returns_when_its_last_tab_closes(cx: &mut TestAppContext) {
        let o = one(cx);
        let [a, b] = ["a.rs", "b.rs"].map(|name| o.proj().join(name));
        let told = ask(cx, files(&[&a, &b], true));
        assert_eq!(told.all(), [accepted()]);
        assert!(told.open());
        assert_eq!(
            label(cx, o.window, "waiting-bar"),
            "A terminal is waiting for this tab"
        );
        // A tab that only moves is not closed.
        let tab = center(cx, &o);
        let shell = o.shell.clone();
        for _ in 0..2 {
            with(cx, o.window, |window, cx| {
                shell.update(cx, |s, cx| s.move_tab_to_other_group(tab, window, cx))
            });
            cx.run_until_parked();
        }
        assert_eq!(told.all(), [accepted()]);
        click(cx, o.window, "waiting-bar-close");
        assert_eq!(open_files(cx, &o), ["a.rs"]);
        assert_eq!(told.all(), [accepted()], "one is left");
        with(cx, o.window, |window, cx| {
            shell.update(cx, |s, cx| {
                let id = s.editors.read(cx).docs()[0].id;
                s.request_close(id, window, cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(told.all(), [accepted(), DONE]);
        assert!(!told.open());
    }

    #[gpui_kit::test]
    fn close_and_continue_saves_and_a_failed_save_keeps_the_tab(cx: &mut TestAppContext) {
        let o = one(cx);
        let message = o.proj().join(".git/COMMIT_EDITMSG");
        write(&o.proj(), ".git/COMMIT_EDITMSG", "\n# Please\n");
        let told = ask(cx, files(&[&message], true));
        assert_eq!(
            label(cx, o.window, "waiting-bar"),
            "git commit is waiting for this tab"
        );
        edit(cx, &o, "Add refunds");
        // A folder in its place cannot be written over.
        std::fs::remove_file(&message).unwrap();
        write(&message, "x", "");
        click(cx, o.window, "waiting-bar-close");
        assert_eq!(told.all(), [accepted()]);
        assert_eq!(open_files(cx, &o), ["COMMIT_EDITMSG"]);
        std::fs::remove_dir_all(&message).unwrap();
        click(cx, o.window, "waiting-bar-close");
        assert_eq!(told.all(), [accepted(), DONE]);
        assert_eq!(
            std::fs::read_to_string(&message).unwrap(),
            "Add refunds\n# Please\n"
        );
    }

    #[gpui_kit::test]
    fn closing_the_window_or_its_workspace_ends_the_wait(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        let told = ask(cx, files(&[&o1.proj().join("a.rs")], true));
        close(cx, o1.window.into());
        assert_eq!(told.all(), [accepted(), DONE]);

        let told = ask(cx, files(&[&o2.proj().join("c.rs")], true));
        let shell = o2.shell.clone();
        let other = o1.dir.path().to_path_buf();
        with(cx, o2.window, |window, cx| {
            shell.update(cx, |s, cx| s.open_path_or_notify(&other, window, cx))
        });
        cx.run_until_parked();
        assert_eq!(told.all(), [accepted(), DONE]);
    }

    #[gpui_kit::test]
    fn a_waited_comparison_ends_with_its_tab(cx: &mut TestAppContext) {
        let o = one(cx);
        let [a, b] = ["a.rs", "b.rs"].map(|name| o.proj().join(name));
        let told = ask(
            cx,
            OpenRequest {
                diff: true,
                ..files(&[&a, &b], true)
            },
        );
        assert_eq!(told.all(), [accepted()]);
        click(cx, o.window, "waiting-bar-close");
        assert_eq!(told.all(), [accepted(), DONE]);
    }

    #[gpui_kit::test]
    fn the_bar_goes_with_the_last_command_and_the_tab_stays(cx: &mut TestAppContext) {
        let o = one(cx);
        let a = o.proj().join("a.rs");
        let first = ask(cx, files(&[&a], true));
        let second = ask(cx, files(&[&a], true));
        first.gone(cx);
        assert!(present(cx, o.window, "waiting-bar"));
        second.gone(cx);
        assert!(!present(cx, o.window, "waiting-bar"));
        assert_eq!(open_files(cx, &o), ["a.rs"]);
        assert_eq!(second.all(), [accepted()]);
    }

    #[gpui_kit::test]
    fn quitting_ends_the_wait(cx: &mut TestAppContext) {
        let o = one(cx);
        let told = ask(cx, files(&[&o.proj().join("a.rs")], true));
        cx.update(windows::quit);
        cx.run_until_parked();
        click(cx, o.window, "dialog-confirm");
        assert_eq!(told.all(), [accepted(), DONE]);
        // One that comes now is for the next Coris.
        let late = ask(cx, OpenRequest::default());
        assert_eq!(late.all(), [Answer::Held(true)]);
    }

    #[test]
    fn git_is_named_for_its_own_files_only() {
        for (path, name) in [
            ("/p/.git/COMMIT_EDITMSG", Some("git commit")),
            ("/p/.git/worktrees/x/COMMIT_EDITMSG", Some("git commit")),
            ("/p/.git/MERGE_MSG", Some("git merge")),
            ("/p/.git/TAG_EDITMSG", Some("git tag")),
            ("/p/.git/rebase-merge/git-rebase-todo", Some("git rebase")),
            ("/p/.git/config", None),
            ("/p/COMMIT_EDITMSG", None),
        ] {
            assert_eq!(waiting_text(Some(Path::new(path))).0, name, "{path}");
        }
        assert_eq!(waiting_text(None).0, None);
    }

    // User Story 7.

    #[gpui_kit::test]
    fn a_command_in_a_terminal_acts_on_its_window(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        let dir = o1.dir.path().canonicalize().unwrap();
        for name in ["infra", "other", "last"] {
            std::fs::create_dir(dir.join(name)).unwrap();
        }
        // The window behind, for a file of the one in front too.
        let c = o2.proj().join("c.rs");
        ask(
            cx,
            OpenRequest {
                origin: from(&o1, false),
                ..files(&[&c], false)
            },
        );
        assert_eq!(open_files(cx, &o1), ["c.rs"]);
        assert_eq!(front(cx), Some(o1.window.into()));

        ask(cx, folders(&[&o2.proj()]));
        assert_eq!(front(cx), Some(o2.window.into()));
        let in_first = |name: &str, window| OpenRequest {
            window,
            origin: from(&o1, false),
            ..folders(&[&dir.join(name)])
        };
        ask(cx, in_first("infra", WindowChoice::Add));
        assert_eq!(roots(cx, &o1.shell), [o1.proj(), dir.join("infra")]);
        ask(cx, folders(&[&o2.proj()]));
        ask(cx, in_first("other", WindowChoice::Reuse));
        // Two folders made it Untitled: asked before it is replaced (`060`).
        click(cx, o1.window, "dialog-discard");
        assert_eq!(roots(cx, &o1.shell), [dir.join("other")]);
        assert_eq!(roots(cx, &o2.shell), [o2.proj()]);
        // A folder follows User Story 1 (US7.3).
        ask(cx, in_first("last", WindowChoice::Auto));
        assert_eq!(count(cx), 3);
    }

    #[gpui_kit::test]
    fn an_agents_file_opens_behind_what_the_user_does(cx: &mut TestAppContext) {
        let (o1, o2) = two(cx);
        ask(cx, folders(&[&o2.proj()]));
        let focused = |cx: &mut TestAppContext| {
            with(cx, o1.window, |window, cx| window.focused(cx).is_some())
        };
        let before = (center(cx, &o1), focused(cx));
        let told = ask(
            cx,
            OpenRequest {
                origin: from(&o1, true),
                ..file_at(&o1.proj().join("a.rs"), Some(2), None)
            },
        );
        assert_eq!(told.all(), [accepted()]);
        assert_eq!(open_files(cx, &o1), ["a.rs"]);
        assert_eq!((center(cx, &o1), focused(cx)), before);
        assert_eq!(front(cx), Some(o2.window.into()));
        // The line waits for the tab to be shown.
        let shell = o1.shell.clone();
        with(cx, o1.window, |window, cx| {
            shell.update(cx, |s, cx| {
                let id = s.editors.read(cx).docs()[0].id;
                s.select_doc(id, window, cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(cursor(cx, &o1), (2, 1));
    }
}
