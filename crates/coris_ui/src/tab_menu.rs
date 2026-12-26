//! The menu a right-click on a file or diff tab opens (`018` User Story 7,
//! `057` FR-003): close items, the path items, Reveal in Explorer and the
//! editor group items (`011` US4) and Pin (FR-019).

use std::path::PathBuf;
use std::rc::Rc;

use coris_workspace::groups::Side;
use coris_workspace::palette::binding_label;
use gpui_kit::{
    AnyElement, ClickEvent, ClipboardItem, Context, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, Pixels, Point, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, anchored, deferred, div, px,
};

use crate::diff_view::{DiffId, DiffKey};
use crate::editor::DocId;
use crate::graph_view::menu_item;
use crate::theme::{self, color, size};
use crate::{CenterTab, RightTab, Shell};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Close,
    CloseOthers,
    CloseRight,
    CloseSaved,
    CloseAll,
    CopyPath,
    CopyRelativePath,
    /// The file's page on its git remote, at the selected lines (`057`).
    CopyRemoteUrl,
    Reveal,
    /// Pin, or Unpin on a pinned tab.
    Pin,
    SplitRight,
    SplitLeft,
    SplitDown,
    MoveToOtherGroup,
}

/// The items in the design's order, by group.
const ITEMS: [&[Item]; 4] = [
    &[
        Item::Close,
        Item::CloseOthers,
        Item::CloseRight,
        Item::CloseSaved,
        Item::CloseAll,
    ],
    &[
        Item::CopyPath,
        Item::CopyRelativePath,
        Item::CopyRemoteUrl,
        Item::Reveal,
    ],
    &[Item::Pin],
    &[
        Item::SplitRight,
        Item::SplitLeft,
        Item::SplitDown,
        Item::MoveToOtherGroup,
    ],
];

impl Item {
    fn label(self, pinned: bool) -> &'static str {
        match self {
            Item::Pin if pinned => "Unpin",
            Item::Pin => "Pin",
            Item::Close => "Close",
            Item::CloseOthers => "Close Others",
            Item::CloseRight => "Close to the Right",
            Item::CloseSaved => "Close Saved",
            Item::CloseAll => "Close All",
            Item::CopyPath => "Copy Path",
            Item::CopyRelativePath => "Copy Relative Path",
            Item::CopyRemoteUrl => "Copy Remote URL + Line",
            Item::Reveal => "Reveal in Explorer",
            Item::SplitRight => "Split Right",
            Item::SplitLeft => "Split Left",
            Item::SplitDown => "Split Down",
            Item::MoveToOtherGroup => "Move to Other Group",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Item::Close => "tab-menu-close",
            Item::CloseOthers => "tab-menu-close-others",
            Item::CloseRight => "tab-menu-close-right",
            Item::CloseSaved => "tab-menu-close-saved",
            Item::CloseAll => "tab-menu-close-all",
            Item::CopyPath => "tab-menu-copy-path",
            Item::CopyRelativePath => "tab-menu-copy-relative-path",
            Item::CopyRemoteUrl => "tab-menu-copy-remote-url",
            Item::Reveal => "tab-menu-reveal",
            Item::Pin => "tab-menu-pin",
            Item::SplitRight => "tab-menu-split-right",
            Item::SplitLeft => "tab-menu-split-left",
            Item::SplitDown => "tab-menu-split-down",
            Item::MoveToOtherGroup => "tab-menu-move-to-other-group",
        }
    }
}

/// The menu over the window, at the pointer, with a backdrop that closes it.
/// `pinned` is whether the tab it was opened on is pinned. A diff tab has no
/// Pin, and no path items when it shows a group of changes.
pub(crate) fn render(
    tab: CenterTab,
    at: Point<Pixels>,
    pinned: bool,
    has_path: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let mut list = div()
        .id("tab-menu")
        .w(size(theme::TAB_MENU_WIDTH))
        .py(size(theme::SPACE_4))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_POPOVER))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND));
    let groups = ITEMS.iter().filter(|group| match group[0] {
        Item::CopyPath => has_path,
        Item::Pin => matches!(tab, CenterTab::File(_)),
        _ => true,
    });
    for (n, group) in groups.enumerate() {
        if n > 0 {
            list = list.child(
                div()
                    .h(px(1.))
                    .my(size(theme::SPACE_4))
                    .bg(color(theme::BORDER_STRONG)),
            );
        }
        // A diff tab's page on the remote is not the diffed text's.
        let shown = group
            .iter()
            .filter(|i| **i != Item::CopyRemoteUrl || matches!(tab, CenterTab::File(_)));
        for &item in shown {
            let keys = match item {
                Item::Close => binding_label(crate::editing::CLOSE_KEY),
                Item::SplitRight => binding_label(crate::split::SPLIT_KEY),
                _ => String::new(),
            };
            list = list.child(
                menu_item(item.id().into(), item.label(pinned).into(), false)
                    .gap(size(theme::SPACE_8))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(keys),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.tab_menu = None;
                        this.run_tab_item(tab, item, window, cx);
                        cx.notify();
                    }))
                    .test_support(),
            );
        }
    }
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("tab-menu-backdrop")
                .absolute()
                .inset_0()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_tab_menu(cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| this.close_tab_menu(cx)),
                )
                .test_support(),
        )
        .child(deferred(anchored().position(at).child(list.test_support())))
        .into_any_element()
}

impl Shell {
    pub(crate) fn open_tab_menu(
        &mut self,
        tab: CenterTab,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.tab_menu = Some((tab, at));
        cx.notify();
    }

    /// The file a tab shows: a file tab's path, or the file a diff tab
    /// compares; none for a diff of a group of changes.
    pub(crate) fn tab_path(&self, tab: CenterTab, cx: &gpui_kit::App) -> Option<PathBuf> {
        match tab {
            CenterTab::File(id) => self.editors.read(cx).doc(id).map(|d| d.path.clone()),
            CenterTab::Diff(id) => match &self.diffs.read(cx).tab(id)?.key {
                DiffKey::File { root, path, .. }
                | DiffKey::CommitFile { root, path, .. }
                | DiffKey::Compare { root, path, .. }
                | DiffKey::Texts { root, path, .. } => Some(root.join(path)),
                DiffKey::Group { .. } | DiffKey::Commit { .. } | DiffKey::Review { .. } => None,
            },
            _ => None,
        }
    }

    fn close_tab_menu(&mut self, cx: &mut Context<Self>) {
        self.tab_menu = None;
        cx.notify();
    }

    pub(crate) fn run_tab_item(
        &mut self,
        tab: CenterTab,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The close items act on the tabs of the menu's group, in the bar's
        // order: files, diffs, plans, outputs, then what folders bring.
        let group = self.groups.owner(&tab);
        let mut tabs: Vec<(CenterTab, bool)> = self
            .editors
            .read(cx)
            .docs()
            .iter()
            .map(|d| (CenterTab::File(d.id), d.pinned))
            .collect();
        tabs.extend(
            self.diff_tabs(cx)
                .into_iter()
                .map(|t| (CenterTab::Diff(t.id), false)),
        );
        tabs.extend(
            self.plan_tab_infos()
                .into_iter()
                .map(|t| (CenterTab::Plan(t.id), false)),
        );
        tabs.extend(
            self.diagram_tabs
                .iter()
                .map(|t| (CenterTab::Diagram(t.id), false)),
        );
        tabs.extend(
            self.results_tabs
                .iter()
                .map(|(id, _)| (CenterTab::Results(*id), false)),
        );
        tabs.extend(
            self.output_tabs(cx)
                .into_iter()
                .map(|t| (CenterTab::TaskOutput(t.id), false)),
        );
        tabs.extend(
            self.contents_tabs()
                .into_iter()
                .map(|t| (CenterTab::Contents(t.id), false)),
        );
        tabs.retain(|(t, _)| self.group_owns(group, *t));
        let pinned = tabs.iter().any(|(t, p)| *t == tab && *p);
        let path = self.tab_path(tab, cx);
        let at = tabs.iter().position(|(t, _)| *t == tab).unwrap_or(0);
        // Close Others, Close to the Right and Close All spare pinned tabs.
        let unpinned = |tabs: &[(CenterTab, bool)]| -> Vec<CenterTab> {
            tabs.iter()
                .filter(|(t, pinned)| !pinned && *t != tab)
                .map(|(t, _)| *t)
                .collect()
        };
        let closing: Vec<CenterTab> = match item {
            Item::Close => vec![tab],
            Item::CloseOthers => unpinned(&tabs),
            Item::CloseRight => unpinned(&tabs[(at + 1).min(tabs.len())..]),
            Item::CloseAll => {
                let mut all = unpinned(&tabs);
                if !pinned {
                    all.push(tab);
                }
                all
            }
            Item::Pin => {
                if let CenterTab::File(id) = tab {
                    self.editors
                        .update(cx, |editors, cx| editors.set_pinned(id, !pinned, cx));
                }
                return;
            }
            Item::CloseSaved => {
                // A diff holds nothing unsaved (`021`).
                let editors = self.editors.read(cx);
                tabs.into_iter()
                    .map(|(t, _)| t)
                    .filter(|t| !matches!(t, CenterTab::File(d) if editors.is_modified(*d)))
                    .collect()
            }
            Item::CopyPath => {
                if let Some(path) = path {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
                }
                return;
            }
            Item::CopyRelativePath => {
                if let Some(path) = path {
                    let rel = self.workspace.relative_path(&path).unwrap_or(&path);
                    cx.write_to_clipboard(ClipboardItem::new_string(rel.display().to_string()));
                }
                return;
            }
            Item::SplitRight | Item::SplitLeft | Item::SplitDown => {
                let side = match item {
                    Item::SplitLeft => Side::Left,
                    Item::SplitDown => Side::Down,
                    _ => Side::Right,
                };
                self.split_tab(tab, side, window, cx);
                return;
            }
            Item::MoveToOtherGroup => {
                self.move_tab_to_other_group(tab, window, cx);
                return;
            }
            Item::CopyRemoteUrl => {
                if let CenterTab::File(id) = tab {
                    self.copy_remote_url(id, window, cx);
                }
                return;
            }
            Item::Reveal => {
                if let Some(path) = path
                    && self.files.update(cx, |files, cx| files.reveal(&path, cx))
                {
                    self.right_hidden = false;
                    self.select_right(RightTab::Files, cx);
                }
                return;
            }
        };
        // When the active tab closes and the tab the menu was opened on
        // stays, that tab is shown next.
        let keep = (closing.contains(&self.center) && !closing.contains(&tab)).then_some(tab);
        let docs: Vec<DocId> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::File(d) => Some(*d),
                _ => None,
            })
            .collect();
        let diffs: Vec<DiffId> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::Diff(d) => Some(*d),
                _ => None,
            })
            .collect();
        let plans: Vec<_> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::Plan(p) => Some(*p),
                _ => None,
            })
            .collect();
        let diagrams: Vec<_> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::Diagram(d) => Some(*d),
                _ => None,
            })
            .collect();
        let results: Vec<_> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::Results(r) => Some(*r),
                _ => None,
            })
            .collect();
        let outputs: Vec<_> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::TaskOutput(o) => Some(*o),
                _ => None,
            })
            .collect();
        let contents: Vec<_> = closing
            .iter()
            .filter_map(|t| match t {
                CenterTab::Contents(c) => Some(*c),
                _ => None,
            })
            .collect();
        // Close All and Close Saved take the group's merge tabs too (`032`).
        let merges: Vec<_> = self
            .merge_tabs(cx)
            .into_iter()
            .filter(|m| self.group_owns(group, CenterTab::Merge(m.id)))
            .filter(|m| match item {
                Item::CloseAll => true,
                Item::CloseSaved => !m.dirty,
                _ => false,
            })
            .map(|m| m.id)
            .collect();
        self.resolve_unsaved(
            docs.clone(),
            Rc::new(move |this, window, cx| {
                for doc in &docs {
                    this.close_doc(*doc, cx);
                }
                for diff in &diffs {
                    this.close_diff(*diff, cx);
                }
                for plan in &plans {
                    this.close_plan_tab(*plan, cx);
                }
                for diagram in &diagrams {
                    this.close_diagram_tab(*diagram, cx);
                }
                for results in &results {
                    this.close_results_tab(*results, cx);
                }
                for output in &outputs {
                    this.close_task_output(*output, cx);
                }
                for contents in &contents {
                    this.close_contents(*contents, window, cx);
                }
                match keep {
                    Some(CenterTab::File(id)) => this.select_doc(id, window, cx),
                    Some(tab) => this.select_center(tab, cx),
                    None => {}
                }
                this.request_close_merges(merges.clone(), window, cx);
            }),
            window,
            cx,
        );
    }
}
