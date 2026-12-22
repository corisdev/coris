//! Installing the `coris` command (`058` User Stories 2 to 4): the palette,
//! the macOS menu and Settings › General over
//! [`coris_workspace::command::link`]. The files are read off the UI thread;
//! the last answer is kept only to draw with, and a change looks again.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use coris_workspace::command::link::{Change, LinkProbe, LinkState, copy_of, path_line};
use coris_workspace::updates::Os;
use gpui_kit::{App, ClipboardItem, Global, SharedString, Task, Window};

use crate::dialog;
use crate::settings_view::short_path;
use crate::toast::{self, Toast};
use crate::windows::{AppState, Windows};

type Probe = Arc<dyn Fn() -> LinkProbe + Send + Sync>;

/// The link as it was last read.
#[derive(Clone, PartialEq)]
pub(crate) struct Link {
    pub state: LinkState,
    /// What the state is about.
    pub path: PathBuf,
}

#[derive(Default)]
pub(crate) struct CommandLink {
    /// `None` until the app has started; tests set their own.
    probe: Option<Probe>,
    link: Option<Link>,
    /// The link was checked for the notice of User Story 4.
    checked: bool,
}

impl Global for CommandLink {}

/// Looks at the link for the first time; may run the login shell.
pub(crate) fn start(cx: &mut App) {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let probe = move || LinkProbe::current(&home, coris_terminal::login_path());
    cx.default_global::<CommandLink>().probe = Some(Arc::new(probe));
    refresh(cx);
}

/// What was read last; `None` before the first answer.
pub(crate) fn link(cx: &App) -> Option<&Link> {
    cx.try_global::<CommandLink>()?.link.as_ref()
}

/// There is nothing to install.
pub(crate) fn is_installed(cx: &App) -> bool {
    link(cx).is_some_and(|l| matches!(l.state, LinkState::Installed | LinkState::ByInstaller))
}

pub(crate) fn can_uninstall(cx: &App) -> bool {
    link(cx).is_some_and(|l| l.state == LinkState::Installed)
}

/// Reads the link again and draws what changed.
pub(crate) fn refresh(cx: &mut App) {
    let Some(read) = read(cx) else {
        return;
    };
    cx.spawn(async move |cx| {
        let (probe, link) = read.await;
        cx.update(|cx| {
            tell_of_a_gone_copy(&probe, &link, cx);
            let known = cx.default_global::<CommandLink>();
            if known.link.as_ref() != Some(&link) {
                known.link = Some(link);
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

fn read(cx: &App) -> Option<Task<(LinkProbe, Link)>> {
    let probe = cx.try_global::<CommandLink>()?.probe.clone()?;
    Some(cx.background_executor().spawn(async move {
        let probe = probe();
        let (state, path) = probe.state();
        (probe, Link { state, path })
    }))
}

/// Once after the start, and once for each target (FR-015).
fn tell_of_a_gone_copy(probe: &LinkProbe, link: &Link, cx: &mut App) {
    // With no window yet, the next look tells.
    let Some((window, _)) = Windows::by_activity(cx).into_iter().next() else {
        return;
    };
    if std::mem::replace(&mut cx.default_global::<CommandLink>().checked, true) {
        return;
    }
    let LinkState::TargetGone(target) = &link.state else {
        return;
    };
    let target = target.to_string_lossy();
    let state = cx.global::<AppState>().state.clone();
    if probe.refusal().is_some() || state.command_link_notice().as_deref() == Some(&*target) {
        return;
    }
    // Kept for this run only when the database cannot be written.
    let _ = state.save_command_link_notice(&target);
    let toast = Toast::warning("The 'coris' command points to a copy that is gone.")
        .key("command-link")
        .wrap()
        .stay()
        .action("Reinstall", std::rc::Rc::new(install));
    window
        .update(cx, |_, window, cx| toast::show(toast, window, cx))
        .ok();
}

/// Installs the command: asks first where contracts/command-link.md says so.
pub(crate) fn install(window: &mut Window, cx: &mut App) {
    let Some(read) = read(cx) else {
        return;
    };
    window
        .spawn(cx, async move |cx| {
            let (probe, link) = read.await;
            cx.update(|window, cx| {
                // Refused: the attempt gives the reason.
                if probe.refusal().is_some() {
                    return change(None, window, cx);
                }
                match link.state {
                    LinkState::OtherCopy(target) => dialog::replace_command(
                        short_path(&link.path),
                        short_path(&copy_of(&target)),
                        short_path(&copy_of(&probe.exe)),
                        std::rc::Rc::new(move |_, window, cx| {
                            change(Some(target.clone()), window, cx)
                        }),
                        window,
                        cx,
                    ),
                    LinkState::NotInstalled | LinkState::TargetGone(_) if probe.os == Os::MacOs => {
                        dialog::install_command(
                            short_path(&link.path),
                            std::rc::Rc::new(|_, window, cx| change(None, window, cx)),
                            window,
                            cx,
                        )
                    }
                    _ => change(None, window, cx),
                }
            })
            .ok();
        })
        .detach();
}

/// Makes the link, over the copy at `replace` if the user agreed to that.
fn change(replace: Option<PathBuf>, window: &mut Window, cx: &mut App) {
    run(
        move |probe| probe.install(replace.as_deref()),
        |probe| {
            let line = path_line(&shell());
            if probe.on_path() {
                return Some(
                    Toast::done("Shell command 'coris' installed in PATH.")
                        .detail("Open a new terminal, then run coris . in any folder.")
                        .action("Copy \u{201c}coris .\u{201d}", copy("coris .")),
                );
            }
            Some(
                Toast::warning("Installed in ~/.local/bin, which is not in your PATH.")
                    .detail(where_to_add(&shell(), line))
                    .action("Copy line", copy(line))
                    .stay(),
            )
        },
        window,
        cx,
    );
}

pub(crate) fn uninstall(window: &mut Window, cx: &mut App) {
    run(
        |probe| probe.uninstall(),
        |_| Some(Toast::done("Shell command 'coris' uninstalled from PATH.")),
        window,
        cx,
    );
}

fn run(
    act: impl FnOnce(&LinkProbe) -> Result<Change, String> + Send + 'static,
    done: impl FnOnce(&LinkProbe) -> Option<Toast> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(probe) = cx
        .try_global::<CommandLink>()
        .and_then(|link| link.probe.clone())
    else {
        return;
    };
    let acted = cx.background_executor().spawn(async move {
        let probe = probe();
        let result = act(&probe);
        (probe, result)
    });
    window
        .spawn(cx, async move |cx| {
            let (probe, result) = acted.await;
            cx.update(|window, cx| {
                refresh(cx);
                let toast = match result {
                    Ok(Change::Done) => done(&probe),
                    // The user changed their mind at the password.
                    Ok(Change::Cancelled) => None,
                    Err(reason) => Some(Toast::error(reason)),
                };
                if let Some(toast) = toast {
                    toast::show(toast.key("command-link").wrap(), window, cx);
                }
            })
            .ok();
        })
        .detach();
}

fn copy(text: &'static str) -> toast::Handler {
    std::rc::Rc::new(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())))
}

fn shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// What to do with `line` in `shell`.
fn where_to_add(shell: &Path, line: &str) -> SharedString {
    match shell.file_name().and_then(|name| name.to_str()) {
        Some("bash") => format!("Add {line} to ~/.bashrc."),
        Some("zsh") => format!("Add {line} to ~/.zshrc."),
        Some("fish") => format!("Run {line} once."),
        _ => format!("Add {line} to your shell's start file."),
    }
    .into()
}

/// The row of Settings › General: its hint, and the state written beside the
/// button.
pub(crate) fn row_texts(link: &Link) -> (String, Option<&'static str>) {
    let place = short_path(&link.path);
    match &link.state {
        LinkState::Installed => (format!("Installed at {place}"), Some("Installed")),
        LinkState::ByInstaller => (format!("Installed by the installer \u{b7} {place}"), None),
        LinkState::NotInstalled => ("Open folders from a terminal with coris .".into(), None),
        LinkState::OtherCopy(target) => (
            format!(
                "Points to another copy \u{b7} {}",
                short_path(&copy_of(target))
            ),
            None,
        ),
        LinkState::TargetGone(target) => (
            format!(
                "Points to a copy that is gone \u{b7} {}",
                short_path(&copy_of(target))
            ),
            None,
        ),
        LinkState::SomethingElse => (format!("Something else is at {place}"), None),
    }
}

#[cfg(test)]
pub(crate) fn set_probe(probe: LinkProbe, cx: &mut App) {
    cx.set_global(CommandLink {
        probe: Some(Arc::new(move || probe.clone())),
        ..Default::default()
    });
    refresh(cx);
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use std::os::unix::fs::symlink;

    use gpui_kit::TestAppContext;

    use super::*;
    use crate::files::tests::{Opened, open_proj};
    use crate::git_panel::tests::{click, present, with};

    /// A computer in the test's folder: this copy is `Coris.app` or
    /// `coris.app` there, and the link goes in `bin`.
    pub(crate) fn computer(o: &Opened, os: Os) -> LinkProbe {
        let dir = o.dir.path().canonicalize().unwrap().join("computer");
        LinkProbe {
            os,
            exe: app(&dir, "this", os),
            source_build: false,
            place: dir.join("bin/coris"),
            script_link: dir.join("script/coris"),
            script_app: dir.join("script/coris.app"),
            path: vec![dir.join("bin")],
        }
    }

    /// Apart per system: `Coris.app` and `coris.app` are one folder on a
    /// case-insensitive disk, as macOS has by default.
    fn app(dir: &Path, name: &str, os: Os) -> PathBuf {
        let exe = match os {
            Os::MacOs => dir.join(name).join("macos/Coris.app/Contents/MacOS/coris"),
            _ => dir.join(name).join("linux/coris.app/bin/coris"),
        };
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "").unwrap();
        exe
    }

    pub(crate) fn point(probe: &LinkProbe, target: &Path) {
        std::fs::create_dir_all(probe.place.parent().unwrap()).unwrap();
        let _ = std::fs::remove_file(&probe.place);
        symlink(target, &probe.place).unwrap();
    }

    fn set(cx: &mut TestAppContext, probe: &LinkProbe) {
        cx.update(|cx| set_probe(probe.clone(), cx));
        cx.run_until_parked();
    }

    fn act(cx: &mut TestAppContext, o: &Opened, f: fn(&mut Window, &mut App)) {
        with(cx, o.window, f);
        cx.run_until_parked();
    }

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |window, cx| toast::texts(window, cx))
    }

    fn state(cx: &mut TestAppContext) -> LinkState {
        cx.run_until_parked();
        cx.update(|cx| link(cx).unwrap().state.clone())
    }

    const DONE: &str = "Shell command 'coris' installed in PATH.";

    #[gpui_kit::test]
    fn linux_installs_at_once_and_uninstalls(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let probe = computer(&o, Os::Linux);
        set(cx, &probe);
        // Nothing is offered at the first start (US2.8).
        assert!(toasts(cx, &o).is_empty());
        assert_eq!(state(cx), LinkState::NotInstalled);
        act(cx, &o, install);
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(std::fs::read_link(&probe.place).unwrap(), probe.exe);
        assert_eq!(toasts(cx, &o), [DONE]);
        assert_eq!(state(cx), LinkState::Installed);
        click(cx, o.window, "command-link-action");
        let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(copied.as_deref(), Some("coris ."));

        act(cx, &o, uninstall);
        assert!(std::fs::symlink_metadata(&probe.place).is_err());
        assert_eq!(state(cx), LinkState::NotInstalled);
    }

    #[gpui_kit::test]
    fn a_folder_that_is_not_on_path_is_a_warning(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let probe = LinkProbe {
            path: Vec::new(),
            ..computer(&o, Os::Linux)
        };
        set(cx, &probe);
        act(cx, &o, install);
        let shown = toasts(cx, &o);
        assert_eq!(
            shown,
            ["Installed in ~/.local/bin, which is not in your PATH."]
        );
        click(cx, o.window, "command-link-action");
        let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(copied.as_deref(), Some(path_line(&shell())));
    }

    #[test]
    fn the_line_goes_where_the_shell_reads_it() {
        for (shell, text) in [
            ("/bin/bash", "Add L to ~/.bashrc."),
            ("/bin/zsh", "Add L to ~/.zshrc."),
            ("/usr/bin/fish", "Run L once."),
            ("", "Add L to your shell's start file."),
        ] {
            assert_eq!(where_to_add(Path::new(shell), "L"), text);
        }
    }

    #[gpui_kit::test]
    fn macos_asks_first(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let probe = computer(&o, Os::MacOs);
        set(cx, &probe);
        act(cx, &o, install);
        click(cx, o.window, "dialog-cancel");
        assert_eq!(state(cx), LinkState::NotInstalled);
        assert!(toasts(cx, &o).is_empty());
        act(cx, &o, install);
        click(cx, o.window, "dialog-confirm");
        assert_eq!(state(cx), LinkState::Installed);
        assert_eq!(toasts(cx, &o), [DONE]);
    }

    #[gpui_kit::test]
    fn another_copy_is_replaced_only_when_the_user_says_so(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        for os in [Os::Linux, Os::MacOs] {
            let probe = computer(&o, os);
            let other = app(&o.dir.path().canonicalize().unwrap(), "other", os);
            point(&probe, &other);
            set(cx, &probe);
            act(cx, &o, install);
            click(cx, o.window, "dialog-cancel");
            assert_eq!(state(cx), LinkState::OtherCopy(other));
            act(cx, &o, install);
            // The one question: no second dialog on macOS.
            click(cx, o.window, "dialog-confirm");
            assert!(!present(cx, o.window, "dialog"));
            assert_eq!(state(cx), LinkState::Installed);
        }
    }

    #[gpui_kit::test]
    fn what_is_not_coris_is_left_alone(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let probe = computer(&o, Os::Linux);
        std::fs::create_dir_all(probe.place.parent().unwrap()).unwrap();
        std::fs::write(&probe.place, "mine").unwrap();
        set(cx, &probe);
        act(cx, &o, install);
        let text = format!(
            "{} is not a Coris command. Move it away and install again.",
            probe.place.display()
        );
        assert_eq!(toasts(cx, &o), [text]);
        assert_eq!(std::fs::read_to_string(&probe.place).unwrap(), "mine");
        // A copy that cannot be installed says so, and asks nothing.
        let probe = LinkProbe {
            source_build: true,
            ..computer(&o, Os::MacOs)
        };
        std::fs::remove_file(&probe.place).unwrap();
        set(cx, &probe);
        act(cx, &o, install);
        assert_eq!(
            toasts(cx, &o),
            ["This build of Coris cannot be installed as a command."]
        );
    }

    #[gpui_kit::test]
    fn a_gone_copy_is_told_once(cx: &mut TestAppContext) {
        const GONE: &str = "The 'coris' command points to a copy that is gone.";
        let o = open_proj(cx, |_| {});
        let probe = computer(&o, Os::Linux);
        let gone = |name: &str| o.dir.path().join(name).join("coris.app/bin/coris");
        point(&probe, &gone("a"));
        set(cx, &probe);
        assert_eq!(toasts(cx, &o), [GONE]);
        click(cx, o.window, "command-link-dismiss");
        // The next start.
        set(cx, &probe);
        assert!(toasts(cx, &o).is_empty());
        point(&probe, &gone("b"));
        set(cx, &probe);
        assert_eq!(toasts(cx, &o), [GONE]);
        click(cx, o.window, "command-link-action");
        assert_eq!(state(cx), LinkState::Installed);
        assert_eq!(toasts(cx, &o), [DONE]);
        click(cx, o.window, "command-link-dismiss");
        set(cx, &probe);
        assert!(toasts(cx, &o).is_empty(), "a link that works");
    }

    #[gpui_kit::test]
    fn the_palette_lists_the_one_that_applies(cx: &mut TestAppContext) {
        const INSTALL: &str = "Shell Command: Install 'coris' command in PATH";
        const UNINSTALL: &str = "Shell Command: Uninstall 'coris' command from PATH";
        let o = open_proj(cx, |_| {});
        let probe = computer(&o, Os::Linux);
        let rows = |cx: &mut TestAppContext| {
            crate::palette::tests::command_rows_for(cx, &o, "shell command")
        };
        set(cx, &probe);
        assert_eq!(rows(cx), [INSTALL]);
        // Changed outside, with the window still in front (FR-014).
        point(&probe, &probe.exe);
        assert_eq!(rows(cx), [UNINSTALL]);
        // The installer's is not Coris's to remove.
        std::fs::write(
            probe
                .exe
                .with_file_name(coris_workspace::updates::PACKAGE_MARKER),
            "",
        )
        .unwrap();
        set(cx, &probe);
        assert!(rows(cx).is_empty());
    }

    #[gpui_kit::test]
    fn the_menu_item_is_off_while_installed(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let probe = computer(&o, Os::MacOs);
        let disabled = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let state = o.shell.read(cx).menu_state(cx);
                let menus = crate::menus::build(coris_workspace::menu::Platform::Macos, &state, cx);
                let item = menus[0].items.iter().find_map(|item| match item {
                    gpui_kit::MenuItem::Action { name, disabled, .. }
                        if name.starts_with("Install Command Line Tool") =>
                    {
                        Some(*disabled)
                    }
                    _ => None,
                });
                item.unwrap()
            })
        };
        set(cx, &probe);
        assert!(!disabled(cx));
        point(&probe, &probe.exe);
        set(cx, &probe);
        assert!(disabled(cx));
        // The menu's item, with a window.
        std::fs::remove_file(&probe.place).unwrap();
        set(cx, &probe);
        with(cx, o.window, |window, cx| {
            window.dispatch_action(Box::new(crate::menus::InstallCommand), cx)
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "dialog"));
    }

    #[gpui_kit::test]
    fn the_menu_item_opens_a_window_when_there_is_none(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        set(cx, &computer(&o, Os::MacOs));
        with(cx, o.window, |window, _| window.remove_window());
        cx.run_until_parked();
        cx.update(|cx| cx.dispatch_action(&crate::menus::InstallCommand));
        cx.run_until_parked();
        let (window, _) = cx.update(|cx| Windows::by_activity(cx)).remove(0);
        assert!(present(cx, window.downcast().unwrap(), "dialog"));
    }
}
