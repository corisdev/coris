//! What the shell does with the Search tab (`specs/010-search`): feed it the
//! folders, open a match in the editor, and the keys that reach it.

use coris_project::search::{Folder, seed};
#[cfg(target_os = "macos")]
use gpui_kit::component::input::Replace;
use gpui_kit::component::input::Search;
use gpui_kit::{App, Context, Focusable as _, KeyBinding, Window, actions};

use crate::editing::CONTEXT;
use crate::editor::DocId;
use crate::git_panel::unique_names;
use crate::graph_view::FIND_KEY as FIND_IN_TAB_KEY;
use crate::menus::ReplaceInFiles;
use crate::results_tab;
use crate::search::OpenMatch;
use crate::{CenterTab, RightTab, Shell};

actions!(
    search,
    [
        FindInWorkspace,
        NextMatch,
        PreviousMatch,
        ReplaceAll,
        ReplaceSelected,
        DismissSelected,
        UndoFilesChange,
        NewSearchEditor,
        OpenResultsInEditor,
        SendResultsToAgent
    ]
);

/// The Search view, and its list (`072` R9).
pub(crate) const PANEL_CONTEXT: &str = "SearchPanel";
pub(crate) const LIST_CONTEXT: &str = "SearchList";

/// Replace in Files, Replace All, Replace on a row (also as GPUI reports the
/// chord) and Dismiss.
#[cfg(target_os = "macos")]
const REPLACE_KEYS: [&str; 5] = [
    "cmd-shift-h",
    "cmd-alt-enter",
    "cmd-!",
    "cmd-shift-1",
    "cmd-backspace",
];
#[cfg(not(target_os = "macos"))]
const REPLACE_KEYS: [&str; 5] = [
    "ctrl-shift-h",
    "ctrl-alt-enter",
    "ctrl-!",
    "ctrl-shift-1",
    "delete",
];

#[cfg(target_os = "macos")]
pub(crate) const FIND_KEY: &str = "cmd-shift-f";
#[cfg(not(target_os = "macos"))]
pub(crate) const FIND_KEY: &str = "ctrl-shift-f";

/// The input's own context, where the editor binds ⌘⇧F to Replace.
const INPUT: &str = "Input";

pub fn init(cx: &mut App) {
    let [in_files, all, selected, selected_shown, dismiss] = REPLACE_KEYS;
    cx.bind_keys([
        KeyBinding::new(in_files, ReplaceInFiles, Some(CONTEXT)),
        KeyBinding::new(in_files, ReplaceInFiles, Some(INPUT)),
        KeyBinding::new(all, ReplaceAll, Some(PANEL_CONTEXT)),
        KeyBinding::new(selected, ReplaceSelected, Some(PANEL_CONTEXT)),
        KeyBinding::new(selected_shown, ReplaceSelected, Some(PANEL_CONTEXT)),
        KeyBinding::new(dismiss, DismissSelected, Some(LIST_CONTEXT)),
    ]);
    // Find in a results tab (`080`), from its rows and from its fields.
    cx.bind_keys([
        KeyBinding::new(FIND_IN_TAB_KEY, Search, Some(results_tab::CONTEXT)),
        KeyBinding::new(FIND_IN_TAB_KEY, Search, Some("ResultsTab > Input")),
    ]);
    cx.bind_keys([
        KeyBinding::new(FIND_KEY, FindInWorkspace, Some(CONTEXT)),
        // From a file or any field it still searches the workspace (`037`);
        // replace in the file moves to ⌘⌥F, as in VS Code.
        KeyBinding::new(FIND_KEY, FindInWorkspace, Some(INPUT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-alt-f", Replace, Some(INPUT)),
        KeyBinding::new("f4", NextMatch, Some(CONTEXT)),
        KeyBinding::new("shift-f4", PreviousMatch, Some(CONTEXT)),
    ]);
}

impl Shell {
    /// Hands the search the folders it may cover, with each one's "Use
    /// ignore files in search".
    pub(crate) fn sync_search(&mut self, cx: &mut Context<Self>) {
        let names = unique_names(self.workspace.projects.iter().map(|p| p.name.as_str()));
        let folders = self
            .workspace
            .projects
            .iter()
            .zip(names)
            .filter(|(p, _)| p.available)
            .map(|(p, name)| Folder {
                name,
                root: p.root.clone(),
                hide_ignored: self.settings.resolve(Some(&p.root)).search.use_ignore_files,
            })
            .collect();
        self.search
            .update(cx, |search, cx| search.set_folders(folders, cx));
    }

    pub(crate) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    /// The preview tabs of group `ix`, which the next preview there replaces.
    pub(crate) fn preview_tabs(&self, ix: usize, cx: &App) -> Vec<DocId> {
        self.editors
            .read(cx)
            .docs()
            .iter()
            .filter(|d| d.preview_tab && self.group_owns(ix, CenterTab::File(d.id)))
            .map(|d| d.id)
            .collect()
    }

    /// Opens the file of a match with its matches highlighted: in the tab it
    /// is open in, else in the focused group's preview tab, as VS Code does.
    pub(crate) fn open_match(
        &mut self,
        found: OpenMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nav_sync(cx);
        let old = self.preview_tabs(self.groups.focused(), cx);
        let opened = self.editors.update(cx, |editors, cx| {
            editors.open_preview(&found.path, &old, window, cx)
        });
        let id = match opened {
            Ok(id) => id,
            Err(e) => {
                crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
                return;
            }
        };
        if found.keep {
            self.editors.update(cx, |e, cx| e.keep_open(id, cx));
        }
        self.select_doc(id, window, cx);
        self.editors.update(cx, |editors, cx| {
            editors.show_match(id, &found.matcher, found.line, found.column, window, cx)
        });
        self.record_place(cx);
    }

    pub(crate) fn find_in_workspace(
        &mut self,
        _: &FindInWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_search(window, cx);
    }

    /// Replace in Files (`072` US1.1): the same, with the Replace field shown.
    pub(crate) fn replace_in_files(
        &mut self,
        _: &ReplaceInFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search
            .update(cx, |search, _| search.replace_open = true);
        self.show_search(window, cx);
    }

    /// The selection or the word at the cursor of a focused file (`055`).
    pub(crate) fn search_seed(&self, regex: bool, window: &Window, cx: &App) -> Option<String> {
        let state = &self.editors.read(cx).doc(self.active_doc()?)?.state;
        let state = state.read(cx);
        if !state.focus_handle(cx).is_focused(window) {
            return None;
        }
        seed(&state.value(), state.selected_range(), regex)
    }

    fn show_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let regex = self.search.read(cx).regex();
        if let Some(text) = self.search_seed(regex, window, cx) {
            self.search
                .update(cx, |search, cx| search.set_query(&text, window, cx));
        }
        // A hidden sidebar comes back to show it.
        self.show_right(RightTab::Search, cx);
        self.focus_search(window, cx);
    }

    /// Whether the Search view has results of a search that ended (`080`).
    pub(crate) fn can_send_results(&self, cx: &App) -> Result<(), &'static str> {
        match self.search.read(cx).has_listing() {
            true => Ok(()),
            false => Err("no search results"),
        }
    }

    /// Send Search Results to Agent.
    pub(crate) fn send_search_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(listing) = self.search.read(cx).listing(None) {
            self.send_results(&listing, window, cx);
        }
    }

    pub(crate) fn next_match(&mut self, _: &NextMatch, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(true, cx);
    }

    pub(crate) fn previous_match(
        &mut self,
        _: &PreviousMatch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_match(false, cx);
    }

    /// F4 and Shift F4 go through the list used last: results or references.
    fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.steps_references(cx) {
            self.references.update(cx, |r, cx| r.step(forward, cx));
        } else {
            self.search.update(cx, |s, cx| s.step(forward, cx));
        }
    }

    /// The active file's cursor for the status bar.
    pub(crate) fn cursor_position(&self, cx: &App) -> Option<(u32, u32)> {
        let id = self.active_doc()?;
        self.editors.read(cx).position(id, cx)
    }
}
