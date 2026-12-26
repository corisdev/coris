//! Screenshots of the real window, rendered off screen with Metal, to compare
//! with the design by eye (`docs/DESIGN-SYNC.md`):
//!
//! ```sh
//! cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> [files|search[=query]|replace=<find>:<text>|results=<query>|changes|graph|rebase=<summary>|chat[=review|model|mode|plus|folders|own|usage|more|queue|history|agents|long|mcp|mcp-add]|plan[=menu|tab|changes|answered|shown]|findings[=ticked|fixed|moved|again|none|many|stopped|failed|diff|review|narrow]|browser[=menu|narrow|starting|offer|choose|add|trust|untrusted|failed|stopped|ended|silent]|sessions[=picker|ask|read|rename|archive|paused|received|queue|kept|tasks|task|draft|narrow]|after-turn[=passed|running|menu|dialog|several|stopped|none]|pull[=popover|passed|comments|message|old|merged|left|closed|hint|signin|narrow|on|held|refused|went-off|ready|blocked|ask|now|now-failed|fix|narrow-ask]|diagrams[=mistakes|nested|tab|plan|preview]|new-session[=model|folders]|settings|agents|general[=user]|git[=user]|permissions|keymap|palette[=query]|quick-pick=<files|commands|recent>|welcome|dialog=<info|confirm|warning|destructive|typed|error|error-open|unsaved|permission|install-command|replace-command>|toasts|banners|timeline[=file]|terminal-find[=text]|tasks-running[=cards]|task-output[=none]|find=<file>:<text>|formatter=<ask|later|failed|on|off>:<file>|references[=word]|tests[=<file>[:card|menu|failed]]|theme-picker|appearance[=fonts|ui-font|code-font|chat-width|reduce-motion|list|missing|compact]][@<theme>]
//! ```
//!
//! `dialog=<name>` opens that dialog of `Dialogs.dc.html` over the window,
//! and `toasts` shows the three toasts of `Notifications.dc.html`, with the
//! design's sample content (`013`). `banners` ignores the folder: a 400 wide
//! column with a window, a region and a panel banner.
//!
//! `tasks-running` is `chat` with background tasks in every state and their
//! list, `tasks-running=cards` without the list and with the line of a turn
//! the agent began by itself (`073`). `task-output` opens the output of one
//! of them, `task-output=none` of one that does not share it.
//!
//! `@<theme>` after any view draws it with that colour theme (`016`), as in
//! `"chat=review@Just Black"`.
//!
//! `:compact` after a view without `=`, as in `files:compact` and
//! `chat:compact`, draws it with the compact density (`016`).
//!
//! `agents` shows Settings › Agents with a newer adapter to install (`061`).
//!
//! `welcome` ignores the folder: no workspace, with the sample rows of
//! `009` R9.
//!
//! `chat` and `new-session` run `coris-fake-agent` from the same target
//! directory, built first with
//!
//! ```sh
//! cargo build -p coris_agent --features test-support --bin coris-fake-agent
//! ```
//!
//! `chat=folders` is a session with an added folder and the list of them,
//! `chat=plus` one that is added after the turn with the "+" menu, and
//! `chat=own` a command that Coris has a control for (`085`).
//!
//! `plan` shows a plan waiting in the chat, as `PlanReview.dc.html` draws it
//! (`069`); `plan=menu` its ways to approve, `plan=tab` its tab with two
//! comments, `plan=changes` the second plan with what changed,
//! `plan=answered` plans after their answers, and `plan=shown` one the agent
//! did not ask about.
//!
//! `findings` shows the card of a code review, as `CodeReview.dc.html` draws
//! it (`087`), over a sample repository of its own instead of the folder:
//! `findings=ticked` two of them ticked, `=fixed` after a fix, `=moved` once
//! the code has changed, `=again` below an older card, `=none`, `=many`,
//! `=stopped` and `=failed` without a list, `=diff` beside the code,
//! `=review` the fix in Review, and `=narrow` in a narrow window.
//!
//! `browser` shows a turn that looked at the running app, with its pictures, as
//! `BrowserCheck.dc.html` draws it (`088`): `browser=menu`, `=narrow` and
//! `=starting` the chip of the app, `=offer`, `=choose`, `=add` and `=trust`
//! the way to a browser, and `=untrusted`, `=failed`, `=stopped`, `=ended` and
//! `=silent` what stands over the message box when it does not work.
//!
//! `sessions` shows two sessions whose agents write to each other, as
//! `SessionMessages.dc.html` draws them (`089`): `sessions` the steps,
//! `=picker` "Send to Session…", `=ask`, `=read`, `=rename`, `=archive` and
//! `=paused` the cards that ask, `=received`, `=queue` and `=kept` the other
//! session, `=tasks` and `=task` suggestions, `=draft` the draft of one, and
//! `=narrow` a card in a narrow window.
//!
//! `split` shows an agent that splits its work, as `SplitWork.dc.html` draws it
//! (`090`): `split` the card, `=edit` with a changed prompt, another agent and
//! a removed part, `=agents` the menu, `=problem` an agent that is missing,
//! `=running` and `=list` the parts at work, `=stopped` all of them stopped,
//! `=part` one of them, `=results`, `=early` and `=queue` what comes back,
//! `=denied` the step, `=archive` "Archive Parts…", `=lead` the question
//! before the session is archived, and `=narrow` the card in a narrow window.
//!
//! `pull` shows a session whose branch has a pull request, as
//! `PullRequest.dc.html` draws it (`074`): `pull` the chip, `=popover` and
//! `=passed` what it opens, `=comments` the list to pick from, `=message` a
//! failed check in the message box, `=old` a read that failed, `=merged`,
//! `=left` and `=closed` the bars, `=hint` and `=signin` what is missing,
//! `=narrow` the popover in a narrow window; `=on` both switches on, `=held`
//! what holds the merge, `=refused`, `=went-off`, `=ready` and `=blocked` the
//! other states of "Merge when ready", `=ask`, `=now`, `=now-failed` and
//! `=fix` the dialogs, `=narrow-ask` one in a narrow window.
//!
//! `diagrams` shows Mermaid diagrams in a message, as `Diagrams.dc.html`
//! draws them (`079`); `diagrams=mistakes` ones that cannot be drawn,
//! `diagrams=nested` in a list and a quote, `diagrams=tab` one in its tab,
//! `diagrams=plan` in a plan's tab, and `diagrams=preview` the preview of the
//! folder's `README.md`.
//!
//! `lsp=<file>` turns the folder's language servers on with
//! `coris-fake-lsp` serving `.rs` and `.toml` files, opens `<file>` with
//! an error and a warning, and shows PROBLEMS; `lsp-panel=<file>` also opens
//! the language servers panel, and `lsp-settings` shows
//! Settings › Language servers (`019`). Build the server first with
//!
//! ```sh
//! cargo build -p coris_lsp --features test-support --bin coris-fake-lsp
//! ```
//!
//! `code-edits=<bulb|menu|hover|docs|note|rename|refused|renamed|waiting|completion|places|hints>:<file>`
//! is `lsp` with a server that can change code, in a state of
//! `CodeEdits.dc.html` (`075`): an error on line 2, a name to change at
//! column 12 of line 3; the last three type at the end of line 4,
//! and `docs` is the hover of a name on line 11. `renamed`
//! writes the file: give it a copy.
//!
//! `formatter=<ask|later|failed|on|off>:<file>` saves `<file>` in a trusted
//! folder that brings a formatter, as `ProjectFormatter.dc.html` draws it
//! (`086`): the question, the one about a configuration that is not
//! Prettier's and came later, a save by the formatters found, and the row in
//! Settings with them on or off. It writes the file: give it a copy.
//!
//! `references=<word>` lists where the word stands in the folder in the
//! References tab and opens the first; without a word, the tab after Clear.
//!
//! `peek=[references:|unified:|split:]<word>` peeks from the last file with
//! the word at its declaration, or at every place; `unified` and `split`
//! from the first repository's unstaged changes, where the last file must
//! be (`078`). `calls=<word>` shows its callers, as a fake server finds them.
//!
//! `tests` is the Tests view (`077`). With a file it opens that and really
//! runs the tests of the folder, which must be one you trust; then `card`
//! rests the mouse on the first failure in the file, `menu` opens the menu of
//! its first mark, and `failed` filters the view.
//!
//! `lsp-offer=<file>` opens `<file>` in a folder that is on, with a fake
//! installer, and shows the offer to install its language server;
//! `lsp-installed` shows Settings › Language servers with the Installed
//! card listing two fake copies (`053`).

use std::path::Path;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::{AppContext as _, VisualTestAppContext, px, size};

use crate::appearance_view::Select;
use crate::icons::Codicon;
use crate::startup::{Boot, open_path};
use crate::widgets::Fonts;
use crate::{
    RightTab, Shell, apply_theme, assets, editing, git_panel, searching, terminals, theme,
};

/// User settings for the `lsp` views: `folder` on, the built-in servers
/// off and `coris-fake-lsp` declared for `.rs` and `.toml`, publishing an
/// error and a warning for the file named `file`.
fn lsp_settings(folder: &Path, view: &str, query: &str, user_dir: &Path, settings: &Path) {
    let program = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("coris-fake-lsp")))
        .filter(|p| p.exists())
        .expect("build coris-fake-lsp first (see the module docs)");
    let at = |line: u32, from: u32, to: u32| {
        serde_json::json!({ "start": { "line": line, "character": from },
                            "end": { "line": line, "character": to } })
    };
    let (state, file) = query.split_once(':').unwrap_or(("", query));
    let name = Path::new(file)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut script = serde_json::json!({
        "diagnostics": { name: [
            { "range": at(1, 4, 12), "severity": 1, "source": "rustc", "code": "E0308",
              "message": "mismatched types: expected `u32`, found `&str`" },
            { "range": at(3, 8, 14), "severity": 2, "source": "rustc",
              "message": "unused variable: `refund`" }
        ] }
    });
    if view == "calls" {
        script["capabilities"] =
            serde_json::json!({ "textDocumentSync": 2, "callHierarchyProvider": true });
        script["replies"] = calls_of(folder, query);
    }
    if view == "code-edits" {
        let uri = |path: &str| {
            let root = folder.canonicalize().expect("the folder exists");
            format!("file://{}", root.join(path).display())
        };
        let edit = |line, from, to, text: &str| serde_json::json!({ "range": at(line, from, to), "newText": text });
        let fix = |title: &str, kind: &str| {
            serde_json::json!({ "title": title, "kind": kind,
                                "edit": { "changes": { uri(file): [edit(0, 0, 0, "\n")] } } })
        };
        let mut inline = fix("Inline `order`", "refactor.inline");
        inline["disabled"] =
            serde_json::json!({ "reason": "`order` is used in more than one place" });
        let mut renamed =
            serde_json::json!({ "changes": { uri(file): [edit(2, 10, 22, "pay_back")] } });
        if state == "refused" {
            renamed = serde_json::json!({ "error": {
                "code": -32602, "message": "\u{201c}refund order\u{201d} is not a valid name" } });
        }
        script["capabilities"] = serde_json::json!({
            "textDocumentSync": 2, "hoverProvider": true,
            "codeActionProvider": true, "renameProvider": true,
            "documentFormattingProvider": true,
            "completionProvider": { "triggerCharacters": ["."] },
            "signatureHelpProvider": { "triggerCharacters": ["(", ","] }
        });
        let item = |label: &str, sort: &str, detail: &str, from: &str| {
            serde_json::json!({ "label": label, "kind": 3, "sortText": sort,
                "detail": detail, "labelDetails": { "description": from },
                "documentation": "Creates a refund for an order in the ledger.",
                "insertText": format!("{label}(${{1:amount}}, ${{2:reason}})"),
                "insertTextFormat": 2 })
        };
        let mut imported = item(
            "create_refund",
            "0",
            "fn(u32, Reason) -> Refund",
            "crate::ledger",
        );
        imported["additionalTextEdits"] =
            serde_json::json!([edit(0, 0, 0, "use crate::ledger::create_refund;\n")]);
        script["replies"] = serde_json::json!({
            "textDocument/codeAction": [
                fix("Import `crate::payments::RefundError`", "quickfix"),
                fix("Create enum `RefundError`", "quickfix"),
                fix("Extract into function", "refactor.extract"),
                inline,
                fix("Add `#[allow(unused)]`", "source"),
            ],
            "textDocument/rename": renamed,
            "textDocument/hover": { "contents": { "kind": "markdown", "value":
                "```rust\nfn refund_order(req: Req) -> Result<Refund, RefundError>\n```\n\nRefunds an order with `req`, in *cents*." } },
            "textDocument/completion": [
                imported,
                item("create_report", "1", "fn(u32, Reason) -> Report", ""),
                item("create_order", "2", "fn(u32, Reason) -> Order", ""),
            ],
            "textDocument/signatureHelp": { "signatures": [{
                "label": "create_refund(amount: u32, reason: Reason) -> Refund",
                "parameters": [
                    { "label": "amount: u32", "documentation": "In cents, at most the order's total." },
                    { "label": "reason: Reason" },
                ],
                "activeParameter": 0
            }] }
        });
        if state == "waiting" {
            script["hang"] = serde_json::json!(["textDocument/rename"]);
        }
    }
    let script_file = user_dir.join("lsp-script.json");
    std::fs::write(&script_file, script.to_string()).expect("the shot's server script");
    let value = serde_json::json!({ "lsp": {
        "servers": {
            "rust-analyzer": { "enabled": false },
            "taplo": { "enabled": false },
            "fake": { "command": program.display().to_string(),
                      "args": ["--script", script_file.display().to_string()],
                      "extensions": ["rs", "toml"] }
        }
    } });
    std::fs::write(settings, value.to_string()).expect("the shot's settings");
}

/// What a server answers about the callers of `name`: the functions around
/// the lines that have it.
fn calls_of(folder: &Path, name: &str) -> serde_json::Value {
    let item = |name: &str, path: &Path, line: u32, column: usize| {
        let range = serde_json::json!({
            "start": { "line": line, "character": column },
            "end": { "line": line, "character": column + name.len() } });
        serde_json::json!({ "name": name, "kind": 12, "range": range, "selectionRange": range,
            "uri": format!("file://{}", path.display()) })
    };
    let mut asked = serde_json::Value::Null;
    let mut callers: Vec<serde_json::Value> = Vec::new();
    for place in places_of(folder, name) {
        let (line, column) = (place.line - 1, place.column as usize - 1);
        if place.text.contains(&format!("fn {name}")) {
            asked = serde_json::json!([item(name, &place.path, line, column)]);
            continue;
        }
        let text = std::fs::read_to_string(&place.path).expect("the file can be read");
        let above = text
            .lines()
            .enumerate()
            .take(line as usize)
            .collect::<Vec<_>>();
        let around = above.into_iter().rev().find_map(|(n, text)| {
            let at = text.find("fn ")? + 3;
            Some((n as u32, at, text[at..].split('(').next()?))
        });
        let Some((n, at, caller)) = around else {
            continue;
        };
        let from = item(caller, &place.path, n, at);
        let range = item(name, &place.path, line, column)["range"].take();
        match callers.iter_mut().find(|c| c["from"] == from) {
            Some(call) => call["fromRanges"]
                .as_array_mut()
                .expect("a list")
                .push(range),
            None => callers.push(serde_json::json!({ "from": from, "fromRanges": [range] })),
        }
    }
    serde_json::json!({ "textDocument/prepareCallHierarchy": asked,
        "callHierarchy/incomingCalls": callers })
}

/// The states of `CodeEdits.dc.html` (`075`), at the error of the file.
fn code_edits(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    state: &str,
) {
    type Act<'a> = &'a dyn Fn(&mut Shell, &mut gpui_kit::Window, &mut gpui_kit::Context<Shell>);
    let act = |cx: &mut VisualTestAppContext, act: Act| {
        cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| act(shell, window, cx))
        })
        .expect("the window is open");
        for _ in 0..15 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
            cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
                .expect("the window is open");
        }
    };
    let text = |shell: &Shell, cx: &gpui_kit::App| {
        let id = shell.active_doc().expect("the file opened");
        let doc = shell.editors.read(cx).doc(id).expect("it is open");
        (id, doc.state.clone())
    };
    let rename = matches!(state, "rename" | "refused" | "renamed" | "waiting");
    act(cx, &|shell, window, cx| {
        let (_, state) = text(shell, cx);
        let (line, column) = if rename { (2, 12) } else { (1, 5) };
        state.update(cx, |state, cx| {
            state.set_cursor_position(
                gpui_kit::component::input::Position::new(line, column),
                window,
                cx,
            );
            state.focus(window, cx);
        });
    });
    match state {
        "menu" => act(cx, &|shell, window, cx| shell.quick_fix(None, window, cx)),
        "hover" => act(cx, &|shell, window, cx| {
            let (id, state) = text(shell, cx);
            let at = state.read(cx).cursor();
            shell.show_hover_card(id, at, window, cx);
        }),
        "docs" => act(cx, &|shell, window, cx| {
            let (id, state) = text(shell, cx);
            use gpui_kit::component::input::RopeExt as _;
            let at = state.read(cx).text().line_start_offset(10) + 4;
            shell.show_hover_card(id, at, window, cx);
        }),
        "note" => act(cx, &|shell, _, cx| {
            shell.note_at_cursor("No quick fixes here", cx)
        }),
        "completion" | "places" | "hints" => {
            act(cx, &|shell, window, cx| {
                let (_, state) = text(shell, cx);
                let end = gpui_kit::component::input::Position::new(3, 200);
                state.update(cx, |state, cx| state.set_cursor_position(end, window, cx));
            });
            let typed = if state == "hints" {
                " create_refund("
            } else {
                " create"
            };
            cx.simulate_input(window, typed);
            act(cx, &|_, _, cx| cx.notify());
            if state == "places" {
                cx.simulate_keystrokes(window, "enter");
                act(cx, &|_, _, cx| cx.notify());
            }
        }
        _ if rename => {
            act(cx, &|shell, window, cx| shell.rename_symbol(window, cx));
            if state != "rename" {
                let name = if state == "refused" {
                    "refund order"
                } else {
                    "pay_back"
                };
                cx.simulate_input(window, name);
                cx.simulate_keystrokes(window, "enter");
                act(cx, &|_, _, cx| cx.notify());
            }
        }
        _ => {}
    }
}

/// The Tests view after a run, with `<file>[:<state>]` in front (`077`).
fn tests_view(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    folder: &Path,
    query: &str,
) {
    use gpui_kit::test::TestWindowExt as _;
    let wait = |cx: &mut VisualTestAppContext, until: &dyn Fn(&Shell) -> bool| {
        for n in 0..1200 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
            cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
                .expect("the window is open");
            if n > 10 && cx.update(|cx| until(shell.read(cx))) {
                return;
            }
        }
    };
    let root = folder.canonicalize().expect("the folder exists");
    wait(cx, &|shell| shell.tests.folder(&root).is_some());
    let (file, state) = query.split_once(':').unwrap_or((query, ""));
    if file.is_empty() {
        return;
    }
    let path = root.join(file);
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.state.set_trusted(&root, true).expect("it is trusted");
            let all = coris_project::testing::Pick::Folder(root.as_path().into());
            shell.run_tests(vec![all], window, cx);
            shell.open_file(path, window, cx);
        })
    })
    .expect("the window is open");
    wait(cx, &|shell| {
        shell.tests.shown().next().is_some() && shell.tests.shown().all(|run| run.end.is_some())
    });
    let id = match state {
        "card" => "test-failure-",
        "menu" => "test-mark-",
        "failed" => "tests-filter",
        _ => return,
    };
    let at = cx
        .update_window(window, |_, window, cx| {
            window.draw(cx).clear(cx);
            let lines = 1..2000;
            let ids = std::iter::once(id.to_owned()).chain(lines.map(|n| format!("{id}{n}")));
            let found = ids.into_iter().find_map(|id| window.try_find(id));
            found.expect("it is on screen").bounds().center()
        })
        .expect("the window is open");
    let plain = gpui_kit::Modifiers::default();
    cx.simulate_mouse_move(window, at, None, plain);
    match state {
        "menu" => cx.simulate_mouse_down(window, at, gpui_kit::MouseButton::Right, plain),
        "failed" => cx.simulate_click(window, at, plain),
        _ => {}
    }
    wait(cx, &|_| true);
}

/// Copies of typescript and taplo in `data`, as Coris installs them.
fn fake_installed(data: &Path) {
    use coris_lsp::defs::Package;
    use coris_lsp::install::{Record, finish, staging_dir};
    for (package, version, bytes) in [
        (Package::TypeScript, "4.3.4", 38_000_000),
        (Package::Taplo, "0.10.0", 9_000_000),
    ] {
        let staging = staging_dir(data, package, version);
        std::fs::create_dir_all(&staging).expect("a staging folder");
        std::fs::write(staging.join("server"), vec![0u8; bytes]).expect("a fake server");
        let record = Record {
            package: package.name().into(),
            version: version.into(),
            ..Record::default()
        };
        finish(&staging, &record).expect("a fake install");
    }
}

/// Lists where the word `name` stands in the folder as its references, and
/// opens the first; without a name, the tab after Clear.
fn references(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    folder: &Path,
    name: &str,
) {
    use coris_project::references::{Asked, AskedKind};
    let clear = name.is_empty();
    let name = if clear { "refund" } else { name };
    let found = places_of(folder, name);
    let first = found.first().expect("the word is in the folder");
    let asked = Asked {
        kind: AskedKind::References,
        name: name.into(),
        path: first.path.clone(),
        line: first.line - 1,
        column: first.column - 1,
    };
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.lsp_show_locations(asked, found, crate::lsp::Show::List, window, cx);
            shell.references.update(cx, |r, cx| match clear {
                true => r.clear(cx),
                false => r.step(true, cx),
            });
        })
    })
    .expect("the window is open");
    cx.run_until_parked();
}

/// Peeks at `query`, a word after `references:`, `unified:` or `split:`,
/// from the last file that has it: at its first line with a declaration, or
/// at every place.
fn peek(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    folder: &Path,
    query: &str,
) {
    use coris_project::references::{Asked, AskedKind};
    let (from_what, name) = query.split_once(':').unwrap_or(("", query));
    let kind = match from_what {
        "references" => AskedKind::References,
        _ => AskedKind::Definitions,
    };
    let mut found = places_of(folder, name);
    let from = found.last().expect("the word is in the folder").clone();
    if kind == AskedKind::Definitions {
        found.retain(|l| l.text.contains(&format!("fn {name}")));
    }
    let asked = Asked {
        kind,
        name: name.into(),
        path: from.path.clone(),
        line: from.line - 1,
        column: from.column - 1,
    };
    let mode = match from_what {
        "unified" => Some(crate::diff_view::DiffMode::Unified),
        "split" => Some(crate::diff_view::DiffMode::Split),
        _ => None,
    };
    if let Some(mode) = mode {
        open_changes(cx, window, shell, mode);
        let root = folder.canonicalize().expect("the folder exists");
        let place = crate::diff_view::CodePlace {
            turn: None,
            path: from.path.strip_prefix(root).expect("in it").to_path_buf(),
            old_side: false,
            line: from.line,
            at: from.column as usize - 1,
            under: gpui_kit::Point::default(),
        };
        cx.update(|cx| {
            let crate::CenterTab::Diff(id) = shell.read(cx).center else {
                panic!("the diff is in front")
            };
            let diffs = shell.read(cx).diffs.clone();
            diffs.update(cx, |d, cx| d.set_place(id, place, cx));
        });
    } else {
        cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_location(&from.path, &from, window, cx);
            })
        })
        .expect("the window is open");
    }
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            let places = shell.lsp_places(found, cx);
            shell.open_peek_at_cursor(asked, places, window, cx);
        })
    })
    .expect("the window is open");
    for _ in 0..5 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
}

/// Opens the first repository's Changes as one diff, in `mode`.
fn open_changes(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    mode: crate::diff_view::DiffMode,
) {
    cx.update_window(window, |_, _, cx| {
        shell.update(cx, |shell, cx| {
            shell.diffs.update(cx, |d, cx| d.set_mode(mode, cx));
            shell.open_diff(
                git_panel::OpenDiff {
                    repo: 0,
                    path: None,
                    side: coris_git::DiffSide::Unstaged,
                },
                cx,
            );
        })
    })
    .expect("the window is open");
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
}

/// Where the word `name` stands in the files of `folder`.
fn places_of(folder: &Path, name: &str) -> Vec<coris_lsp::Location> {
    use coris_project::search::{Query, SearchOptions, search_folder};
    let root = folder.canonicalize().expect("the folder exists");
    let query = Query {
        text: name.into(),
        match_case: true,
        whole_word: true,
        regex: false,
    };
    let found = std::sync::Mutex::new(Vec::new());
    search_folder(
        &root,
        &query.matcher().expect("a word"),
        &SearchOptions::default(),
        &Default::default(),
        &Default::default(),
        &|file| {
            for m in file.matches {
                found.lock().unwrap().push(coris_lsp::Location {
                    path: root.join(&file.path),
                    range: 0..name.len(),
                    line: m.line + 1,
                    column: m.column + 1,
                    text: m.text,
                    read_only: false,
                });
            }
        },
    );
    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    found
}

/// Opens `folder` in a 1440×900 off-screen window, shows `view` in the right
/// sidebar and writes the frame to `out`. Must run on the main thread.
pub fn screenshot(folder: &Path, out: &Path, view: &str) {
    let (view, theme) = view
        .rsplit_once('@')
        .and_then(|(view, name)| {
            let theme = coris_settings::ColorTheme::ALL
                .into_iter()
                .find(|t| t.name() == name)?;
            Some((view, theme))
        })
        .unwrap_or((view, Default::default()));
    let (view, query) = view.split_once('=').unwrap_or((view, ""));
    let (view, compact) = match view.strip_suffix(":compact") {
        Some(view) => (view, true),
        None => (view, (view, query) == ("appearance", "compact")),
    };
    if view == "banners" {
        return banners(out);
    }
    let right = match view {
        "search" | "replace" => RightTab::Search,
        "changes" => RightTab::Changes,
        "tasks" => RightTab::Tasks,
        "tests" => RightTab::Tests,
        "timeline" => RightTab::Timeline,
        _ => RightTab::Files,
    };
    let mut cx = VisualTestAppContext::with_asset_source(
        gpui_kit::platform::current_platform(false),
        Arc::new(assets::Assets),
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        Fonts::install(cx);
        apply_theme(&Default::default(), cx);
        git_panel::init(cx);
        editing::init(cx);
        crate::agent_sessions::init(cx);
        crate::composer::init(cx);
        crate::review_card::init(cx);
        searching::init(cx);
        crate::terminal_find::init(cx);
        terminals::init(cx);
        crate::graph_view::init(cx);
        crate::split::init(cx);
        crate::settings_view::init(cx);
        crate::palette::init(cx);
        crate::theme_picker::init(cx);
        crate::init_shell_keys(cx);
        crate::menus::init(cx);
        crate::edit_commands::init(cx);
        crate::keymap_view::init(cx);
    });
    let sample = match view {
        "findings" => Some(findings_folder()),
        "browser" => Some(browser_folder()),
        "sessions" => Some(sessions_folder()),
        "pull" => Some(sessions_folder()),
        "split" => Some(split_folder()),
        "after-turn" => Some(after_turn_folder()),
        "brings" => Some(brings_folder(query)),
        _ => None,
    };
    let folder = sample.as_deref().unwrap_or(folder);
    let workspace = if view == "welcome" {
        coris_workspace::Workspace::default()
    } else {
        open_path(
            &folder.canonicalize().expect("the folder exists"),
            &std::env::temp_dir().join("coris-shot/workspaces"),
        )
        .expect("opens")
    };
    let user_dir = std::env::temp_dir().join("coris-shot");
    // The fake agent, for the agent views only.
    std::fs::create_dir_all(&user_dir).expect("the shot's user folder");
    let settings = user_dir.join("settings.json");
    if matches!(
        view,
        "chat"
            | "new-session"
            | "plan"
            | "findings"
            | "browser"
            | "sessions"
            | "split"
            | "after-turn"
            | "brings"
            | "pull"
            | "diagrams"
            | "tasks-running"
            | "task-output"
    ) {
        let fake = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.parent()?.join("coris-fake-agent")))
            .filter(|p| p.exists())
            .expect("build coris-fake-agent first (see the module docs)");
        let script = match view {
            "findings" => {
                let file = user_dir.join("findings.json");
                let script = findings_script(folder, query);
                script.to_file(&file).expect("the script is written");
                file.display().to_string()
            }
            "browser" => {
                let file = user_dir.join("browser.json");
                let script = browser_script(query);
                script.to_file(&file).expect("the script is written");
                file.display().to_string()
            }
            // Written once the other session has its id.
            "sessions" => sessions_file(&user_dir, "claude"),
            "split" => split_scripts(query, &user_dir),
            "after-turn" => {
                let file = user_dir.join("after-turn.json");
                let script = after_turn_script(folder, query);
                script.to_file(&file).expect("the script is written");
                file.display().to_string()
            }
            _ => "demo".to_owned(),
        };
        let servers = match (view, query) {
            ("browser", "offer" | "add") => serde_json::json!([]),
            ("browser", "failed") => {
                serde_json::json!([{ "name": "browser", "command": "no-such-npx" }])
            }
            ("browser", _) => serde_json::json!([
                { "name": "browser", "command": "/bin/sh", "args": ["--isolated"] },
                { "name": "issue-tracker", "command": "/bin/sh", "args": ["issue-tracker-mcp"] },
            ]),
            _ => serde_json::json!([]),
        };
        let agent = |name: &str, script: String| serde_json::json!({ "name": name, "acp": { "program": fake, "args": ["--script", script] } });
        let mut agents = serde_json::json!({ "fake": agent("Fake", script.clone()) });
        if view == "after-turn" {
            agents = serde_json::json!({ "fake": agent("Claude Code", script.clone()) });
        }
        if view == "brings" {
            agents = serde_json::json!({ "claude-code": agent("Claude Code", script.clone()) });
        }
        if view == "sessions" {
            agents = serde_json::json!({
                "fake": agent("Claude Code", script.clone()),
                "other": agent("Codex", sessions_file(&user_dir, "codex")),
            });
        }
        let mut sessions = serde_json::json!({});
        if view == "split" {
            agents = serde_json::json!({
                "fake": agent("Claude Code", script),
                "other": agent("Codex", sessions_file(&user_dir, "codex")),
                "local": { "name": "Local agent", "acp": { "program": "/no-such-agent" } },
            });
            let trees = folder.parent().expect("it has one").join("trees");
            sessions = serde_json::json!({ "worktree_location": trees });
        }
        std::fs::write(
            &settings,
            serde_json::json!({
                "agents": agents,
                "mcp": { "servers": servers },
                "sessions": sessions,
            })
            .to_string(),
        )
        .expect("the shot's settings");
    } else if matches!(
        view,
        "lsp" | "lsp-panel" | "lsp-settings" | "code-edits" | "calls"
    ) {
        lsp_settings(folder, view, query, &user_dir, &settings);
    } else {
        let _ = std::fs::remove_file(&settings);
    }
    // `keymap`: one changed binding that clashes, as the design shows (`017`).
    let keymap = user_dir.join("keymap.json");
    if view == "keymap" {
        let sidebar = if cfg!(target_os = "macos") {
            "cmd-b"
        } else {
            "ctrl-b"
        };
        std::fs::write(
            &keymap,
            format!(r#"[ {{ "keys": "{sidebar}", "action": "palette::OpenCommands" }} ]"#),
        )
        .expect("the shot's keymap");
    } else {
        let _ = std::fs::remove_file(&keymap);
    }
    let mut shell = None;
    let window = cx
        .open_offscreen_window(
            size(
                px(match (view, query) {
                    ("findings" | "browser" | "sessions" | "pull" | "split", "narrow")
                    | ("pull", "narrow-ask") => NARROW_WINDOW,
                    _ => theme::WINDOW_WIDTH,
                }),
                px(theme::WINDOW_HEIGHT),
            ),
            |window, cx| {
                let boot = Boot::for_test(workspace, &user_dir);
                if view == "agents" {
                    let state = r#"{ "checked_at": 1, "latest": "99.0.0" }"#;
                    for id in ["claude-code", "codex"] {
                        let _ = boot.state.save_adapter_state(id, state);
                    }
                    crate::adapter_updates::AdapterUpdates::install_global(
                        boot.state.clone(),
                        boot.agents_dir.clone(),
                        false,
                        cx,
                    );
                }
                let view = cx.new(|cx| Shell::new(boot, window, cx));
                shell = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .expect("an off-screen window");
    let shell = shell.expect("the window ran its builder");
    let mut appearance = coris_settings::AppearanceSettings {
        theme,
        ..Default::default()
    };
    if compact {
        appearance.density = coris_settings::Density::Compact;
    }
    match (view, query) {
        ("appearance", "missing") => appearance.code_font = Some("Berkeley Mono".into()),
        ("appearance", "compact") => {
            appearance.code_font_size = coris_settings::AppearanceSize::new(15);
        }
        _ => {}
    }
    cx.update(|cx| {
        shell.update(cx, |shell, _| shell.appearance = appearance.clone());
        apply_theme(&appearance, cx);
    });
    for _ in 0..20 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
    cx.update(|cx| shell.update(cx, |shell, cx| shell.select_right(right, cx)));
    // `timeline=<file>`: the history of that file of the folder (`034`).
    if view == "timeline" && !query.is_empty() {
        let file = folder.join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_file(file, window, cx))
        })
        .expect("the window is open");
        cx.update(|cx| shell.update(cx, |shell, cx| shell.select_right(right, cx)));
        for _ in 0..20 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    } else if !query.is_empty() {
        let search = cx.update(|cx| shell.read(cx).search.clone());
        let (query, with) = match view {
            "replace" => query.split_once(':').unwrap_or((query, "")),
            _ => (query, ""),
        };
        cx.update_window(window.into(), |_, window, cx| {
            search.update(cx, |search, cx| {
                search.set_query(query, window, cx);
                let replace = search.replace.clone();
                replace.update(cx, |i, cx| i.set_value(with.to_owned(), window, cx));
            })
        })
        .expect("the window is open");
    }
    if view == "settings" {
        cx.update(|cx| shell.update(cx, |shell, cx| shell.open_settings(cx)));
    }
    if view == "agents" {
        cx.update(|cx| shell.update(cx, |shell, cx| shell.open_agent_settings(cx)));
    }
    if view == "welcome" {
        cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                shell.welcome.sample = true;
                cx.notify();
            })
        });
    }
    // `appearance`, alone, scrolled to its end, with a menu open, or as the
    // settings make it.
    if view == "appearance" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::Appearance,
                    window,
                    cx,
                );
            })
        })
        .expect("the window is open");
        cx.run_until_parked();
        let menu = match query {
            "ui-font" => Some(Select::InterfaceFont),
            "code-font" | "list" => Some(Select::CodeFont),
            "chat-width" => Some(Select::ChatWidth),
            "reduce-motion" => Some(Select::ReduceMotion),
            _ => None,
        };
        // The chips are drawn first: a menu opens where its chip is.
        cx.update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            shell.update(cx, |shell, cx| {
                if let Some(menu) = menu {
                    shell.open_select(menu, window, cx);
                }
                if let ("list", Some((_, menu))) = (query, &shell.selects.open) {
                    let menu = menu.clone();
                    menu.update(cx, |menu, cx| menu.open_list(window, cx));
                }
            });
            if query == "fonts" {
                // To the end of the choices, over which the pointer is.
                let wheel = gpui_kit::ScrollEvent {
                    position: gpui_kit::point(px(700.), px(600.)),
                    delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-900.))),
                    ..Default::default()
                };
                window.dispatch_event(gpui_kit::PlatformInput::Scroll(wheel), cx);
            }
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `general` shows the first folder's scope: inherited values and the
    // locked user-only sections; `general=user` the user's own (`014`).
    if view == "general" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::General,
                    window,
                    cx,
                );
                let folder = shell.workspace.projects.first().map(|p| p.root.clone());
                if let (Some(root), false) = (folder, query == "user") {
                    shell.select_general_scope(
                        crate::general_view::GeneralScope::Folder(root),
                        window,
                        cx,
                    );
                }
            })
        })
        .expect("the window is open");
    }
    if view == "formatter" {
        use coris_project::formatter::{Answer, Formatter, find_all};
        let (state, file) = query.split_once(':').expect("a state and a file");
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let root = shell.workspace.projects[0].root.clone();
                shell.set_folder_trust(root.clone(), true, window, cx);
                let mut all = find_all(&root);
                if state == "later" {
                    all.retain(|c| c.formatter == Formatter::Prettier);
                }
                let on = |answer, c: &coris_project::formatter::Config| {
                    Some(Answer::agree(answer, c, &all))
                };
                let answer = match state {
                    "ask" => None,
                    "off" => Some(Answer::Off),
                    _ => all.iter().fold(None, on),
                };
                if let Some(json) = answer.and_then(|a| a.to_json()) {
                    let saved = shell.state.save_project_formatter(&root, &json);
                    saved.expect("the answer is saved");
                    shell.formatters_follow(window, cx);
                }
                if matches!(state, "on" | "off") {
                    shell.open_settings(cx);
                    let folder = crate::general_view::GeneralScope::Folder(root);
                    shell.select_general_scope(folder, window, cx);
                } else {
                    shell.open_file(root.join(file), window, cx);
                    shell.save(window, cx);
                }
            })
        })
        .expect("the window is open");
        // The formatter runs in real time.
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
        }
    }
    // `git` shows the first folder's scope, `git=user` the locked
    // per-repository groups (`026`).
    if view == "git" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let folder = shell.workspace.projects.first().map(|p| p.root.clone());
                let root = folder.filter(|_| query != "user");
                shell.open_git_settings(root, window, cx);
            })
        })
        .expect("the window is open");
    }
    // `mcp` shows Settings › MCP servers (`051`).
    if view == "mcp" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::McpServers,
                    window,
                    cx,
                );
            })
        })
        .expect("the window is open");
    }
    // `permissions` shows the user's scope (`015`).
    if view == "permissions" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::Permissions,
                    window,
                    cx,
                );
            })
        })
        .expect("the window is open");
    }
    if view == "keymap" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::Keymap,
                    window,
                    cx,
                );
                shell.start_recording("composer::NextMode", cx);
            })
        })
        .expect("the window is open");
    }
    // `palette=query` opens the quick pick on that query; `quick-pick=<mode>`
    // opens it in the Files, Commands or Recent mode (`008`).
    if view == "palette" || view == "quick-pick" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| match (view, query) {
                ("quick-pick", "commands") => shell.open_palette_commands(window, cx),
                ("quick-pick", "recent") => shell.open_palette_recent(window, cx),
                ("quick-pick", _) => shell.open_palette_files(window, cx),
                _ => {
                    shell.toggle_palette(window, cx);
                    if let Some(palette) = shell.palette.clone() {
                        palette.update(cx, |p, cx| p.set_query(query, window, cx));
                    }
                }
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `results=<query>`: a search in a tab, with context lines (`080`).
    if view == "results" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.new_search_editor(window, cx);
                if let Some((_, tab)) = shell.results_tabs.last() {
                    tab.clone()
                        .update(cx, |tab, cx| tab.show(query, window, cx));
                }
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `theme-picker`: the picker of colour themes (`016`).
    if view == "theme-picker" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_theme_picker(window, cx))
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `find=<file>:<text>`: the file with its find bar, Replace shown.
    if view == "find" {
        let (file, text) = query.split_once(':').unwrap_or((query, ""));
        let path = folder.join(file);
        let wait = |cx: &mut VisualTestAppContext| {
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
        };
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_file_preview(path, window, cx))
        })
        .expect("the window is open");
        wait(&mut cx);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                if let Some(id) = shell.active_doc() {
                    shell
                        .editors
                        .update(cx, |e, cx| e.open_find(id, true, window, cx));
                }
            })
        })
        .expect("the window is open");
        cx.simulate_input(window.into(), text);
        wait(&mut cx);
    }
    if view == "tests" {
        tests_view(&mut cx, window.into(), &shell, folder, query);
    }
    // `terminal-find=<text>`: two terminals side by side, the text searched in the
    // right one (`071`).
    if view == "terminal-find" {
        let wait = |cx: &mut VisualTestAppContext| {
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
        };
        let act = |cx: &mut VisualTestAppContext,
                   act: fn(&mut Shell, &mut gpui_kit::Window, &mut gpui_kit::Context<Shell>)| {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| act(shell, window, cx))
            })
            .expect("the window is open");
            wait(cx);
        };
        act(&mut cx, |shell, window, cx| shell.show_terminal(window, cx));
        act(&mut cx, |shell, window, cx| {
            shell.split_terminal(window, cx)
        });
        act(&mut cx, |shell, window, cx| {
            if let Some(tab) = shell.terminals.active_tab() {
                let pane = tab.pane.clone();
                pane.read(cx).terminal.run("ls -la");
                pane.update(cx, |pane, cx| pane.open_find(window, cx));
            }
        });
        cx.simulate_input(window.into(), query);
        wait(&mut cx);
    }
    if view == "graph" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_graph(window, cx))
        })
        .expect("the window is open");
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
        // `graph=filter` opens the Branches list.
        if query == "filter" {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    shell.graph.update(cx, |graph, cx| {
                        graph.menu = Some(crate::graph_view::GraphMenu::Filter);
                        cx.notify();
                    })
                })
            });
        }
        // `graph=N` opens the details of the Nth commit.
        if let Ok(at) = query.parse::<usize>() {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    let id = shell
                        .graph
                        .read(cx)
                        .rows
                        .get(at)
                        .map(|r| r.commit.id.clone());
                    shell.graph_select(id, cx);
                })
            });
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `rebase=<summary>` opens Interactive Rebase onto that commit.
    if view == "rebase" {
        let wait = |cx: &mut VisualTestAppContext| {
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
        };
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_graph(window, cx))
        })
        .expect("the window is open");
        wait(&mut cx);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let onto = shell
                    .graph
                    .read(cx)
                    .rows
                    .iter()
                    .find(|r| r.commit.summary == query)
                    .map(|r| r.commit.id.clone());
                if let Some(onto) = onto {
                    shell.open_rebase(0, onto, window, cx);
                }
            })
        })
        .expect("the window is open");
        wait(&mut cx);
    }
    // `open=<path>` opens a file of the folder as the Explorer does (a
    // Markdown file rendered); `tabmenu=<path>` also opens its tab's menu.
    if view == "tabmenu" {
        let path = folder.join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_file(path, window, cx);
                let id = shell.active_doc().expect("the file opened");
                shell.open_tab_menu(
                    crate::CenterTab::File(id),
                    gpui_kit::point(gpui_kit::px(420.), gpui_kit::px(80.)),
                    cx,
                );
            })
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `editormenu=<path>` opens a file with the context menu of its text.
    if view == "editormenu" {
        let path = folder.join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_file(path, window, cx);
            })
        })
        .expect("the window is open");
        // The keys shown are those of the text once it is drawn.
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let id = shell.active_doc().expect("the file opened");
                let at = gpui_kit::point(gpui_kit::px(420.), gpui_kit::px(180.));
                shell.open_editor_menu(id, at, window, cx);
            })
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `groups=<a>,<b>` opens both files and splits the second to the right
    // (`011` US4).
    if view == "groups" {
        let paths: Vec<_> = query.split(',').map(|p| folder.join(p)).collect();
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                for path in paths {
                    shell.open_file(path, window, cx);
                }
                if let Some(id) = shell.active_doc() {
                    shell.split_tab(
                        crate::CenterTab::File(id),
                        coris_workspace::groups::Side::Right,
                        window,
                        cx,
                    );
                }
            })
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `blame=<path>` opens a file with the blame gutter on; `blame=card:<path>`
    // also opens a commit card.
    if view == "blame" {
        let path = folder.join(query.trim_start_matches("card:"));
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_file(path, window, cx);
                shell.blame.gutter = true;
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
            cx.update_window(window.into(), |_, _, cx| {
                shell.update(cx, |shell, cx| shell.blame_active(true, cx))
            })
            .expect("the window is open");
        }
        // The caret on line 13, and the card of line 16 open.
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                if let Some(id) = shell.active_doc() {
                    let state = shell.editors.read(cx).doc(id).map(|d| d.state.clone());
                    if let Some(state) = state {
                        state.update(cx, |s, cx| {
                            s.set_cursor_position(
                                gpui_kit::component::input::Position::new(12, 0),
                                window,
                                cx,
                            )
                        });
                    }
                    if query.contains("card") {
                        shell.blame.card = Some(crate::blame_view::Card {
                            doc: id,
                            line: 15,
                            at: gpui_kit::point(gpui_kit::px(330.), gpui_kit::px(440.)),
                        });
                    }
                }
            })
        })
        .expect("the window is open");
        for _ in 0..3 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if matches!(
        view,
        "lsp" | "lsp-panel" | "lsp-settings" | "code-edits" | "calls"
    ) {
        let (state, file) = query.split_once(':').unwrap_or(("", query));
        // The registry finds a file's folder by its real path.
        let mut path = folder.canonicalize().expect("the folder exists").join(file);
        let mut declared = match view {
            "calls" => places_of(folder, query),
            _ => Vec::new(),
        };
        declared.retain(|l| l.text.contains(&format!("fn {query}")));
        if let Some(function) = declared.first() {
            path = function.path.clone();
        }
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let root = shell.workspace.projects.first().map(|p| p.root.clone());
                if let Some(root) = root {
                    shell.trust_with_lsp(&root, cx);
                }
                // The fake needs no login environment: start at once.
                shell.set_lsp_launcher(coris_lsp::Launcher::Process, cx);
                if view == "lsp-settings" {
                    shell.open_lsp_settings(cx);
                } else {
                    shell.open_file(path, window, cx);
                    if view != "calls" {
                        shell.show_problems(cx);
                    }
                }
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
        if let Some(function) = declared.first() {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    use coris_project::references::AskedKind;
                    shell.open_location(&function.path, function, window, cx);
                    shell.lsp_go_to(AskedKind::Callers, crate::lsp::Show::List, window, cx);
                })
            })
            .expect("the window is open");
            for _ in 0..10 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
        }
        if view == "code-edits" {
            code_edits(&mut cx, window.into(), &shell, state);
        }
        if view == "lsp-panel" {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    // As the design draws it.
                    let folders = shell.workspace.projects.iter();
                    shell.lsp_expanded = folders.map(|p| p.root.clone()).collect();
                    shell.toggle_lsp_panel(window, cx)
                })
            })
            .expect("the window is open");
            cx.run_until_parked();
        }
    }
    if view == "references" {
        references(&mut cx, window.into(), &shell, folder, query);
    }
    if view == "peek" {
        peek(&mut cx, window.into(), &shell, folder, query);
    }
    if matches!(view, "lsp-offer" | "lsp-installed") {
        let data = user_dir.join("lsp-data");
        let _ = std::fs::remove_dir_all(&data);
        if view == "lsp-installed" {
            fake_installed(&data);
        }
        let path = folder
            .canonicalize()
            .expect("the folder exists")
            .join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let root = shell.workspace.projects.first().map(|p| p.root.clone());
                if let Some(root) = root {
                    shell.trust_with_lsp(&root, cx);
                }
                let source =
                    coris_lsp::installer::InstallSource::Fake(Arc::new(|_, _| Ok("1.0.0".into())));
                let script = coris_lsp::testing::Script::default();
                shell.set_lsp_installer(data, source, script, window, cx);
                if view == "lsp-installed" {
                    shell.open_lsp_settings(cx);
                } else {
                    shell.open_file(path, window, cx);
                }
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if view == "open" {
        let path = folder.join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_file_preview(path, window, cx))
        })
        .expect("the window is open");
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `changes=split` (or `changes=unified`) opens the first repository's
    // Changes as one diff, in that mode.
    if view == "changes" && matches!(query, "split" | "unified") {
        let mode = if query == "split" {
            crate::diff_view::DiffMode::Split
        } else {
            crate::diff_view::DiffMode::Unified
        };
        open_changes(&mut cx, window.into(), &shell, mode);
    }
    if view == "terminal" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_terminal(window, cx))
        })
        .expect("the window is open");
        let pane = cx.update(|cx| {
            shell
                .read(cx)
                .terminals
                .active_tab()
                .map(|t| t.pane.clone())
        });
        if let Some(pane) = pane {
            let cmd = if query.is_empty() {
                "ls -la; echo; printf '\\033[31mred\\033[32m green\\033[34m blue\\033[0m\\n'\r"
            } else {
                query
            };
            cx.update(|cx| pane.update(cx, |p, _| p.terminal.text(cmd)));
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if view == "new-session" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_new_session(window, cx))
        })
        .expect("the window is open");
        // `new-session=model`: the fake agent's model menu. The folder is
        // trusted only once that agent is picked, so no other one starts.
        if matches!(query, "model" | "folders") {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    let draft = shell.draft.clone().expect("a draft");
                    draft.update(cx, |d, cx| d.pick_agent("fake", cx));
                    let root = shell.workspace.projects[0].root.clone();
                    shell.state.set_trusted(&root, true).expect("it is trusted");
                    draft.update(cx, |_, cx| cx.notify());
                })
            });
            let mut waited = 0;
            while !cx.update(|cx| shell.read(cx).has_models(cx)) && waited < 100 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                waited += 1;
            }
            let web = (query == "folders").then(|| added_folder(&shell, &mut cx));
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| match &web {
                    Some(web) => {
                        shell.add_draft_folder(web, window, cx);
                        shell.open_folders(window, cx);
                    }
                    None => shell.choose_model(window, cx),
                })
            })
            .expect("the window is open");
        }
    }
    // `chat` stops at the demo's edit permission; `chat=review` allows each
    // request and opens the turn's review.
    if matches!(view, "chat" | "tasks-running" | "task-output") {
        let folder = folder.canonicalize().expect("the folder exists");
        let web = matches!(query, "folders" | "plus").then(|| added_folder(&shell, &mut cx));
        if query == "plus" {
            // Trusted, so the turn waits for a permission.
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    let root = shell.workspace.projects[0].root.clone();
                    shell.state.set_trusted(&root, true).expect("it is trusted");
                    shell.refresh_policies(cx);
                })
            });
        }
        let started_with: Vec<_> = web.iter().filter(|_| query == "folders").cloned().collect();
        let id = cx
            .update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    let composer = shell.new_composer("Fake", window, cx);
                    let start = crate::agent_sessions::StartSession {
                        agent_id: "fake".into(),
                        folder: folder.clone(),
                        workdir: coris_agent::SessionWorkdir::Project(folder),
                        run_mode: coris_agent::RunMode::Chat,
                        task: "Tidy up the README".into(),
                        attachments: Vec::new(),
                        setup: None,
                        attempt: None,
                        choices: Vec::new(),
                        folders: started_with,
                        part: None,
                    };
                    shell
                        .agents
                        .update(cx, |a, cx| a.start(start, composer, cx))
                })
            })
            .expect("the window is open")
            .expect("the fake agent starts");
        let agents = cx.update(|cx| shell.read(cx).agents.clone());
        let pending = |cx: &mut VisualTestAppContext| {
            cx.update(|cx| {
                agents.read(cx).session(&id).and_then(|s| {
                    let p = s.conversation.oldest_pending()?;
                    Some((p.id, p.options.first()?.id.clone()))
                })
            })
        };
        let mut waited = 0;
        while pending(&mut cx).is_none() && waited < 100 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            waited += 1;
        }
        // `chat=model`, `chat=mode` and `chat=context` open that popup; the
        // context shown is the agent fixture's, as the demo reports none.
        // `chat=history` opens the session history.
        let popup = match query {
            "model" => Some(crate::composer::ComposerMenu::Model),
            "mode" => Some(crate::composer::ComposerMenu::Mode),
            "plus" => Some(crate::composer::ComposerMenu::Plus),
            "folders" => Some(crate::composer::ComposerMenu::Folders),
            "context" => Some(crate::composer::ComposerMenu::Context),
            "more" => Some(crate::composer::ComposerMenu::Session),
            "subagents" => Some(crate::composer::ComposerMenu::AgentMap),
            _ if view == "tasks-running" && query != "cards" => {
                Some(crate::composer::ComposerMenu::Tasks)
            }
            _ => None,
        };
        if query == "plus" || query == "own" {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| match &web {
                    Some(web) => shell.add_session_folder(&id, web, window, cx),
                    None => {
                        let session = shell.agents.read(cx).session(&id).expect("a session");
                        let composer = session.composer.clone();
                        composer.update(cx, |c, cx| c.set_value("/logout", window, cx));
                        shell.send_from(&composer, window, cx);
                    }
                })
            })
            .expect("the window is open");
            // The driver answers on its own thread.
            std::thread::sleep(std::time::Duration::from_millis(300));
            cx.run_until_parked();
        }
        // `chat=subagents` adds two sub-agents and opens the Agent map;
        // `chat=subagent` opens the running one's transcript (`049`).
        if query.starts_with("subagent") {
            use coris_agent::{
                SubagentPatch, SubagentState, ToolCallFields, ToolKind, ToolStatus, Update,
            };
            let child = |id: &str, task: &str, state| {
                Update::Subagent(Box::new(SubagentPatch {
                    id: id.into(),
                    task: Some(task.into()),
                    kind: Some("Explore".into()),
                    state: Some(state),
                    cancel: Some(true),
                    ..SubagentPatch::default()
                }))
            };
            let mut updates = vec![
                child(
                    "c1",
                    "Find every caller of create_refund",
                    SubagentState::Running,
                ),
                Update::SubagentPrompt {
                    id: "c1".into(),
                    text: "Find every place that calls create_refund or builds a Refund. \
                           List file, line and what it passes."
                        .into(),
                },
            ];
            for (n, (kind, title, done)) in [
                (ToolKind::Search, "Grep create_refund", true),
                (ToolKind::Read, "Read src/routes/orders.rs", true),
                (ToolKind::Read, "Read src/payments/provider.rs", true),
                (ToolKind::Read, "Read src/payments/refund.rs", true),
                (ToolKind::Read, "Read src/jobs/settle.rs", false),
            ]
            .into_iter()
            .enumerate()
            {
                updates.push(Update::ToolCall(ToolCallFields {
                    id: format!("s{n}"),
                    kind: Some(kind),
                    title: Some(title.into()),
                    status: Some(if done {
                        ToolStatus::Completed
                    } else {
                        ToolStatus::Running
                    }),
                    parent: Some("c1".into()),
                    ..ToolCallFields::default()
                }));
            }
            updates.push(child(
                "c2",
                "List tests that touch orders",
                SubagentState::Running,
            ));
            updates.push(Update::SubagentReturned {
                id: "c2".into(),
                text: "3 test files cover orders. None covers partial refunds.".into(),
            });
            updates.push(child(
                "c2",
                "List tests that touch orders",
                SubagentState::Done,
            ));
            cx.update(|cx| {
                agents.update(cx, |a, cx| {
                    if let Some(s) = a.session_mut(&id) {
                        for update in updates {
                            s.conversation.apply(update);
                        }
                        s.list.reset(s.conversation.entries().len() + 1);
                    }
                    if query == "subagent" {
                        a.open_subagent(&id, "c1", cx);
                    }
                })
            });
        }
        // `tasks-running`: cards in every state, the list and the chip
        // (`073`, `BackgroundTasks.dc.html` cards 1, 2 and 6).
        if matches!(view, "tasks-running" | "task-output") {
            use coris_agent::{
                BackgroundTask, StoppedBy, TaskChange, TaskId, TaskKind, TaskOutput, TaskState,
                ToolCallFields, ToolKind, ToolStatus, Update,
            };
            let now = coris_agent::now_millis();
            let samples = [
                ("Watch the deploy log", TaskState::Running, 676, ""),
                (
                    "pnpm dev",
                    TaskState::Running,
                    252,
                    "ready on http://localhost:5173\npage reload src/cart.tsx\n",
                ),
                ("cargo test --workspace", TaskState::Finished, 363, ""),
                ("pnpm e2e", TaskState::Failed, 48, ""),
                ("pnpm lint", TaskState::Ended, 12, "No problems found.\n"),
                (
                    "pnpm storybook",
                    TaskState::Stopped(StoppedBy::CorisClosed),
                    7_800,
                    "",
                ),
                ("pnpm preview", TaskState::NotKnown, 90, ""),
            ];
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    let Some(s) = a.session_mut(&id) else { return };
                    for (n, (name, state, secs, text)) in samples.into_iter().enumerate() {
                        let monitor = n == 0;
                        let call = format!("t{n}");
                        if !monitor {
                            s.conversation.apply(Update::ToolCall(ToolCallFields {
                                id: call.clone(),
                                kind: Some(ToolKind::Run),
                                title: Some(name.into()),
                                status: Some(ToolStatus::Completed),
                                ..ToolCallFields::default()
                            }));
                        }
                        let started_at = now - secs * 1000;
                        let mut output = TaskOutput::default();
                        if !text.is_empty() {
                            output.push(text.as_bytes());
                        }
                        s.tasks.apply(TaskChange::Started(BackgroundTask {
                            id: TaskId(call.clone()),
                            owner: None,
                            name: name.into(),
                            kind: if monitor {
                                TaskKind::Monitor
                            } else {
                                TaskKind::Command
                            },
                            call: (!monitor).then_some(call),
                            can_stop: !monitor,
                            state,
                            started_at,
                            ended_at: (!state.is_running()).then_some(now),
                            reason: (state == TaskState::Failed).then(|| "exit code 1".into()),
                            stop_failed: false,
                            output,
                        }));
                    }
                    // The turn the agent begins by itself (card 4).
                    if query == "cards" {
                        s.conversation.apply(Update::SelfStarted { reason: None });
                        s.conversation.apply(Update::AgentChunk {
                            text: "The end-to-end run failed. I will look at its log.".into(),
                            message_id: None,
                        });
                    }
                    s.list.reset(s.conversation.entries().len() + 1);
                })
            });
        }
        // `task-output`: what `pnpm dev` wrote (card 3); `task-output=none`
        // a task whose output is not shared.
        if view == "task-output" {
            let task = coris_agent::TaskId(if query == "none" { "t2" } else { "t1" }.into());
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |s, cx| s.open_task_output(&id, &task, window, cx))
            })
            .expect("the window is open");
        }
        // `chat=queue` queues two messages and fills the context to 90%.
        if query == "queue" {
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id) {
                        for text in ["Also update the changelog", "Then run the tests"] {
                            s.info.queue.push(
                                coris_agent::OutgoingMessage {
                                    text: text.into(),
                                    ..Default::default()
                                },
                                coris_agent::QueueKind::AfterTurn,
                            );
                        }
                        s.info.usage.context = Some((180_000, 200_000));
                    }
                })
            });
        }
        if query == "context" {
            let report = coris_agent::context_report(include_str!(
                "../../coris_agent/tests/fixtures/context.md"
            ))
            .ok();
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id) {
                        s.info.usage.context = Some((48_200, 200_000));
                        s.context = Some(crate::agent_sessions::ContextState {
                            open: vec![crate::agent_sessions::ContextGroup::Mcp],
                            loading: false,
                            busy: false,
                            result: report.map(crate::agent_sessions::ContextResult::Report),
                            at: Some(0),
                        });
                    }
                })
            });
        }
        // `chat=mcp` opens the `/mcp` popover over servers as Claude Code
        // reports them, `chat=mcp-add` its Add server form (`052`;
        // `McpComposer.dc.html` @ `7c0beff`).
        if query == "mcp" || query == "mcp-add" {
            let init = coris_agent::mcp::session::parse_init(&serde_json::json!({
                "type": "system",
                "subtype": "init",
                "mcp_servers": [
                    { "name": "github", "status": "connected", "source": "project" },
                    { "name": "linear", "status": "needs-auth", "source": "project" },
                    { "name": "postgres", "status": "failed", "source": "project" },
                    { "name": "claude.ai Claude Docs", "status": "connected", "source": "claudeai" },
                ],
                "tools": [
                    "mcp__github__create_issue", "mcp__github__list_pulls",
                    "mcp__claude_ai_Claude_Docs__read",
                ],
            }))
            .expect("an init");
            cx.update_window(window.into(), |_, window, cx| {
                agents.update(cx, |a, cx| {
                    if let Some(s) = a.session_mut(&id) {
                        s.info.commands.push(coris_agent::SlashCommand {
                            name: "mcp".into(),
                            description: "Manage MCP servers".into(),
                            hint: None,
                        });
                        s.mcp.errors = coris_agent::mcp::session::parse_status_markdown(
                            "**Failed**\n- `postgres`: DATABASE\\_URL is not set",
                        );
                    }
                    a.mcp_init(&id, init, cx);
                    a.open_mcp(&id, crate::mcp_popover::McpPage::List, window, cx);
                    if query == "mcp-add" {
                        a.open_mcp_add(&id, window, cx);
                        if let Some(form) = a.session(&id).and_then(|s| s.mcp.add.as_ref()) {
                            let (name, value) = (form.name.clone(), form.value.clone());
                            name.update(cx, |i, cx| i.set_value("docs-search", window, cx));
                            value.update(cx, |i, cx| {
                                i.set_value("npx -y @acme/docs-mcp", window, cx)
                            });
                        }
                    }
                })
            })
            .expect("the window is open");
        }
        // `chat=agents` opens the fake agent's usage popover.
        if query == "agents" {
            cx.update(|cx| shell.update(cx, |shell, cx| shell.toggle_agent_usage("fake", cx)));
        }
        // `chat=long` fills the composer past its height cap.
        if query == "long" {
            let composer = cx.update(|cx| agents.read(cx).session(&id).map(|s| s.composer.clone()));
            if let Some(composer) = composer {
                let text = (1..=60)
                    .map(|n| format!("line {n}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                cx.update_window(window.into(), |_, window, cx| {
                    composer.update(cx, |c, cx| c.set_value(text, window, cx))
                })
                .expect("the window is open");
            }
        }
        if query == "history" {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| shell.toggle_history(window, cx))
            })
            .expect("the window is open");
        }
        if let Some(popup) = popup {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| shell.toggle_composer_menu(&id, popup, cx))
            });
        }
        if query == "review" {
            let summary = |cx: &mut VisualTestAppContext| {
                cx.update(|cx| {
                    agents.read(cx).session(&id).and_then(|s| {
                        s.conversation
                            .entries()
                            .iter()
                            .position(|e| matches!(e, coris_agent::Entry::TurnSummary { .. }))
                    })
                })
            };
            let mut waited = 0;
            while summary(&mut cx).is_none() && waited < 200 {
                if let Some((request, option)) = pending(&mut cx) {
                    cx.update(|cx| agents.read(cx).decide(&id, request, &option));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                waited += 1;
            }
            if let Some(ix) = summary(&mut cx) {
                cx.update(|cx| shell.update(cx, |shell, cx| shell.toggle_entry(&id, ix, cx)));
            }
        }
    }
    if view == "plan" {
        let folder = folder.canonicalize().expect("the folder exists");
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                sample_plan(shell, query, folder, window, cx)
            })
        })
        .expect("the window is open");
    }
    if view == "findings" {
        sample_findings(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "browser" {
        sample_browser(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "sessions" {
        sample_sessions(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "split" {
        sample_split(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "after-turn" {
        sample_after_turn(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "brings" {
        sample_brings(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "pull" {
        sample_pull(&mut cx, window.into(), &shell, query, folder);
    }
    if view == "diagrams" {
        let folder = folder.canonicalize().expect("the folder exists");
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                sample_diagrams(shell, query, folder, window, cx)
            })
        })
        .expect("the window is open");
    }
    if view == "dialog" {
        cx.update_window(window.into(), |_, window, cx| {
            sample_dialog(query, window, cx)
        })
        .expect("the window is open");
        // `error-open` shows git's output: a press on Details.
        if query == "error-open" {
            cx.run_until_parked();
            let at = cx
                .update_window(window.into(), |_, window, _| {
                    use gpui_kit::test::TestWindowExt as _;
                    window.find("dialog-details").bounds().center()
                })
                .expect("the window is open");
            cx.simulate_click(window.into(), at, gpui_kit::Modifiers::default());
        }
    }
    if view == "toasts" {
        use crate::toast::{Toast, show};
        let nothing: crate::toast::Handler = std::rc::Rc::new(|_, _| {});
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.select_right(RightTab::Changes, cx);
            });
            for toast in [
                Toast::error("Push failed")
                    .detail("agent/refund \u{b7} remote rejected")
                    .action("Details", nothing.clone()),
                Toast::event(Codicon::Robot, "Fix flaky cart test finished")
                    .detail("Codex \u{b7} web \u{b7} 2 files changed")
                    .action("Open", nothing.clone()),
                Toast::done("Discarded 1 file").action("Undo", nothing.clone()),
            ] {
                show(toast, window, cx);
            }
        })
        .expect("the window is open");
    }
    if view == "diagrams" {
        for _ in 0..100 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
            let diagrams = cx.update(crate::diagrams::Diagrams::global);
            if cx.update(|cx| diagrams.read(cx).is_idle()) {
                break;
            }
        }
    }
    if view == "browser" {
        for _ in 0..100 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(20));
            if cx.update(|cx| shell.read(cx).pictures.is_idle()) {
                break;
            }
        }
    }
    // A toast lives 5 s: the dialog and toast shots wait less than that.
    let settle = if view == "toasts" { 5 } else { 20 };
    for _ in 0..settle {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .expect("the window is open");
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).expect("a screenshot");
    image.save(out).expect("the screenshot is written");
}

/// A trusted folder `web` beside the sample's own, for the views of `085`.
fn added_folder(
    shell: &gpui_kit::Entity<Shell>,
    cx: &mut VisualTestAppContext,
) -> std::path::PathBuf {
    let web = std::env::temp_dir().join("coris-shot").join("web");
    std::fs::create_dir_all(&web).expect("the folder is made");
    let web = web.canonicalize().expect("the folder exists");
    cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.state.set_trusted(&web, true).expect("it is trusted");
            shell.refresh_added_folders(std::slice::from_ref(&web), cx);
        })
    });
    web
}

/// The plans of `PlanReview.dc.html` in a session of the fake agent.
fn sample_plan(
    shell: &mut Shell,
    query: &str,
    folder: std::path::PathBuf,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<Shell>,
) {
    use coris_agent::{
        OutgoingMessage, PermissionKind, PermissionOption, PermissionOptionKind, PermissionRequest,
        PermissionState, RequestId, Update,
    };
    const FIRST: &str = "# Partial refunds\n\n## Steps\n\n\
        1. Add `RefundRequest` with an optional amount\n   - `src/models.rs`\n\
        2. Check the amount against what is left to refund\n   - `src/routes/orders.rs`\n\
        3. Call the payment provider in a new module\n   - `src/routes/payments.rs`\n\
        4. Cover full, partial and repeated refunds with tests\n   - `tests/refund.rs`\n\n\
        ## Checks\n\nA refund is never more than what the customer paid.\n\n\
        ```rust\nfn left_to_refund(order: &Order) -> Money\n```\n";
    const SECOND: &str = "# Partial refunds\n\n## Steps\n\n\
        1. Add `RefundRequest` with an optional amount\n   - `src/models.rs`\n\
        2. Check the amount; answer 422 when it is more than what is left to refund\n   - `src/routes/orders.rs`\n\
        3. Call the payment provider in `orders.rs`\n\
        4. Cover full, partial and repeated refunds with tests\n   - `tests/refund.rs`\n\n\
        ## Checks\n\nA refund is never more than what the customer paid.\n\n\
        ```rust\nfn left_to_refund(order: &Order) -> Money\n```\n";
    let option = |id: &str, name: &str, kind| PermissionOption {
        id: id.into(),
        label: name.into(),
        kind,
    };
    let ask = |id: u64, text: &str| Update::PlanRequest {
        request: PermissionRequest {
            id: RequestId(id),
            tool_call: format!("p{id}"),
            title: "Approve Plan".into(),
            kind: PermissionKind::Plan,
            command: None,
            diffs: Vec::new(),
            options: vec![
                option(
                    "exit-plan-auto",
                    "Yes, and use auto mode",
                    PermissionOptionKind::AllowAlways,
                ),
                option(
                    "exit-plan-bypass",
                    "Yes, and bypass permissions",
                    PermissionOptionKind::AllowAlways,
                ),
                option(
                    "exit-plan-default",
                    "Yes, manually approve edits",
                    PermissionOptionKind::AllowOnce,
                ),
                option(
                    "reject",
                    "No, keep planning",
                    PermissionOptionKind::RejectOnce,
                ),
            ],
            state: PermissionState::Pending,
            reason: None,
        },
        text: text.into(),
    };
    let decide = |id: u64, option: &str, kind| Update::PermissionState {
        id: RequestId(id),
        state: PermissionState::Decided {
            option: option.into(),
            kind,
        },
    };
    let refuse = |id| decide(id, "reject", PermissionOptionKind::RejectOnce);

    let composer = shell.new_composer("Fake", window, cx);
    let start = crate::agent_sessions::StartSession {
        agent_id: "fake".into(),
        folder: folder.clone(),
        workdir: coris_agent::SessionWorkdir::Project(folder),
        run_mode: coris_agent::RunMode::Chat,
        task: String::new(),
        attachments: Vec::new(),
        setup: None,
        attempt: None,
        choices: Vec::new(),
        folders: Vec::new(),
        part: None,
    };
    let agents = shell.agents.clone();
    let id = agents
        .update(cx, |a, cx| a.start(start, composer, cx))
        .expect("the fake agent starts");
    let task = "Plan partial refunds before you change anything.";
    let commented = matches!(query, "tab" | "changes" | "answered");
    let plan = agents.update(cx, |a, cx| {
        let s = a.session_mut(&id).expect("just started");
        s.conversation
            .apply(Update::UserPrompt(OutgoingMessage::text(task)));
        s.conversation.apply(Update::Accepted);
        s.conversation.apply(match query {
            "shown" => Update::PlanText {
                id: "p".into(),
                text: FIRST.into(),
            },
            _ => ask(1, FIRST),
        });
        let plan = s.conversation.newest_plan().expect("a plan").1.at;
        if commented {
            for (quote, text) in [
                (
                    "Check the amount against what is left to refund",
                    "Return 422 when it is too high, not 400.",
                ),
                (
                    "Call the payment provider in a new module",
                    "Keep it in orders.rs, one function is enough.",
                ),
            ] {
                let read = s.plans.read(
                    s.conversation.newest_plan().expect("a plan").1,
                    theme::TEXT_MESSAGE,
                );
                let part = read.parts.iter().position(|p| p.source.contains(quote));
                s.plan_comments
                    .add(plan, part.expect("a step"), quote.into(), text);
            }
        }
        if matches!(query, "changes" | "answered") {
            let message = s.plan_comments.message(plan).expect("two drafts");
            s.plan_comments.mark_sent(plan);
            s.conversation.apply(refuse(1));
            s.conversation
                .apply(Update::UserPrompt(OutgoingMessage::text(message)));
            s.conversation.apply(Update::Accepted);
            s.conversation.apply(ask(2, SECOND));
        }
        if query == "answered" {
            s.conversation.apply(decide(
                2,
                "exit-plan-default",
                PermissionOptionKind::AllowOnce,
            ));
        }
        s.info.title = "Partial refunds".into();
        s.list.reset(s.conversation.entries().len() + 1);
        cx.notify();
        plan
    });
    let (ix, newest) = agents
        .read(cx)
        .session(&id)
        .and_then(|s| s.conversation.newest_plan())
        .map(|(ix, p)| (ix, p.at))
        .expect("a plan");
    match query {
        "menu" => shell.toggle_plan_menu(&id, RequestId(1), cx),
        "changes" => shell.toggle_plan_changes(&id, ix, newest, cx),
        "tab" => shell.open_plan(&id, plan, cx),
        _ => {}
    }
}

/// The width that leaves the chat about 340.
const NARROW_WINDOW: f32 = 900.;

const ORDERS: &str = "use crate::audit;\nuse crate::models::{Order, RefundRequest};\n\n\
    /// Gives money back for an order.\n\
    pub async fn refund(id: OrderId, req: RefundRequest) -> Result<Refund, ApiError> {\n\
    \x20   let order = store.get(id).await?;\n\
    \x20   if req.amount > order.total {\n\
    \x20       return Err(ApiError::TooMuch);\n\
    \x20   }\n\
    \x20   let refund = payments::refund(&order, req.amount).await?;\n\
    \x20   store.save(&refund).await?;\n\
    \x20   Ok(refund)\n}\n";
const PAYMENTS: &str = "/// Asks the provider for a refund.\n\
    pub async fn refund(order: &Order, amount: Money) -> Result<Refund, ApiError> {\n\
    \x20   let answer = provider().post(\"/refunds\", order.id, amount).await;\n\
    \x20   match answer {\n\
    \x20       Ok(refund) => Ok(refund),\n\
    \x20       Err(_) => Err(ApiError::Provider),\n\
    \x20   }\n}\n";
const MODELS: &str = "pub enum Currency {\n    Usd,\n    Eur,\n}\n\n\
    impl From<&str> for Currency {\n    fn from(name: &str) -> Self {\n\
    \x20       if name == \"EUR\" { Currency::Eur } else { Currency::Usd }\n    }\n}\n";

/// The changes under review.
fn reviewed_orders() -> String {
    ORDERS.replace("order.total", "order.paid").replace(
        "    Ok(refund)\n",
        "    audit::log(&order);\n    Ok(refund)\n",
    )
}

/// A repository with the files of `CodeReview.dc.html`, made anew.
fn findings_folder() -> std::path::PathBuf {
    let top = std::env::temp_dir().join("coris-shot").join("orders-api");
    let _ = std::fs::remove_dir_all(&top);
    std::fs::create_dir_all(top.join("src")).expect("the sample's folder");
    let write = |name: &str, text: &str| {
        std::fs::write(top.join("src").join(name), text).expect("a file of the sample")
    };
    write("orders.rs", ORDERS);
    write("payments.rs", PAYMENTS);
    write("models.rs", MODELS);
    for args in [
        &["init", "-q", "-b", "agent/refund"][..],
        &["add", "-A"],
        &["commit", "-q", "-m", "refunds"],
    ] {
        let git = std::process::Command::new("git")
            .args(["-c", "user.name=Coris", "-c", "user.email=shot@coris.dev"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&top)
            .status();
        assert!(git.is_ok_and(|s| s.success()), "git {args:?}");
    }
    write("orders.rs", &reviewed_orders());
    write(
        "payments.rs",
        &PAYMENTS.replace("/// Asks the provider", "/// Asks the payment provider"),
    );
    top.canonicalize().expect("the folder exists")
}

const REVIEW: &str = "/code-review agent/refund against main";

/// What the agent hands over, and how it fixes.
fn findings_script(folder: &Path, query: &str) -> coris_agent::testing::Script {
    use coris_agent::testing::{Script, Step};
    use serde_json::json;
    let one = |file: &str, line: u32, severity: &str, title: &str, text: &str| {
        json!({ "file": file, "line": line, "severity": severity, "short_summary": title,
                "summary": text })
    };
    let mut large = one(
        "src/orders.rs",
        7,
        "important",
        "A refund can be larger than what was paid",
        "The amount is compared with `order.paid`, not with what is left after earlier refunds.",
    );
    large["failure_scenario"] = "An order of 50.00 was already refunded 30.00. A second request \
        for 30.00 passes the check, and the customer gets 60.00 back."
        .into();
    let twice = one(
        "src/payments.rs",
        3,
        "important",
        "Two requests at the same time refund twice",
        "Nothing holds the order while the provider answers.",
    );
    let list = match query {
        "none" => json!([]),
        "many" => {
            let level = |i: usize| match i {
                0..3 => "important",
                3..24 => "nit",
                _ => "pre_existing",
            };
            let more = |i: usize| {
                one(
                    "src/orders.rs",
                    1 + (i % 12) as u32,
                    level(i),
                    &format!("Finding {}", i + 1),
                    "x",
                )
            };
            (0..30).map(more).collect()
        }
        _ => json!([
            large,
            twice.clone(),
            one(
                "src/payments.rs",
                6,
                "nit",
                "The error hides the provider\u{2019}s reason",
                "`Err(_)` drops it.",
            ),
            one(
                "src/models.rs",
                8,
                "pre_existing",
                "An unknown currency becomes USD",
                "Every other name is taken for dollars.",
            ),
        ]),
    };
    let fixed = reviewed_orders().replace(
        "    if req.amount > order.paid {\n",
        "    let left = order.paid - order.refunded;\n    if req.amount > left {\n",
    );
    let review = match query {
        "stopped" => vec![Step::say("", &["Reading the changes."]), Step::WaitCancel],
        "failed" => vec![Step::say("", &["Reading the changes."]), Step::Exit(1)],
        _ => vec![Step::findings("r1", list)],
    };
    Script::new()
        .on_prompt(REVIEW, review)
        .on_prompt("/code-review", vec![Step::findings("r2", json!([twice]))])
        .on_prompt(
            "*",
            vec![
                Step::EditBehindBack {
                    tool_call: "e1".into(),
                    path: folder.join("src/orders.rs"),
                    text: fixed,
                },
                Step::say(
                    "",
                    &["This needs a lock in the database. I did not change the schema."],
                ),
            ],
        )
}

/// The cards of `CodeReview.dc.html`, by a session of the fake agent.
fn sample_findings(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    use coris_agent::{Entry, OutgoingMessage, SessionState};
    let id = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let composer = shell.new_composer("Fake", window, cx);
                let start = crate::agent_sessions::StartSession {
                    agent_id: "fake".into(),
                    folder: folder.into(),
                    workdir: coris_agent::SessionWorkdir::Project(folder.into()),
                    run_mode: coris_agent::RunMode::Chat,
                    task: REVIEW.into(),
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                shell
                    .agents
                    .update(cx, |a, cx| a.start(start, composer, cx))
            })
        })
        .expect("the window is open")
        .expect("the fake agent starts");
    let agents = cx.update(|cx| shell.read(cx).agents.clone());
    let wait = |cx: &mut VisualTestAppContext,
                done: &dyn Fn(&crate::agent_sessions::SessionView) -> bool| {
        for _ in 0..200 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(50));
            if cx.update(|cx| agents.read(cx).session(&id).is_some_and(done)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the sample of {query:?} did not get there");
    };
    if query == "stopped" {
        wait(cx, &|s| {
            let mut entries = s.conversation.entries().iter();
            entries.any(|e| matches!(e, Entry::Agent { .. }))
        });
        cx.update(|cx| agents.read(cx).cancel(&id));
    }
    wait(cx, &|s| {
        s.reviews().next().is_some() && !s.info.state.is_live_turn()
    });
    let fix = |cx: &mut VisualTestAppContext, ids: &[u32]| {
        cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.change_card(&id, "r1", |c| c.open.clear(), cx);
                a.fix_findings(&id, "r1", ids, cx).expect("it goes out")
            })
        });
        wait(cx, &|s| {
            let ends = s.conversation.entries().iter();
            ends.filter(|e| matches!(e, Entry::TurnEnd { .. })).count() == 2
                && s.info.state == SessionState::Idle
        });
    };
    let card = |cx: &mut VisualTestAppContext,
                change: fn(&mut crate::agent_sessions::findings::CardView)| {
        cx.update(|cx| agents.update(cx, |a, cx| a.change_card(&id, "r1", change, cx)));
    };
    match query {
        "" | "narrow" => card(cx, |c| {
            c.open.insert(0);
        }),
        "ticked" => card(cx, |c| c.ticked = [0, 1].into()),
        "fixed" => {
            fix(cx, &[0, 1]);
            cx.update(|cx| agents.update(cx, |a, cx| a.dismiss_findings(&id, "r1", &[2], cx)));
        }
        "moved" => {
            let orders = format!(
                "//! Orders.\n//!\n//! And refunds.\n\n\n{}",
                reviewed_orders()
            );
            let payments = PAYMENTS.replace(
                "    let answer = provider().post(\"/refunds\", order.id, amount).await;\n",
                "",
            );
            let write = |name: &str, text: &str| {
                std::fs::write(folder.join("src").join(name), text).expect("a file")
            };
            write("orders.rs", &orders);
            write("payments.rs", &payments);
            std::fs::remove_file(folder.join("src/models.rs")).expect("a file");
            cx.update(|cx| {
                shell.update(cx, |s, cx| {
                    s.findings_touched(|_| true, std::time::Duration::ZERO, cx)
                })
            });
        }
        "again" => {
            cx.update(|cx| {
                agents.update(cx, |a, cx| {
                    let again = OutgoingMessage::text("/code-review");
                    a.send_message(&id, again, false, cx).expect("it goes out")
                })
            });
            wait(cx, &|s| {
                s.reviews().count() == 2 && !s.info.state.is_live_turn()
            });
        }
        "diff" | "review" => {
            if query == "review" {
                fix(cx, &[0]);
            }
            // The repository and the places are read first.
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
            cx.update_window(window, |_, window, cx| {
                shell.update(cx, |s, cx| match query {
                    "review" => s.review_fix(&id, "r1", 0, 2, window, cx),
                    _ => s.show_finding(&id, "r1", 0, window, cx),
                })
            })
            .expect("the window is open");
        }
        _ => {}
    }
}

const APP_PORT: u16 = 5173;

/// A folder with an app to run.
fn browser_folder() -> std::path::PathBuf {
    let top = std::env::temp_dir()
        .join("coris-shot")
        .join("shop-platform");
    std::fs::create_dir_all(top.join(".coris")).expect("the sample's folder");
    std::fs::write(
        top.join(".coris/worktree.toml"),
        "[run]\nweb = \"pnpm dev --port $PORT\"\n",
    )
    .expect("a file of the sample");
    top.canonicalize().expect("the folder exists")
}

/// What the agent does with its browser.
fn browser_script(query: &str) -> coris_agent::testing::Script {
    use coris_agent::ToolStatus;
    use coris_agent::testing::{Script, Step, png};
    use serde_json::json;
    let url = format!("http://localhost:{APP_PORT}");
    let call = |id: &str, tool: &str, input, picture| {
        let name = format!("mcp__browser__browser_{tool}");
        Step::mcp_call(id, &name, input, ToolStatus::Completed, "Done", picture)
    };
    let mut steps = vec![Step::say("", &["I will try the refund form."])];
    match query {
        "silent" => steps.extend(Step::mcp_call(
            "t1",
            "mcp__browser__browser_navigate",
            json!({ "url": url }),
            ToolStatus::Failed,
            &format!("Error: page.goto: net::ERR_CONNECTION_REFUSED at {url}/"),
            None,
        )),
        _ => {
            steps.extend(call(
                "t1",
                "navigate",
                json!({ "url": format!("{url}/refunds") }),
                None,
            ));
            steps.extend(call("t2", "type", json!({ "text": "30.00" }), None));
            steps.extend(call(
                "t3",
                "click",
                json!({ "element": "Refund button" }),
                None,
            ));
            steps.extend(call(
                "t4",
                "take_screenshot",
                json!({}),
                Some(png(1280, 720)),
            ));
        }
    }
    match query {
        "ended" => steps.push(Step::WaitCancel),
        _ => steps.push(Step::say(
            "",
            &["The form refuses an amount above what is left. An empty amount still goes through."],
        )),
    }
    Script::new().on_prompt("*", steps)
}

/// The cards of `BrowserCheck.dc.html`, by a session of the fake agent.
fn sample_browser(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    use crate::worktree_run::RunningCommand;
    // A port that Coris gave, for the command it can name.
    let port = cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let agents = &shell.agents;
            agents.update(cx, |a, _| a.ports.pick(folder, "web", |_| true))
        })
    });
    let port = if query == "stopped" { port } else { APP_PORT };
    let request = coris_agent::mcp::browser::request(port);
    let looks = matches!(query, "" | "ended" | "silent");
    let run = RunningCommand {
        session: coris_agent::SessionId(String::new()),
        workdir: folder.into(),
        place: "main".into(),
        name: "web".into(),
        port,
        terminal: 0,
        listening: query != "starting",
    };
    let id = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                for (i, row) in shell.mcp_rows().iter().enumerate() {
                    let browser = i == 0 && !matches!(query, "choose" | "trust");
                    if browser {
                        shell.keep_as_browser(&row.server, cx);
                    }
                    if query != "untrusted" {
                        shell.state.trust_mcp(&row.key, 0).expect("it is trusted");
                    }
                }
                shell.refresh_mcp(cx);
                let composer = shell.new_composer("Fake", window, cx);
                let start = crate::agent_sessions::StartSession {
                    agent_id: "fake".into(),
                    folder: folder.into(),
                    workdir: coris_agent::SessionWorkdir::Project(folder.into()),
                    run_mode: coris_agent::RunMode::Chat,
                    task: if looks {
                        request.clone()
                    } else {
                        String::new()
                    },
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                shell.agents.update(cx, |a, cx| {
                    if query != "stopped" {
                        a.runs.push(run.clone());
                    }
                    a.start(start, composer, cx)
                })
            })
        })
        .expect("the window is open")
        .expect("the fake agent starts");
    let agents = cx.update(|cx| shell.read(cx).agents.clone());
    let wait = |cx: &mut VisualTestAppContext,
                done: &dyn Fn(&crate::agent_sessions::SessionView) -> bool| {
        for _ in 0..200 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(50));
            if cx.update(|cx| agents.read(cx).session(&id).is_some_and(done)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the sample of {query:?} did not get there");
    };
    if query == "ended" {
        wait(cx, &|s| {
            let mut entries = s.conversation.entries().iter();
            entries.any(|e| matches!(e, coris_agent::Entry::Tool(c) if !c.pictures.is_empty()))
        });
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.runs.clear();
                a.app_ended(&run, &coris_terminal::ExitState::Code(1));
            })
        });
        return;
    }
    wait(cx, &|s| s.info.state == coris_agent::SessionState::Idle);
    if looks || query == "starting" {
        return;
    }
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| match query {
            "menu" => shell.toggle_run_menu(&id, window, cx),
            "trust" => {
                let server = shell.mcp_rows()[0].server.clone();
                shell.keep_as_browser(&server, cx);
                shell.review_mcp(&server, window, cx);
            }
            _ => {
                shell.check_in_browser(&id, port, window, cx);
                match query {
                    "add" => shell.add_browser(&id, window, cx),
                    "choose" => agents.update(cx, |a, cx| a.choose_browser(&id, cx)),
                    _ => {}
                }
            }
        })
    })
    .expect("the window is open");
}

/// The states of `PullRequest.dc.html`: what a read of GitHub would bring.
fn sample_pull(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    let id = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell
                    .state
                    .set_trusted(folder, true)
                    .expect("it is trusted");
                let composer = shell.new_composer("Fake", window, cx);
                let start = crate::agent_sessions::StartSession {
                    agent_id: "fake".into(),
                    folder: folder.into(),
                    workdir: coris_agent::SessionWorkdir::Project(folder.into()),
                    run_mode: coris_agent::RunMode::Chat,
                    task: "Add refund endpoint".into(),
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                shell
                    .agents
                    .update(cx, |a, cx| a.start(start, composer, cx))
            })
        })
        .expect("the window is open")
        .expect("the fake agent starts");
    let agents = cx.update(|cx| shell.read(cx).agents.clone());
    for _ in 0..200 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(50));
        let idle = |s: &crate::agent_sessions::SessionView| {
            s.info.state == coris_agent::SessionState::Idle
        };
        if cx.update(|cx| agents.read(cx).session(&id).is_some_and(idle)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    cx.update_window(window, |_, window, cx| {
        crate::github::sample::show(shell, &id, query, folder, window, cx)
    })
    .expect("the window is open");
}

/// A folder with a second one beside it, to suggest a task for.
fn sessions_folder() -> std::path::PathBuf {
    let top = std::env::temp_dir().join("coris-shot").join("shop");
    std::fs::create_dir_all(&top).expect("the sample's folder");
    top.canonicalize().expect("the folder exists")
}

fn sessions_file(user_dir: &Path, agent: &str) -> String {
    let file = user_dir.join(format!("sessions-{agent}.json"));
    file.display().to_string()
}

/// What the agent of "Add refund endpoint" does with session `to`.
fn sessions_script(query: &str, to: &str) -> coris_agent::testing::Script {
    use coris_agent::testing::{Script, Step};
    use serde_json::json;
    let call = |n: usize, tool: &str, arguments: serde_json::Value| {
        Step::own_tool(&format!("t{n}"), tool, arguments, None)
    };
    let text = "The order now has a field refunded, a number in cents. Your cart test compares the whole order, so it needs the new field in its sample.\n\nThe sample stands in tests/fixtures/order.json:\n- add \"refunded\": 0 after \"total\"\n- keep the order of the other fields\n\nThe API answers with it since this morning, for every order.\nOld orders have 0.\nNothing else changed.\nThe schema is in docs/orders.md.\nTell me when your test passes.";
    let message =
        |n: usize, text: &str| call(n, "send_message", json!({ "session": to, "text": text }));
    let task = |n: usize, title: &str, reason: &str, prompt: &str| {
        call(
            n,
            "suggest_task",
            json!({ "title": title, "reason": reason, "prompt": prompt }),
        )
    };
    let update = task(
        1,
        "Update payments-sdk to 3.2",
        "3.1 rounds partial refunds down. It is not part of this task.",
        "Update payments-sdk in api from 3.1 to 3.2, run the tests, and list every call that changed.",
    );
    let mut steps = vec![Step::say(
        "",
        &["The endpoint is there. Another session tests the cart, so I look at it first."],
    )];
    steps.extend(match query {
        "ask" | "narrow" | "received" | "queue" | "kept" => message(1, text),
        "read" => call(1, "read_session", json!({ "session": to })),
        "rename" => call(
            1,
            "rename_session",
            json!({ "session": to, "name": "Cart test: order sample" }),
        ),
        "archive" => call(1, "archive_session", json!({ "session": to })),
        "paused" => (1..=11)
            .flat_map(|n| message(n, &format!("Message {n}: the sample has the field now.")))
            .collect(),
        "task" | "draft" => update,
        "tasks" => [
            update,
            task(
                2,
                "Remove the old refund flag",
                "Nothing reads it any more.",
                "Remove it.",
            ),
            task(
                3,
                "Document the refund field",
                "The page still shows the old order.",
                "Add it.",
            ),
        ]
        .concat(),
        _ => [
            call(1, "list_sessions", json!({})),
            call(2, "read_session", json!({ "session": to })),
            message(3, text),
            call(
                4,
                "rename_session",
                json!({ "session": to, "name": "Cart test: order sample" }),
            ),
            message(5, "One more thing: the field is never negative."),
        ]
        .concat(),
    });
    steps.push(Step::say("", &["I go on with the refund endpoint."]));
    let mut script = Script::new().on_prompt("*", steps);
    script.mcp_acp = true;
    script
}

/// The cards of `SessionMessages.dc.html`, by two sessions of the fake agent.
fn sample_sessions(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    use coris_agent::between::Answer;
    use coris_agent::testing::{Script, Step};
    use coris_agent::{SessionId, SessionState};
    let user_dir = std::env::temp_dir().join("coris-shot");
    let write = |agent: &str, script: Script| {
        let file = sessions_file(&user_dir, agent);
        script
            .to_file(file.as_ref())
            .expect("the script is written");
    };
    let mut answer = vec![Step::say("", &["The cart test passes again."])];
    if query == "queue" {
        answer.push(Step::WaitCancel);
    }
    write("codex", Script::new().on_prompt("*", answer));
    let start = |cx: &mut VisualTestAppContext, agent: &str, name: &str, task: &str| {
        cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let composer = shell.new_composer(name, window, cx);
                let start = crate::agent_sessions::StartSession {
                    agent_id: agent.into(),
                    folder: folder.into(),
                    workdir: coris_agent::SessionWorkdir::Project(folder.into()),
                    run_mode: coris_agent::RunMode::Chat,
                    task: task.into(),
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                shell
                    .agents
                    .update(cx, |a, cx| a.start(start, composer, cx))
            })
        })
        .expect("the window is open")
        .expect("the fake agent starts")
    };
    let agents = cx.update(|cx| shell.read(cx).agents.clone());
    let wait = |cx: &mut VisualTestAppContext,
                done: &dyn Fn(&crate::agent_sessions::AgentSessions) -> bool| {
        for _ in 0..200 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(50));
            if cx.update(|cx| done(agents.read(cx))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the sample of {query:?} did not get there");
    };
    let is = |a: &crate::agent_sessions::AgentSessions, id: &SessionId, state: SessionState| {
        a.session(id).is_some_and(|s| s.info.state == state)
    };
    // Only a trusted folder gives its sessions the tools.
    cx.update(|cx| {
        shell.update(cx, |shell, cx| {
            let root = shell.workspace.projects[0].root.clone();
            shell.state.set_trusted(&root, true).expect("it is trusted");
            shell.refresh_policies(cx);
        })
    });
    let cart = start(cx, "other", "Codex", "Fix flaky cart test");
    let busy = match query {
        "queue" => SessionState::Running,
        _ => SessionState::Idle,
    };
    wait(cx, &|a| {
        let answered = a
            .session(&cart)
            .is_some_and(|s| s.conversation.entries().len() > 1);
        answered && is(a, &cart, busy.clone())
    });
    if query == "kept" {
        cx.update(|cx| agents.update(cx, |a, cx| a.close(&cart, cx)));
    }
    write("claude", sessions_script(query, &cart.0));
    let refund = start(cx, "fake", "Claude Code", "Add refund endpoint");
    let asks = matches!(query, "ask" | "narrow" | "read" | "rename" | "archive");
    // Answers what is asked until the turn ends, or the card to show is up.
    let ended = |a: &crate::agent_sessions::AgentSessions| {
        let step = |e: &coris_agent::Entry| matches!(e, coris_agent::Entry::Session(_));
        let session = a.session(&refund);
        is(a, &refund, SessionState::Idle)
            && session.is_some_and(|s| s.conversation.entries().iter().any(step))
    };
    loop {
        let shown = |a: &crate::agent_sessions::AgentSessions| {
            let call = a.waiting_call(&refund)?;
            Some((
                call.step.id,
                call.step.state.clone(),
                call.archive.loss.is_some(),
            ))
        };
        wait(cx, &|a| ended(a) || shown(a).is_some());
        let Some((request, state, _)) = cx.update(|cx| shown(agents.read(cx))) else {
            break;
        };
        if asks || state == coris_agent::between::StepState::Held {
            if query == "archive" {
                wait(cx, &|a| shown(a).is_some_and(|(.., measured)| measured));
            }
            return;
        }
        let answer = match query {
            "paused" => Answer::Pair,
            _ => Answer::Once,
        };
        cx.update(|cx| agents.update(cx, |a, cx| a.answer_call(&refund, request, answer, cx)));
        cx.run_until_parked();
    }
    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| match query {
            "picker" => shell.send_last_answer(&refund, window, cx),
            "received" | "queue" | "kept" => shell.select_session(&cart, window, cx),
            "draft" => {
                let step = agents.read(cx).session(&refund).and_then(|s| {
                    s.conversation.entries().iter().find_map(|e| match e {
                        coris_agent::Entry::Session(step) => Some(step.at),
                        _ => None,
                    })
                });
                let to = coris_agent::between::TaskState::Draft(0);
                shell.do_task(&refund, step.expect("a task"), to, window, cx);
            }
            _ => {}
        })
    })
    .expect("the window is open");
}

/// The folder `web` of `FolderContents.dc.html`, before it changed.
fn brings_folder(query: &str) -> std::path::PathBuf {
    use serde_json::json;
    let top = std::env::temp_dir().join("coris-shot").join("brings");
    let web = top.join("web");
    let _ = std::fs::remove_dir_all(&top);
    let hook = |command: &str| json!([{ "hooks": [{ "type": "command", "command": command }] }]);
    let mut hooks = json!({ "SessionStart": hook("node .claude/hooks/start.js") });
    let mut servers = json!({ "docs": { "command": "npx", "args": ["-y", "docs-mcp"] } });
    let mut allow = vec!["Bash(npm run *)".to_owned(), "Bash(git push *)".to_owned()];
    if matches!(query, "long" | "whole") {
        hooks["PreToolUse"] = hook(".claude/hooks/check.sh");
        hooks["PostToolUse"] = hook("node scripts/format.js");
        hooks["Stop"] = hook(&format!(
            "node {} && ./last",
            "scripts/step.js && ".repeat(12)
        ));
        hooks["SessionEnd"] = hook("./end\u{200b}.sh");
        for n in 0..3 {
            servers[format!("orders-{n}")] = json!({ "url": "https://mcp.example.com/mcp" });
        }
        allow.extend((0..10).map(|n| format!("Bash(tool{n} *)")));
    }
    let line = json!({ "type": "command", "command": "./status.sh" });
    let settings = json!({
        "hooks": hooks, "statusLine": line, "permissions": { "allow": allow },
    });
    let mut settings = serde_json::to_string_pretty(&settings).expect("it is JSON");
    if query == "unread" {
        settings.truncate(settings.len() / 2);
    }
    let servers = json!({ "mcpServers": servers });
    let servers = serde_json::to_string_pretty(&servers).expect("it is JSON");
    let mut files = vec![("README.md", "# web\n")];
    if query != "empty" {
        files.extend([
            (".claude/settings.json", settings.as_str()),
            (".mcp.json", &servers),
            ("CLAUDE.md", "Use npm.\n"),
            ("AGENTS.md", "Use npm.\n"),
            (
                ".claude/skills/review/SKILL.md",
                "---\nname: review\n---\nLook.\n",
            ),
        ]);
    }
    for (path, text) in files {
        let path = web.join(path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
        std::fs::write(path, text).expect("the file");
    }
    web.canonicalize().expect("the folder exists")
}

/// The questions, the line, the page and the row of `091`.
fn sample_brings(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    use crate::folder_contents::answers_to;
    let act =
        |cx: &mut VisualTestAppContext,
         f: &dyn Fn(&mut Shell, &mut gpui_kit::Window, &mut gpui_kit::Context<Shell>)| {
            cx.update_window(window, |_, window, cx| {
                shell.update(cx, |shell, cx| f(shell, window, cx))
            })
            .expect("the window is open");
            for _ in 0..20 {
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
    let mut ask = |folders: Vec<std::path::PathBuf>, words: crate::dialog::TrustWords| {
        act(cx, &move |shell, window, cx| {
            let then =
                |_: &mut Shell, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Shell>| {};
            shell.ask_trust(
                folders.clone(),
                words.clone(),
                std::rc::Rc::new(then),
                window,
                cx,
            )
        })
    };
    if matches!(query, "" | "long" | "empty" | "unread") {
        return ask(vec![folder.into()], crate::dialog::trust_task("web"));
    }
    if query == "whole" {
        return act(cx, &|shell, _, cx| shell.open_folder_contents(folder, cx));
    }
    if query == "several" {
        let infra = folder.with_file_name("infra");
        std::fs::create_dir_all(&infra).expect("the folder");
        let names = ["web".to_owned(), "infra".to_owned()];
        let words = crate::dialog::trust_task_listing(&names);
        return ask(vec![folder.into(), infra], words);
    }
    act(cx, &|shell, window, cx| {
        shell.set_folder_trust(folder.into(), true, window, cx);
        if query != "never" {
            let contents = coris_project::brings::read(folder, folder, &[]);
            let answers = answers_to(contents.runs(), true);
            let state = &shell.state;
            state
                .answer_contents(folder, &answers)
                .expect("it is saved");
        }
        shell.refresh_policies(cx);
    });
    let settings = folder.join(".claude/settings.json");
    if query != "never" {
        let text = std::fs::read_to_string(&settings).expect("the settings");
        let text = text.replace("hooks/start.js", "hooks/sync.js");
        let text = text.replace("\"statusLine\"", "\"spinnerTips\"");
        std::fs::write(&settings, text).expect("the settings");
        let servers = "{ \"mcpServers\": {\n  \"docs\": { \"command\": \"npx\", \"args\": [\"-y\", \"docs-mcp@2\"] },\n  \"shop-db\": { \"command\": \"uvx\", \"args\": [\"shop-db-mcp\"] }\n} }";
        std::fs::write(folder.join(".mcp.json"), servers).expect("the servers");
    }
    act(cx, &|shell, _, cx| shell.look_at_folders_again(cx));
    match query {
        "page" => return act(cx, &|shell, _, cx| shell.open_folder_contents(folder, cx)),
        "settings" => {
            act(cx, &|shell, window, cx| {
                shell.open_settings(cx);
                let section = crate::settings_view::SettingsSection::Permissions;
                shell.select_settings_section(section, window, cx);
            });
            // The folders stand at the end of the page.
            cx.update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                let wheel = gpui_kit::ScrollEvent {
                    position: gpui_kit::point(px(700.), px(400.)),
                    delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-900.))),
                    ..Default::default()
                };
                window.dispatch_event(gpui_kit::PlatformInput::Scroll(wheel), cx);
            })
            .expect("the window is open");
            return cx.run_until_parked();
        }
        _ => {}
    }
    act(cx, &|shell, window, cx| {
        let composer = shell.new_composer("Claude Code", window, cx);
        let start = crate::agent_sessions::StartSession {
            agent_id: "claude-code".into(),
            folder: folder.into(),
            workdir: coris_agent::SessionWorkdir::Project(folder.into()),
            run_mode: coris_agent::RunMode::Chat,
            task: "Fix flaky cart test".into(),
            attachments: Vec::new(),
            setup: None,
            attempt: None,
            choices: Vec::new(),
            folders: Vec::new(),
            part: None,
        };
        let started = shell
            .agents
            .update(cx, |a, cx| a.start(start, composer, cx));
        started.expect("the fake agent starts");
    });
    let answer = |pick: crate::folder_contents::ask::Pick| {
        move |shell: &mut Shell,
              window: &mut gpui_kit::Window,
              cx: &mut gpui_kit::Context<Shell>| {
            crate::dialog::close(window, cx);
            let question = shell.last_question().expect("it asks");
            shell.answer_question(&question, pick, window, cx);
        }
    };
    match query {
        "bar" => act(cx, &answer(crate::folder_contents::ask::Pick::Cancel)),
        "without" => act(cx, &answer(crate::folder_contents::ask::Pick::Without)),
        _ => {}
    }
}

/// A small package with two worktrees, made again for each shot (`082`).
fn after_turn_folder() -> std::path::PathBuf {
    let top = std::env::temp_dir().join("coris-shot").join("after-turn");
    let _ = std::fs::remove_dir_all(&top);
    let folder = top.join("api");
    std::fs::create_dir_all(folder.join("src")).expect("the sample's folder");
    for (name, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"api\"\nedition = \"2024\"\n\n[workspace]\n",
        ),
        (".gitignore", "target/\n"),
        ("src/lib.rs", "pub mod orders;\n"),
        ("src/orders.rs", &after_turn_orders("")),
    ] {
        std::fs::write(folder.join(name), text).expect("a file of the sample");
    }
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A"],
        &["commit", "-qm", "The shop"],
        &["worktree", "add", "-q", "-b", "agent/retry", "../retry"],
        &["worktree", "add", "-q", "-b", "agent/round", "../round"],
    ] {
        split_git(&folder, args);
    }
    folder.canonicalize().expect("the folder exists")
}

/// The file the agent edits: what `change` adds, and its tests.
fn after_turn_orders(change: &str) -> String {
    let passing: String = (1..=6)
        .map(|n| format!("    #[test]\n    fn refunds_{n}() {{}}\n\n"))
        .collect();
    format!(
        "pub fn refund(cents: u32) -> u32 {{\n    cents\n}}\n\n#[cfg(test)]\nmod tests {{\n    \
         use super::refund;\n\n{passing}{change}}}\n"
    )
}

fn after_turn_script(folder: &Path, query: &str) -> coris_agent::testing::Script {
    use coris_agent::testing::{Script, Step};
    let change = match query {
        "none" => "    #[test]\n    fn total() {\n        totl();\n    }\n",
        "running" | "several" => {
            "    #[test]\n    fn slow() {\n        std::thread::sleep(std::time::Duration::from_secs(20));\n    }\n"
        }
        "passed" => "    #[test]\n    fn too_much() {\n        refund(500);\n    }\n",
        _ => {
            "    #[test]\n    fn too_much() {\n        assert_eq!(refund(400), 422);\n    }\n\n    #[test]\n    fn twice() {\n        assert_eq!(refund(2), 1);\n    }\n"
        }
    };
    let edit = |root: &str| {
        vec![
            Step::EditBehindBack {
                tool_call: "edit".into(),
                path: folder.with_file_name(root).join("src/orders.rs"),
                text: after_turn_orders(change),
            },
            Step::say(
                "",
                &["Partial refunds work now, and a refund that is too high answers 422."],
            ),
        ]
    };
    Script::new()
        .on_prompt("Add refund endpoint", edit("api"))
        .on_prompt("Retry failed webhooks", edit("retry"))
        .on_prompt("Round totals", edit("round"))
}

/// `after-turn[=passed|running|menu|dialog|several|stopped|none]`: tests after
/// a turn, for real: Cargo builds and runs the sample's.
fn sample_after_turn(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    use coris_agent::{SessionWorkdir, TestsLine, TestsState, TestsStopped};
    use coris_project::testing::Choice;
    use gpui_kit::test::TestWindowExt as _;
    let act =
        |cx: &mut VisualTestAppContext,
         f: &dyn Fn(&mut Shell, &mut gpui_kit::Window, &mut gpui_kit::Context<Shell>)| {
            cx.update_window(window, |_, window, cx| {
                shell.update(cx, |shell, cx| f(shell, window, cx))
            })
            .expect("the window is open");
        };
    let wait = |cx: &mut VisualTestAppContext,
                what: &str,
                until: &dyn Fn(&Shell, &gpui_kit::App) -> bool| {
        for _ in 0..1500 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(20));
            if cx.update(|cx| until(shell.read(cx), cx)) {
                return;
            }
        }
        panic!("the sample of {query:?} did not get to {what}");
    };
    act(cx, &|shell, _, cx| {
        shell
            .state
            .set_trusted(folder, true)
            .expect("it is trusted");
        let choice = match query {
            "dialog" => None,
            _ => Choice::ChangedPackages.key(),
        };
        let saved = shell.state.save_tests_after_turn(folder, choice);
        saved.expect("the choice is saved");
        shell.refresh_policies(cx);
        shell.select_right(RightTab::Tests, cx);
    });
    wait(cx, "the folders", &|shell, _| {
        shell.tests.roots.len() == 3 && shell.tests.folder(folder).is_some()
    });
    if query == "dialog" {
        act(cx, &|shell, window, cx| {
            shell.choose_tests_after_turn(folder, Choice::ChangedPackages, window, cx)
        });
        return;
    }
    if query == "menu" {
        let at = cx
            .update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.find("test-row-0").bounds().center()
            })
            .expect("the window is open");
        let plain = gpui_kit::Modifiers::default();
        cx.simulate_mouse_move(window, at, None, plain);
        cx.simulate_mouse_down(window, at, gpui_kit::MouseButton::Right, plain);
        return;
    }
    let start = |cx: &mut VisualTestAppContext, task: &str, tree: Option<&str>| {
        let workdir = match tree {
            None => SessionWorkdir::Project(folder.into()),
            Some(tree) => SessionWorkdir::Worktree {
                project: folder.into(),
                worktree: folder.with_file_name(tree),
                branch: format!("agent/{tree}"),
                base: "main".into(),
            },
        };
        cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let composer = shell.new_composer("Claude Code", window, cx);
                let start = crate::agent_sessions::StartSession {
                    agent_id: "fake".into(),
                    folder: folder.into(),
                    workdir,
                    run_mode: coris_agent::RunMode::Chat,
                    task: task.into(),
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                shell
                    .agents
                    .update(cx, |a, cx| a.start(start, composer, cx))
            })
        })
        .expect("the window is open")
        .expect("the fake agent starts")
    };
    let mut ids = vec![start(cx, "Add refund endpoint", None)];
    let line = |shell: &Shell, cx: &gpui_kit::App, id: &coris_agent::SessionId| {
        let session = shell.agents.read(cx).session(id);
        session.and_then(|s| s.conversation.tests_line().cloned())
    };
    let first = ids[0].clone();
    let runs = matches!(query, "running" | "several");
    wait(cx, "its tests", &|shell, cx| {
        line(shell, cx, &first).is_some_and(|line| match line.state {
            TestsState::Running { .. } => runs,
            _ => !line.is_open(),
        })
    });
    if query == "several" {
        for (task, tree) in [
            ("Retry failed webhooks", "retry"),
            ("Round totals", "round"),
        ] {
            let id = start(cx, task, Some(tree));
            wait(cx, "waiting", &|shell, cx| line(shell, cx, &id).is_some());
            ids.push(id);
        }
    }
    let stopped = |why, passed| TestsState::Stopped { why, passed };
    let lines = match query {
        "stopped" => vec![
            stopped(TestsStopped::NewTurn, 0),
            stopped(TestsStopped::ByUser, 20),
            stopped(TestsStopped::TooLong, 0),
            TestsState::Done {
                passed: 212,
                failed: 0,
                skipped: 0,
                ms: 64_000,
                at: 0,
            },
        ],
        "none" => vec![
            TestsState::NotRun("Tests did not run: the worktree is not set up".into()),
            TestsState::NotRun("Vitest is not installed in web".into()),
        ],
        _ => Vec::new(),
    };
    act(cx, &|shell, _, cx| {
        shell.agents.update(cx, |agents, _| {
            for (id, state) in lines.iter().enumerate() {
                let what = match state {
                    TestsState::Done { .. } => (1..=7).map(|n| format!("package-{n}")).collect(),
                    _ => vec!["api".into()],
                };
                let (id, state) = (id as u64, state.clone());
                let notes = Vec::new();
                agents.show_tests(
                    &first,
                    TestsLine {
                        id,
                        what,
                        state,
                        notes,
                    },
                );
            }
        });
    });
    for _ in 0..10 {
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A repository with files that are not committed, made again for each shot,
/// and beside it the place of the worktrees.
fn split_folder() -> std::path::PathBuf {
    let top = std::env::temp_dir().join("coris-shot").join("split");
    let _ = std::fs::remove_dir_all(&top);
    let folder = top.join("shop-platform");
    std::fs::create_dir_all(&folder).expect("the sample's folder");
    let write = |name: &str| {
        std::fs::write(folder.join(name), "export {};\n").expect("a file of the sample");
    };
    write("order.ts");
    write("OrderPage.tsx");
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A"],
        &["commit", "-qm", "The shop"],
    ] {
        split_git(&folder, args);
    }
    for name in ["a.ts", "b.ts", "c.ts", "d.ts"] {
        write(name);
    }
    folder.canonicalize().expect("the folder exists")
}

fn split_git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=Shot", "-c", "user.email=shot@example.com"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(dir)
        .status();
    assert!(done.is_ok_and(|s| s.success()), "git {args:?}");
}

const SPLIT_API: &str = "Add POST /orders/:id/refund with partial refunds, and tests. The field is called refunded. Commit when the tests pass.";
const SPLIT_PAGE: &str = "Add a refund button to the order page. The API answers 422 for a wrong amount; show its text. Commit your work.";
const SPLIT_DOCS: &str =
    "Describe refunds in docs/orders.md: the call, its errors, one example. Commit your work.";

/// Writes what both agents do and gives the file of "Claude Code".
fn split_scripts(query: &str, user_dir: &Path) -> String {
    use coris_agent::testing::{Script, Step};
    use serde_json::json;
    let write = |agent: &str, script: Script| {
        let file = sessions_file(user_dir, agent);
        script
            .to_file(file.as_ref())
            .expect("the script is written");
        file
    };
    let say = |text: &str| vec![Step::say("", &[text])];
    let all = matches!(query, "results" | "queue");
    // What a part changes, for the card with the results.
    let edit = |branch: &str, file: &str, lines: usize| Step::EditBehindBack {
        tool_call: format!("edit-{file}"),
        path: user_dir
            .join("split/trees")
            .join(format!("shop-platform-agent-{branch}"))
            .join(file),
        text: "one line\n".repeat(lines),
    };
    let page = match query {
        _ if all => say(
            "The button is on the order page. I also added the new field to the shared order type.",
        ),
        "early" => say("The button is on the order page."),
        "stopped" => vec![Step::WaitCancel],
        _ => vec![Step::ask_command("t1", "pnpm add zod"), Step::WaitCancel],
    };
    let docs = match all {
        true => say("Added a section with one example."),
        false => vec![Step::WaitCancel],
    };
    let (mut api, mut page, mut docs) = (say("Partial refunds work, 12 tests pass."), page, docs);
    if query == "results" {
        api.splice(
            0..0,
            [
                edit("refund-endpoint", "refund.ts", 50),
                edit("refund-endpoint", "order.ts", 2),
            ],
        );
        page.splice(
            0..0,
            [
                edit("refund-button", "OrderPage.tsx", 44),
                edit("refund-button", "order.ts", 2),
            ],
        );
        docs.insert(0, edit("refund-docs", "orders.md", 29));
    }
    write(
        "codex",
        Script::new()
            .on_prompt(SPLIT_PAGE, page)
            .on_prompt(SPLIT_DOCS, docs),
    );
    // By id: the user's own Claude Code and Codex have these names too, and a
    // sample must never start them.
    let last = match query {
        "problem" => "local",
        _ => "other",
    };
    let part = |title: &str, prompt: &str, agent: &str| json!({ "title": title, "prompt": prompt, "agent": agent });
    let proposal = json!({
        "reason": "The API, the page and the docs do not touch the same files.",
        "parts": [
            part("Refund endpoint", SPLIT_API, "fake"),
            part("Refund button", SPLIT_PAGE, match query {
                "edit" | "agents" => "fake",
                _ => "other",
            }),
            part("Refund docs", SPLIT_DOCS, last),
        ],
    });
    let mut steps = say("The task has three parts that do not need each other.");
    steps.extend(Step::own_tool("t1", "split_work", proposal, None));
    steps.extend(say("I wait for the results."));
    if query == "queue" {
        steps.push(Step::WaitCancel);
    }
    let mut script = Script::new()
        .on_prompt("Refunds for shop-platform", steps)
        .on_prompt(SPLIT_API, api)
        .on_prompt("*", say("I read agent/refund-endpoint first."));
    script.mcp_acp = true;
    write("claude", script)
}

/// The cards of `SplitWork.dc.html`, by sessions of the fake agent.
fn sample_split(
    cx: &mut VisualTestAppContext,
    window: gpui_kit::AnyWindowHandle,
    shell: &gpui_kit::Entity<Shell>,
    query: &str,
    folder: &Path,
) {
    use crate::agent_sessions::split::SplitMenu;
    use coris_agent::SessionState;
    use coris_agent::between::Answer;
    use coris_agent::split::PartState;
    let id = cx
        .update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let root = shell.workspace.projects[0].root.clone();
                shell.state.set_trusted(&root, true).expect("it is trusted");
                shell.refresh_policies(cx);
                let composer = shell.new_composer("Claude Code", window, cx);
                let start = crate::agent_sessions::StartSession {
                    agent_id: "fake".into(),
                    folder: folder.into(),
                    workdir: coris_agent::SessionWorkdir::Project(folder.into()),
                    run_mode: coris_agent::RunMode::Chat,
                    task: "Refunds for shop-platform".into(),
                    attachments: Vec::new(),
                    setup: None,
                    attempt: None,
                    choices: Vec::new(),
                    folders: Vec::new(),
                    part: None,
                };
                shell
                    .agents
                    .update(cx, |a, cx| a.start(start, composer, cx))
            })
        })
        .expect("the window is open")
        .expect("the fake agent starts");
    let agents = cx.update(|cx| shell.read(cx).agents.clone());
    let wait = |cx: &mut VisualTestAppContext,
                done: &dyn Fn(&crate::agent_sessions::AgentSessions) -> bool| {
        for _ in 0..200 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(50));
            if cx.update(|cx| done(agents.read(cx))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the sample of {query:?} did not get there");
    };
    wait(cx, &|a| a.waiting_call(&id).is_some());
    let request = cx.update(|cx| agents.read(cx).waiting_call(&id).map(|c| c.step.id));
    let request = request.expect("the card is up");
    let act =
        |cx: &mut VisualTestAppContext,
         f: &dyn Fn(&mut Shell, &mut gpui_kit::Window, &mut gpui_kit::Context<Shell>)| {
            cx.update_window(window, |_, window, cx| {
                shell.update(cx, |shell, cx| f(shell, window, cx))
            })
            .expect("the window is open");
            cx.run_until_parked();
        };
    match query {
        "" | "narrow" | "problem" => return,
        "denied" => {
            cx.update(|cx| {
                agents.update(cx, |a, cx| a.answer_call(&id, request, Answer::Deny, cx))
            });
            return wait(cx, &|a| {
                a.session(&id)
                    .is_some_and(|s| s.info.state == SessionState::Idle)
            });
        }
        "agents" | "edit" => {
            act(cx, &|shell, _, cx| {
                shell.agents.update(cx, |a, cx| {
                    let codex = crate::agent_sessions::split::part_agents(a, cx);
                    let codex = codex.into_iter().find(|a| a.id == "other");
                    a.edit_split(&id, request, cx, |call, draft| {
                        if query == "agents" {
                            call.menu = Some(SplitMenu::Agent(1));
                            return;
                        }
                        draft.parts[0].prompt =
                            SPLIT_API.replace("The field", "Amounts are in cents. The field");
                        draft.parts[1].agent = codex.expect("Codex");
                        draft.parts[2].removed = true;
                    })
                })
            });
            if query == "edit" {
                act(cx, &|shell, window, cx| {
                    shell.edit_part(&id, request, 0, window, cx)
                });
            }
            return;
        }
        _ => {}
    }
    let fakes = cx.update(|cx| {
        let call = agents.read(cx).waiting_call(&id).expect("the card is up");
        let draft = call.split.draft.as_ref().expect("git was read");
        let mut parts = draft.parts.iter();
        parts.all(|p| ["fake", "other"].contains(&p.agent.id.as_str()))
    });
    assert!(fakes, "a sample starts the fake agent only");
    act(cx, &|shell, window, cx| {
        shell.start_parts(&id, request, window, cx)
    });
    wait(cx, &|a| {
        let states = a.parts_of(&id);
        states.len() == 3 && states[0] == PartState::Done && !states.contains(&PartState::Starting)
            || a.session(&id).is_some_and(|s| !s.info.queue.is_empty())
    });
    let dirs: Vec<std::path::PathBuf> = cx.update(|cx| {
        let a = agents.read(cx);
        let parts = a.parts_there(&id).into_iter();
        parts
            .filter_map(|p| Some(a.session(&p)?.info.workdir.dir().to_path_buf()))
            .collect()
    });
    let lines = |dir: &Path, name: &str, n: usize| {
        std::fs::write(dir.join(name), "one line\n".repeat(n)).expect("a file of a part");
    };
    // The dialog of the part that asks hides what is behind it.
    act(cx, &|_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx)
    });
    match query {
        "stopped" => cx.update(|cx| agents.update(cx, |a, cx| a.stop_parts(&id, cx))),
        "list" => cx.update(|cx| {
            agents.update(cx, |a, cx| {
                a.session_mut(&id).expect("the lead").split_open = true;
                cx.notify();
            })
        }),
        "early" => cx.update(|cx| agents.update(cx, |a, cx| a.send_results(&id, cx))),
        "part" => act(cx, &|shell, window, cx| {
            let part = shell.agents.read(cx).parts_there(&id).remove(1);
            shell.select_session(&part, window, cx)
        }),
        "archive" => {
            lines(&dirs[0], "refund.ts", 51);
            split_git(&dirs[0], &["add", "-A"]);
            split_git(&dirs[0], &["commit", "-qm", "Refunds"]);
            split_git(folder, &["merge", "-q", "agent/refund-endpoint"]);
            lines(&dirs[2], "orders.md", 29);
            act(cx, &|shell, window, cx| {
                shell.archive_parts(&id, window, cx)
            });
        }
        "lead" => act(cx, &|shell, window, cx| {
            shell.mark_session_done(&id, window, cx)
        }),
        _ => {}
    }
    for _ in 0..80 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(50));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The messages of `Diagrams.dc.html` in a session of the fake agent.
fn sample_diagrams(
    shell: &mut Shell,
    query: &str,
    folder: std::path::PathBuf,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<Shell>,
) {
    use coris_agent::{OutgoingMessage, Update};
    let text = match query {
        "mistakes" => {
            "```mermaid\nflowchart TD\n  A[Refund request] --> B{Amount left?}\n  B --yes-> C[Call provider\n```\n\n\
             ```mermaid\nmindmap\n  root((Refunds))\n```\n"
        }
        "nested" => {
            "1. A step with a diagram:\n\n   ```mermaid\n   flowchart LR\n     A[Refund] --> B{Left?}\n   ```\n\n\
             2. The next step.\n\n> A quote:\n>\n> ```mermaid\n> sequenceDiagram\n>   A->>B: Ask\n> ```\n"
        }
        _ => {
            "The handler checks the amount, then asks the payment module:\n\n\
             ```mermaid\n---\ntitle: Refund rules\n---\nflowchart TD\n  A[Refund request] --> B{Amount left?}\n\
             \x20 B -->|yes| C[Call provider]\n  B -->|no| D[Answer 422]\n  C --> E[Save refund]\n```\n\n\
             The calls, in order:\n\n\
             ```mermaid\nsequenceDiagram\n  participant H as orders.rs\n  participant P as payments.rs\n\
             \x20 participant S as Provider\n  H->>P: refund(order, amount)\n  P->>S: POST /refunds\n\
             \x20 S-->>P: refund id\n  P-->>H: Refund\n```\n\nNothing else changes.\n"
        }
    };
    let composer = shell.new_composer("Fake", window, cx);
    let start = crate::agent_sessions::StartSession {
        agent_id: "fake".into(),
        folder: folder.clone(),
        workdir: coris_agent::SessionWorkdir::Project(folder.clone()),
        run_mode: coris_agent::RunMode::Chat,
        task: String::new(),
        attachments: Vec::new(),
        setup: None,
        attempt: None,
        choices: Vec::new(),
        folders: Vec::new(),
        part: None,
    };
    let agents = shell.agents.clone();
    let id = agents
        .update(cx, |a, cx| a.start(start, composer, cx))
        .expect("the fake agent starts");
    agents.update(cx, |a, cx| {
        let s = a.session_mut(&id).expect("just started");
        let ask = "How does a refund move through the services?";
        s.conversation
            .apply(Update::UserPrompt(OutgoingMessage::text(ask)));
        s.conversation.apply(Update::Accepted);
        s.conversation.apply(match query {
            "plan" => Update::PlanText {
                id: "p".into(),
                text: format!("# Partial refunds\n\n{text}"),
            },
            _ => Update::AgentChunk {
                text: text.into(),
                message_id: Some("m1".into()),
            },
        });
        s.info.title = "Refund flow".into();
        s.list.reset(s.conversation.entries().len() + 1);
        cx.notify();
    });
    match query {
        "tab" => {
            let block = coris_project::diagram::blocks(text).remove(0);
            let place = crate::diagrams::Place::Message {
                session: id,
                row: 1,
            };
            let spot = crate::diagrams::Spot::new(place, block.range.start, &block.source);
            shell.open_diagram(&spot, &block.source.into(), "Refund rules", window, cx);
        }
        "plan" => {
            let agents = agents.read(cx);
            let s = agents.session(&id).expect("just started");
            let at = s.conversation.newest_plan().expect("a plan").1.at;
            shell.open_plan(&id, at, cx);
        }
        "preview" => shell.open_file_preview(folder.join("README.md"), window, cx),
        _ => {}
    }
}

/// One dialog of `Dialogs.dc.html`, with the design's sample content.
fn sample_dialog(name: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    use crate::dialog;
    let nothing: dialog::Action = std::rc::Rc::new(|_, _| {});
    match name {
        "info" => dialog::info(
            dialog::Info {
                title: "Claude Code was updated".into(),
                lines: vec![
                    "Version 2.4 is installed. Sessions that are already running keep \
                     the old version until you restart them."
                        .into(),
                ],
                primary: ("Restart 2 sessions".into(), nothing),
                later: Some("Later".into()),
            },
            window,
            cx,
        ),
        "confirm" => dialog::confirm(
            dialog::Confirm {
                title: "Switch to main while an agent is running?".into(),
                body: "The session \u{201c}Add refund endpoint\u{201d} is working on \
                       agent/refund in this folder. Switching pauses it."
                    .into(),
                confirm: "Pause and switch".into(),
                dont_ask: true,
                on_confirm: std::rc::Rc::new(|_, _, _| {}),
            },
            window,
            cx,
        ),
        // The two of `CommandLine.dc.html` (`058`).
        "install-command" => dialog::install_command(
            "/usr/local/bin/coris".into(),
            std::rc::Rc::new(|_, _, _| {}),
            window,
            cx,
        ),
        "replace-command" => dialog::replace_command(
            "/usr/local/bin/coris".into(),
            "~/Downloads/Coris.app".into(),
            "/Applications/Coris.app".into(),
            std::rc::Rc::new(|_, _, _| {}),
            window,
            cx,
        ),
        // The design's own example (language servers) belongs to another
        // spec; this is the warning that exists.
        "warning" => dialog::run_task("make deploy".into(), "infra".into(), nothing, window, cx),
        "destructive" => dialog::destructive(
            dialog::Destructive {
                title: "Discard changes in 3 files?".into(),
                names: vec![
                    "models.rs,".into(),
                    "mod.rs".into(),
                    "and Cargo.toml".into(),
                ],
                consequence: "go back to the last commit. This can\u{2019}t be undone.".into(),
                confirm: "Discard 3 files".into(),
                on_confirm: nothing,
                typed: None,
            },
            window,
            cx,
        ),
        "typed" => dialog::destructive(
            dialog::Destructive {
                title: "Delete worktree and branch?".into(),
                names: Vec::new(),
                consequence: "The worktree of \u{201c}Upgrade axum\u{201d} has 2 commits that \
                              are not merged. They are deleted with the branch."
                    .into(),
                confirm: "Delete branch".into(),
                on_confirm: nothing,
                typed: Some("agent/axum-up".into()),
            },
            window,
            cx,
        ),
        "error" | "error-open" => dialog::failure(
            dialog::Failure {
                title: "Push was rejected".into(),
                message: "The remote has commits that agent/refund does not. Pull first, \
                          then push again."
                    .into(),
                details: " ! [rejected]  agent/refund -> agent/refund\n   (non-fast-forward)\n\
                          hint: Updates were rejected because the tip\n\
                          hint: of your branch is behind its remote."
                    .into(),
                next: Some(("Pull and retry".into(), nothing)),
            },
            window,
            cx,
        ),
        "unsaved" => dialog::save_changes(
            dialog::SaveChanges {
                title: "Save changes to orders.rs?".into(),
                body: "You have unsaved edits in this tab. They are lost if you close it \
                       without saving."
                    .into(),
                save: "Save".into(),
                on_save: nothing.clone(),
                on_discard: nothing,
            },
            window,
            cx,
        ),
        "permission" => dialog::agent_permission(
            dialog::AgentPermission {
                title: "Codex wants to run a command".into(),
                session: "Fix flaky cart test".into(),
                folder: "web".into(),
                detail: Some("cargo sqlx migrate run".into()),
                on_open: nothing.clone(),
                on_deny: Some(nothing.clone()),
                on_allow: Some(nothing),
            },
            window,
            cx,
        ),
        other => panic!("no dialog named {other}"),
    }
}

/// One banner of each place of `Notifications.dc.html`, in a 400 wide
/// column: region and panel banners have no state in the app yet (`013`).
struct SampleBanners;

impl gpui_kit::Render for SampleBanners {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl gpui_kit::IntoElement {
        use gpui_kit::{ParentElement as _, Styled as _};

        use crate::banner::{Banner, Place, Tone, render};
        let banner = |id, place, tone, text: &str, action: &str| Banner {
            place,
            tone,
            action: Some((action.into(), std::rc::Rc::new(|_, _| {}))),
            dismiss: Some(std::rc::Rc::new(|_, _| {})),
            ..Banner::warning(id, text.into())
        };
        gpui_kit::div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_8))
            .bg(theme::color(theme::PANEL))
            .child(render(&banner(
                "banner-window",
                Place::Window,
                Tone::Info,
                "Coris 0.2.0 is ready to install",
                "Restart to update",
            )))
            .child(render(&banner(
                "banner-region",
                Place::Region,
                Tone::Warning,
                "This session\u{2019}s worktree was removed outside Coris",
                "Recreate worktree",
            )))
            .child(render(&banner(
                "banner-panel",
                Place::Panel,
                Tone::Warning,
                "1 merge conflict",
                "Resolve",
            )))
    }
}

fn banners(out: &Path) {
    let mut cx = VisualTestAppContext::with_asset_source(
        gpui_kit::platform::current_platform(false),
        Arc::new(assets::Assets),
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        Fonts::install(cx);
        apply_theme(&Default::default(), cx);
    });
    let window = cx
        .open_offscreen_window(size(px(400.), px(160.)), |window, cx| {
            let view = cx.new(|_| SampleBanners);
            cx.new(|cx| Root::new(view, window, cx))
        })
        .expect("an off-screen window");
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .expect("the window is open");
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).expect("a screenshot");
    image.save(out).expect("the screenshot is written");
}
