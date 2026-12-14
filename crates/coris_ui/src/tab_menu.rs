//! The menu a right-click on a file tab opens (`018` User Story 7): close
//! items, the path items, Reveal in Explorer and the editor group items
//! (`011` US4) and Pin (FR-019).

use std::rc::Rc;

use coris_workspace::groups::Side;
use coris_workspace::palette::binding_label;
use gpui_kit::{
    AnyElement, ClickEvent, ClipboardItem, Context, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, Pixels, Point, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, anchored, deferred, div, px,
};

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
    &[Item::CopyPath, Item::CopyRelativePath, Item::Reveal],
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
/// `pinned` is whether the tab it was opened on is pinned.
pub(crate) fn render(
    id: DocId,
    at: Point<Pixels>,
    pinned: bool,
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
        .text_size(size(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND));
    for (n, group) in ITEMS.iter().enumerate() {
        if n > 0 {
            list = list.child(
                div()
                    .h(px(1.))
                    .my(size(theme::SPACE_4))
                    .bg(color(theme::BORDER_STRONG)),
            );
        }
        for &item in group.iter() {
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
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(keys),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.tab_menu = None;
                        this.run_tab_item(id, item, window, cx);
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
    pub(crate) fn open_tab_menu(&mut self, id: DocId, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.tab_menu = Some((id, at));
        cx.notify();
    }

    fn close_tab_menu(&mut self, cx: &mut Context<Self>) {
        self.tab_menu = None;
        cx.notify();
    }

    pub(crate) fn run_tab_item(
        &mut self,
        id: DocId,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (docs, pinned, path) = {
            let editors = self.editors.read(cx);
            // The close items act on the tabs of the menu's group.
            let group = self.groups.owner(&CenterTab::File(id));
            let docs: Vec<(DocId, bool)> = editors
                .docs()
                .iter()
                .map(|d| (d.id, d.pinned))
                .filter(|(d, _)| self.group_owns(group, CenterTab::File(*d)))
                .collect();
            let doc = editors.doc(id);
            (
                docs,
                doc.is_some_and(|d| d.pinned),
                doc.map(|d| d.path.clone()),
            )
        };
        let Some(path) = path else {
            return;
        };
        let at = docs.iter().position(|(d, _)| *d == id).unwrap_or(0);
        // Close Others, Close to the Right and Close All spare pinned tabs.
        let unpinned = |docs: &[(DocId, bool)]| -> Vec<DocId> {
            docs.iter()
                .filter(|(d, pinned)| !pinned && *d != id)
                .map(|(d, _)| *d)
                .collect()
        };
        let closing: Vec<DocId> = match item {
            Item::Close => vec![id],
            Item::CloseOthers => unpinned(&docs),
            Item::CloseRight => unpinned(&docs[at + 1..]),
            Item::CloseAll => {
                let mut all = unpinned(&docs);
                if !pinned {
                    all.push(id);
                }
                all
            }
            Item::Pin => {
                self.editors
                    .update(cx, |editors, cx| editors.set_pinned(id, !pinned, cx));
                return;
            }
            Item::CloseSaved => {
                let editors = self.editors.read(cx);
                docs.into_iter()
                    .map(|(d, _)| d)
                    .filter(|d| !editors.is_modified(*d))
                    .collect()
            }
            Item::CopyPath => {
                cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
                return;
            }
            Item::CopyRelativePath => {
                let rel = self.workspace.relative_path(&path).unwrap_or(&path);
                cx.write_to_clipboard(ClipboardItem::new_string(rel.display().to_string()));
                return;
            }
            Item::SplitRight | Item::SplitLeft | Item::SplitDown => {
                let side = match item {
                    Item::SplitLeft => Side::Left,
                    Item::SplitDown => Side::Down,
                    _ => Side::Right,
                };
                self.split_tab(CenterTab::File(id), side, window, cx);
                return;
            }
            Item::MoveToOtherGroup => {
                self.move_tab_to_other_group(CenterTab::File(id), window, cx);
                return;
            }
            Item::Reveal => {
                if self.files.update(cx, |files, cx| files.reveal(&path, cx)) {
                    self.right_hidden = false;
                    self.select_right(RightTab::Files, cx);
                }
                return;
            }
        };
        // When the active file closes and the tab the menu was opened on
        // stays, that tab is shown next.
        let active_closes = matches!(self.center, CenterTab::File(d) if closing.contains(&d));
        let keep = (active_closes && !closing.contains(&id)).then_some(id);
        // Close All and Close Saved take the group's merge tabs too (`032`).
        let group = self.groups.owner(&CenterTab::File(id));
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
            closing.clone(),
            Rc::new(move |this, window, cx| {
                for doc in &closing {
                    this.close_doc(*doc, cx);
                }
                if let Some(id) = keep {
                    this.select_doc(id, window, cx);
                }
                this.request_close_merges(merges.clone(), window, cx);
            }),
            window,
            cx,
        );
    }
}
