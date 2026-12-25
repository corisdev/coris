use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use coris_workspace::command::{self, Start};
use coris_workspace::updates;

/// glibc's allocator keeps freed memory instead of returning it to the system.
#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

/// What this process is (`058` research R1).
#[derive(Debug, PartialEq, Eq)]
enum Role {
    /// `--update-helper <file>` (`045` contracts/update-helper.md).
    UpdateHelper(Option<OsString>),
    App(Start),
    /// `coris [options] [paths…]` in a terminal.
    Command,
}

/// The role by the arguments, `args[0]` being the name the program was
/// started with. `in_bundle` is macOS's alone: Finder, the Dock and `open`
/// start a bundle's program by its full path, with nothing after it.
fn role(args: &[OsString], in_bundle: bool) -> Role {
    let Some(first) = args.get(1) else {
        let by_path = args.first().is_some_and(|a| Path::new(a).is_absolute());
        return if in_bundle && by_path {
            Role::App(Start::Normal)
        } else {
            Role::Command
        };
    };
    match first.to_str() {
        Some("--update-helper") => Role::UpdateHelper(args.get(2).cloned()),
        Some(updates::AFTER_UPDATE_ARG) => Role::App(Start::AfterUpdate),
        Some(command::APP_ARG) => Role::App(Start::Normal),
        Some(command::APP_FOR_COMMAND_ARG) => Role::App(Start::ForCommand),
        _ => Role::Command,
    }
}

/// The program lies in a macOS bundle.
fn in_bundle() -> bool {
    cfg!(target_os = "macos")
        && std::env::current_exe().is_ok_and(|exe| {
            let inside = exe.parent().and_then(Path::parent);
            inside.is_some_and(|dir| dir.ends_with("Contents"))
        })
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    match role(&args, in_bundle()) {
        // Answered before any UI code.
        Role::UpdateHelper(pending) => {
            if let Some(pending) = pending {
                updates::run_helper(Path::new(&pending));
            }
            ExitCode::SUCCESS
        }
        Role::App(start) => app(start),
        Role::Command => run_command(args),
    }
}

#[cfg(unix)]
fn run_command(args: Vec<OsString>) -> ExitCode {
    let args = args.into_iter().skip(1).collect();
    match command::run(args, env!("CARGO_PKG_VERSION")) {
        command::Outcome::Exit(code) => code.into(),
        command::Outcome::BecomeApp(start) => app(start),
    }
}

/// Where nothing reaches a running Coris yet, a start is always the app:
/// `coris [folder | file.coris-workspace]`.
#[cfg(not(unix))]
fn run_command(args: Vec<OsString>) -> ExitCode {
    let first = args.into_iter().nth(1);
    if first.as_deref().is_some_and(|a| a == "--version") {
        println!("coris {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    updates::wait_for_swap(&updates::UpdateDir::new(&coris_workspace::user_data_dir()));
    coris_ui::run(coris_ui::Launch {
        path: first.map(Into::into),
        start: Start::Normal,
    });
    ExitCode::SUCCESS
}

/// The one Coris of this data folder; when another is, it comes forward
/// instead (`058` research R3).
fn app(start: Start) -> ExitCode {
    let data = coris_workspace::user_data_dir();
    // A start by the helper: the swap is done.
    if start != Start::AfterUpdate {
        updates::wait_for_swap(&updates::UpdateDir::new(&data));
    }
    #[cfg(unix)]
    let owner = {
        use command::channel::{self, Limits, Owner};
        // The one that holds it may be quitting.
        match Owner::take(&data, std::time::Duration::from_secs(5)) {
            Ok(Some(owner)) => Some(owner),
            Ok(None) => {
                // Started for a command: that command asks for itself.
                if start != Start::ForCommand {
                    let front = command::OpenRequest::default();
                    let _ = channel::send(&data, &front, Limits::default(), || {
                        Err("another Coris is quitting".into())
                    });
                }
                return ExitCode::SUCCESS;
            }
            Err(error) => {
                // Coris works; the command does not reach it.
                eprintln!("coris: {}: {error}", data.display());
                None
            }
        }
    };
    coris_ui::run(coris_ui::Launch {
        path: None,
        start,
        #[cfg(unix)]
        owner,
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_role_follows_the_arguments() {
        const APP: &str = "/Applications/Coris.app/Contents/MacOS/coris";
        for (args, in_bundle, expected) in [
            // Finder, the Dock and `open`.
            (vec![APP], true, Role::App(Start::Normal)),
            // `coris` and the Linux launcher.
            (vec!["coris"], true, Role::Command),
            (vec!["./coris"], true, Role::Command),
            (
                vec!["/home/a/.local/coris.app/bin/coris"],
                false,
                Role::Command,
            ),
            (vec![APP, "."], true, Role::Command),
            (vec!["coris", "--version"], false, Role::Command),
            (vec!["coris", "--app"], false, Role::App(Start::Normal)),
            (
                vec!["coris", "--app-for-command"],
                true,
                Role::App(Start::ForCommand),
            ),
            (
                vec!["coris", "--after-update"],
                false,
                Role::App(Start::AfterUpdate),
            ),
            (
                vec!["coris", "--update-helper", "/p"],
                false,
                Role::UpdateHelper(Some("/p".into())),
            ),
            (
                vec!["coris", "--update-helper"],
                false,
                Role::UpdateHelper(None),
            ),
            // Only as the first argument.
            (vec!["coris", ".", "--app"], false, Role::Command),
        ] {
            let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
            assert_eq!(role(&args, in_bundle), expected, "{args:?}");
        }
    }
}
