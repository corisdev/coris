//! Puts a list of results into a message box (`specs/080-search-results-out`
//! US1, US2): of the session in the Chat tab, else of New session. The text
//! is `coris_project::listing`'s; the user sends it.

use coris_agent::SessionWorkdir;
use coris_project::listing::{Listing, Reader, quoted};
use gpui_kit::{App, Context, Window};

use crate::editor::canonical;
use crate::{Shell, tasking};

impl Shell {
    /// "Send to agent" on a list, or on a folder or file of it.
    pub(crate) fn send_results(
        &mut self,
        listing: &Listing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if listing.is_empty() {
            return;
        }
        if let Some(id) = self.agents.read(cx).selected_id().cloned() {
            let message = listing.message(&self.results_reader(listing, cx));
            self.add_to_composer(&id, message, window, cx);
            return;
        }
        let folder = &listing.folders[listing.files[0].0].1;
        let folder = (!listing.has_many_folders()).then(|| folder.clone());
        self.open_draft(folder, window, cx);
        let Some(draft) = self.draft.clone() else {
            return;
        };
        let draft = draft.read(cx);
        let reader = Reader {
            folders: (draft.folders.get(draft.folder))
                .map(|f| f.root.clone())
                .into_iter()
                .collect(),
            elsewhere: Vec::new(),
        };
        let task = draft.task.clone();
        tasking::append(&task, listing.message(&reader), window, cx);
    }

    /// Paths and the place of the lines as the selected session sees them.
    fn results_reader(&self, listing: &Listing, cx: &App) -> Reader {
        let agents = self.agents.read(cx);
        let Some(session) = agents.selected() else {
            return Reader::default();
        };
        let info = &session.info;
        let mut reader = Reader {
            folders: vec![info.folder.clone()],
            elsewhere: Vec::new(),
        };
        let SessionWorkdir::Worktree { worktree, .. } = &info.workdir else {
            return reader;
        };
        // The worktree can be a folder of the workspace itself.
        reader.folders.insert(0, worktree.clone());
        let mut seen = Vec::new();
        for (folder, _) in &listing.files {
            if seen.contains(folder) {
                continue;
            }
            seen.push(*folder);
            let (name, root) = &listing.folders[*folder];
            if !canonical(root).starts_with(canonical(worktree)) {
                let branch = self.branch_of(root, cx);
                reader.elsewhere.push((name.clone(), branch));
            }
        }
        reader
    }

    /// The branch of the repository a folder is in, as the Changes view has
    /// it.
    fn branch_of(&self, folder: &std::path::Path, cx: &App) -> Option<String> {
        let folder = canonical(folder);
        let repos = self.git.read(cx).repos.iter();
        let repo = repos
            .filter(|repo| folder.starts_with(&repo.root))
            .max_by_key(|repo| repo.root.components().count())?;
        Some(repo.status.as_ref()?.head.label().to_owned())
    }

    /// "Send to Agent" on one match: a mention of its line, as from
    /// PROBLEMS, then the line as quoted text (US2.2).
    pub(crate) fn send_match(
        &mut self,
        listing: &Listing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(line) = listing.files.first().and_then(|(_, f)| f.matches.first()) else {
            return;
        };
        let number = line.line + 1;
        // The space at the end: a line that ends in "@name" opens no menu.
        let tail = match line.text.trim() {
            "" => " ".to_owned(),
            text => format!(" {} ", quoted(text)),
        };
        let path = listing.path(0);
        self.mention_in_chat(path, Some(number..=number), &tail, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use coris_agent::testing::{Script, Step};
    use coris_agent::{Entry, SessionId, SessionState};
    use gpui_kit::component::input::TextareaState;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{Entity, Focusable as _, Role, TestAppContext};

    use super::*;
    use crate::CenterTab;
    use crate::agent_sessions::window_tests as agent;
    use crate::edit_commands::tests::{act, can, press, run};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::searching::SendResultsToAgent;

    fn sample(proj: &std::path::Path) {
        agent::repo(proj);
        write(proj, "a.rs", "let foo = 1;\n  foo(); // ask @bob\n");
        write(proj, "src/b.rs", "fn Foo() {}\nfoo\n");
    }

    const ALL: &str = "```\na.rs\n1: let foo = 1;\n2: foo(); // ask @bob\nsrc/b.rs\n1: fn Foo() {}\n2: foo\n```\n";

    /// A session of an agent that holds its turn at "hold", in the Chat tab.
    fn session(cx: &mut TestAppContext) -> (Opened, SessionId) {
        let script = Script::new()
            .on_prompt("hold", vec![Step::say("a1", &["one"]), Step::WaitCancel])
            .on_prompt("*", vec![Step::say("", &["ok"])]);
        let o = agent::open_with(cx, script, "", sample);
        let id = agent::start(cx, &o, "");
        agent::wait_idle(cx, &o, &id);
        (o, id)
    }

    fn composer(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Entity<TextareaState> {
        let agents = agent::agents(cx, o);
        cx.update(|cx| agents.read(cx).session(id).unwrap().composer.clone())
    }

    fn text(cx: &mut TestAppContext, input: &Entity<TextareaState>) -> String {
        cx.update(|cx| input.read(cx).value().to_string())
    }

    fn draft(cx: &mut TestAppContext, o: &Opened) -> Entity<TextareaState> {
        cx.update(|cx| {
            let draft = o.shell.read(cx).draft.clone().expect("a draft");
            draft.read(cx).task.clone()
        })
    }

    fn set(cx: &mut TestAppContext, o: &Opened, input: &Entity<TextareaState>, text: &str) {
        let text = text.to_owned();
        with(cx, o.window, |w, cx| {
            input.update(cx, |input, cx| input.set_value(text, w, cx))
        });
    }

    fn search(cx: &mut TestAppContext, o: &Opened, query: &str) {
        click(cx, o.window, "right-tab-Search");
        act(cx, o, |s, w, cx| {
            s.search.update(cx, |p, cx| p.set_query(query, w, cx))
        });
        cx.executor().advance_clock(crate::search::DEBOUNCE);
        agent::wait_until(cx, "the search", |cx| {
            cx.update(|cx| o.shell.read(cx).search.read(cx).has_listing())
        });
    }

    fn sent(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> usize {
        let entries = agent::entries(cx, o, id);
        let user = entries.iter().filter(|e| matches!(e, Entry::User { .. }));
        user.count()
    }

    fn items(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, _| {
            let items = w.find_all_by_role(Role::MenuItem);
            let label = |i: &gpui_kit::test::ElementSnapshot| i.label().unwrap_or("").to_owned();
            items.iter().map(label).collect()
        })
    }

    /// Picks an item of the open menu by the keys.
    fn pick(cx: &mut TestAppContext, o: &Opened, item: &str) {
        let at = items(cx, o).iter().position(|i| i == item).expect("item");
        for _ in 0..=at {
            press(cx, o, "down");
        }
        press(cx, o, "enter");
    }

    /// US1.1, US1.2, SC-004: after what was typed, with the focus, and
    /// nothing is sent or attached.
    #[gpui_kit::test]
    fn the_list_goes_after_the_typed_text_and_is_not_sent(cx: &mut TestAppContext) {
        let (o, id) = session(cx);
        let input = composer(cx, &o, &id);
        set(cx, &o, &input, "Move these.\n");
        search(cx, &o, "foo");
        click(cx, o.window, "search-send-to-agent");
        let head = "Results for \u{201c}foo\u{201d}: 4 in 2 files\n\n";
        assert_eq!(text(cx, &input), format!("Move these.\n\n{head}{ALL}"));
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Chat);
        with(cx, o.window, |w, cx| {
            assert!(input.focus_handle(cx).is_focused(w));
            let end = input.read(cx).value().len();
            assert_eq!(input.read(cx).selected_range(), end..end);
        });
        assert_eq!(sent(cx, &o, &id), 0);
        let agents = agent::agents(cx, &o);
        cx.update(|cx| {
            let session = agents.read(cx).session(&id).unwrap();
            assert!(session.attachments.is_empty());
        });
        // The text goes on after the block.
        with(cx, o.window, |w, cx| w.input("Now", cx));
        assert!(text(cx, &input).ends_with("```\nNow"));
    }

    /// US1.3: the options are in the first line.
    #[gpui_kit::test]
    fn the_first_line_says_what_was_searched(cx: &mut TestAppContext) {
        let (o, id) = session(cx);
        search(cx, &o, "foo");
        click(cx, o.window, "search-case");
        click(cx, o.window, "search-word");
        agent::wait_until(cx, "the search", |cx| {
            cx.update(|cx| o.shell.read(cx).search.read(cx).has_listing())
        });
        click(cx, o.window, "search-send-to-agent");
        let input = composer(cx, &o, &id);
        let text = text(cx, &input);
        let first = text.lines().next().unwrap();
        let expected = "Results for \u{201c}foo\u{201d} (match case, whole word): 3 in 2 files";
        assert_eq!(first, expected);
    }

    /// US1.4: without a session it starts one, on the folder of the results.
    #[gpui_kit::test]
    fn without_a_session_the_list_goes_into_a_new_one(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        search(cx, &o, "foo");
        assert!(can(cx, &o, &SendResultsToAgent));
        run(cx, &o, SendResultsToAgent);
        assert!(present(cx, o.window, "new-session-draft"));
        let input = draft(cx, &o);
        assert!(text(cx, &input).ends_with(ALL));

        // One match is text there, with the path in the folder.
        set(cx, &o, &input, "");
        right_click(cx, o.window, "search-match-proj-src/b.rs-1");
        pick(cx, &o, "Send to Agent");
        assert_eq!(text(cx, &input), "@src/b.rs:2 `foo` ");
    }

    /// Edge case: a folder the draft is not for keeps its full path; the
    /// rows of a directory of the tree can be sent.
    #[gpui_kit::test]
    fn results_of_two_folders_and_of_a_directory(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        let more = o.dir.path().join("more");
        write(&more, "deep/x.rs", "foo\n");
        act(cx, &o, |s, w, cx| {
            let mut workspace = s.workspace.clone();
            workspace.add_folder(more.clone()).unwrap();
            s.open_workspace(workspace, w, cx);
        });
        cx.run_until_parked();
        search(cx, &o, "foo");
        click(cx, o.window, "search-send-to-agent");
        let input = draft(cx, &o);
        let all = text(cx, &input);
        assert!(all.contains("5 in 3 files"), "{all}");
        let folder = cx.update(|cx| {
            let draft = o.shell.read(cx).draft.clone().unwrap();
            let draft = draft.read(cx);
            draft.folders[draft.folder].root.clone()
        });
        let (near, far) = match folder.ends_with("proj") {
            true => ("\na.rs\n", more.join("deep/x.rs")),
            false => ("\ndeep/x.rs\n", o.dir.path().join("proj/a.rs")),
        };
        assert!(all.contains(near), "{all}");
        assert!(all.contains(&far.display().to_string()), "{all}");

        click(cx, o.window, "search-view-tree");
        set(cx, &o, &input, "");
        right_click(cx, o.window, "search-dir-more-deep");
        assert_eq!(items(cx, &o), ["Send to Agent", "Copy", "Dismiss"]);
        pick(cx, &o, "Send to Agent");
        let one = text(cx, &input);
        assert!(
            one.contains("1 in 1 file") && one.contains("deep/x.rs\n1: foo"),
            "{one}"
        );
    }

    /// US1.5, SC-003: what does not fit is counted.
    #[gpui_kit::test]
    fn a_long_list_is_cut_and_says_so(cx: &mut TestAppContext) {
        let (o, id) = session(cx);
        let line = format!("needle {}\n", "x".repeat(90));
        write(&o.proj(), "long.txt", &line.repeat(400));
        search(cx, &o, "needle");
        click(cx, o.window, "search-send-to-agent");
        let input = composer(cx, &o, &id);
        let text = text(cx, &input);
        assert!(text.len() <= coris_project::listing::MESSAGE_BYTES);
        let kept = text.lines().filter(|l| l.contains(": needle")).count();
        let rest = format!("\u{2026} and {} more in 1 file\n", 400 - kept);
        assert!(kept > 0 && text.ends_with(&rest), "{kept}");
    }

    /// Edge case: a session in its own worktree is told where the lines are
    /// from; the paths stay those of the folder.
    #[gpui_kit::test]
    fn a_session_in_a_worktree_is_told_where_the_lines_are_from(cx: &mut TestAppContext) {
        let (o, id) = session(cx);
        agent::wait_until(cx, "the branch", |cx| {
            let proj = o.proj();
            cx.update(|cx| o.shell.read(cx).branch_of(&proj, cx).is_some())
        });
        let agents = agent::agents(cx, &o);
        let (project, worktree) = (o.proj(), o.dir.path().join("tree"));
        std::fs::create_dir_all(&worktree).unwrap();
        let work_in = |cx: &mut TestAppContext, worktree| {
            let project = project.clone();
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    a.session_mut(&id).unwrap().info.workdir = SessionWorkdir::Worktree {
                        project,
                        worktree,
                        branch: "agent/fix".into(),
                        base: "main".into(),
                    }
                })
            });
        };
        work_in(cx, worktree);
        let branch = cx.update(|cx| o.shell.read(cx).branch_of(&project, cx).unwrap());
        search(cx, &o, "foo");
        click(cx, o.window, "search-send-to-agent");
        let input = composer(cx, &o, &id);
        let text = text(cx, &input);
        let second = text.lines().nth(1).unwrap();
        let expected = format!("From proj on {branch}, not from this worktree; lines may differ");
        assert_eq!(second, expected);
        assert!(text.ends_with(ALL));

        // Results of the worktree itself need no such line.
        work_in(cx, project.clone());
        set(cx, &o, &input, "");
        click(cx, o.window, "search-send-to-agent");
        let sent = cx.update(|cx| input.read(cx).value().to_string());
        assert!(!sent.contains("From proj"), "{sent}");
        assert!(sent.ends_with(ALL));
    }

    /// The links and the command wait for the end of the search, and a turn
    /// that runs does not matter (US1, edge cases).
    #[gpui_kit::test]
    fn a_running_search_sends_nothing_and_a_running_turn_can_get_a_list(cx: &mut TestAppContext) {
        let (o, id) = session(cx);
        assert!(!can(cx, &o, &SendResultsToAgent));
        agent::send(cx, &o, &id, "hold");
        agent::wait_until(cx, "the turn", |cx| {
            agent::state(cx, &o, &id) == SessionState::Running
        });
        search(cx, &o, "foo");
        let panel = cx.update(|cx| o.shell.read(cx).search.clone());
        let input = composer(cx, &o, &id);
        cx.update(|cx| panel.update(cx, |p, cx| p.set_searched(false, cx)));
        assert_eq!(
            label(cx, o.window, "search-summary"),
            "4 results in 2 files\u{2026}"
        );
        click(cx, o.window, "search-send-to-agent");
        assert!(!can(cx, &o, &SendResultsToAgent));
        assert_eq!(text(cx, &input), "");
        right_click(cx, o.window, "search-file-proj-a.rs");
        assert_eq!(items(cx, &o).len(), 4);
        press(cx, &o, "escape");

        cx.update(|cx| panel.update(cx, |p, cx| p.set_searched(true, cx)));
        click(cx, o.window, "search-send-to-agent");
        assert!(text(cx, &input).ends_with(ALL));
        assert_eq!(sent(cx, &o, &id), 1, "only the message of the turn");

        // No results, no link.
        act(cx, &o, |s, w, cx| {
            s.search
                .update(cx, |p, cx| p.set_query("nothing like it", w, cx))
        });
        cx.executor().advance_clock(crate::search::DEBOUNCE);
        agent::wait_until(cx, "the end of the search", |cx| {
            label(cx, o.window, "search-summary") == "No results"
        });
        assert!(!present(cx, o.window, "search-send-to-agent"));
        assert!(!can(cx, &o, &SendResultsToAgent));
    }

    /// US2.1–2.4: one match, then a file; the mention of the match stays a
    /// mention, and a dismissed row is not sent.
    #[gpui_kit::test]
    fn a_row_sends_what_is_under_it(cx: &mut TestAppContext) {
        let (o, id) = session(cx);
        let input = composer(cx, &o, &id);
        search(cx, &o, "foo");
        right_click(cx, o.window, "search-match-proj-a.rs-1");
        assert_eq!(items(cx, &o), ["Open", "Send to Agent", "Copy", "Dismiss"]);
        pick(cx, &o, "Send to Agent");
        let one = "@a.rs:2 `foo(); // ask @bob` ";
        assert_eq!(text(cx, &input), one);
        assert_eq!(cx.update(|cx| input.read(cx).tokens().len()), 1);
        assert!(!present(cx, o.window, "mention-menu"));

        right_click(cx, o.window, "search-match-proj-a.rs-0");
        pick(cx, &o, "Dismiss");
        right_click(cx, o.window, "search-file-proj-a.rs");
        pick(cx, &o, "Send to Agent");
        let file = "Results for \u{201c}foo\u{201d}: 1 in 1 file\n\n```\na.rs\n2: foo(); // ask @bob\n```\n";
        assert_eq!(text(cx, &input), format!("{}\n\n{file}", one.trim_end()));
        assert_eq!(cx.update(|cx| input.read(cx).tokens().len()), 1);
        assert_eq!(sent(cx, &o, &id), 0);
    }

    /// FR-010: the menu of each kind of row, by the keys too, and Copy.
    #[gpui_kit::test]
    fn the_menu_of_a_row_opens_and_copies(cx: &mut TestAppContext) {
        let o = open_proj(cx, sample);
        search(cx, &o, "foo");
        let copied = |cx: &mut TestAppContext| {
            cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
                .unwrap()
        };
        right_click(cx, o.window, "search-folder-proj");
        assert_eq!(items(cx, &o), ["Send to Agent", "Copy", "Dismiss"]);
        pick(cx, &o, "Copy");
        assert!(copied(cx).ends_with(ALL));

        // From the list by the keys: down to a.rs and its first match.
        press(cx, &o, "down");
        press(cx, &o, "down");
        press(cx, &o, "shift-f10");
        assert_eq!(items(cx, &o).len(), 4);
        pick(cx, &o, "Copy");
        assert_eq!(copied(cx), "a.rs:1: let foo = 1;");

        right_click(cx, o.window, "search-file-proj-a.rs");
        pick(cx, &o, "Open");
        let active = cx.update(|cx| o.shell.read(cx).active_path(cx)).unwrap();
        assert_eq!(active.file_name().unwrap(), "a.rs");
    }
}
