//! The editor title toolbar and its menus, shared by the merge editor
//! (`032`) and the diff tab (`041`): 26-square icon buttons at the right of
//! the tab row and VS Code's "More Actions…" menu rows.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, div, px, relative,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// A 26-square toolbar button (`MergeEditor.dc.html` `.tb`).
pub(crate) fn tool(id: &str, label: &'static str, name: Codicon, token: u32) -> Stateful<Div> {
    tool_with(id, label, name, token)
        .cursor_pointer()
        .hover(|s| s.bg(color(theme::BORDER_STRONG)))
}

/// [`tool`] without the pointer and hover: a disabled one.
pub(crate) fn tool_with(id: &str, label: &'static str, name: Codicon, token: u32) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.to_owned().into()))
        .size(size(theme::MERGE_TOOL_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .role(Role::Button)
        .aria_label(label)
        .child(codicon(name, theme::ICON_SIZE_SMALL, token))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
}

pub(crate) fn tool_separator() -> Div {
    div()
        .w(px(1.))
        .h(size(theme::MERGE_TOOL_SEPARATOR))
        .mx(size(theme::SPACE_4))
        .bg(color(theme::BORDER))
}

/// The menu's box; rows go in it. It is as wide as its longest row, and
/// never narrower than the tab menu.
pub(crate) fn list(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .min_w(size(theme::TAB_MENU_WIDTH))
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
        .text_color(color(theme::FOREGROUND))
}

/// Every row has the same columns, so labels and keys line up: the check
/// mark, the label, and the keys or the submenu mark at the right.
fn row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
    keys: &str,
) -> Stateful<Div> {
    let (id, label): (SharedString, SharedString) = (id.into(), label.into());
    div()
        .id(ElementId::Name(id.clone()))
        .h(size(theme::MENU_ITEM_HEIGHT))
        .flex_shrink_0()
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .whitespace_nowrap()
        .child(
            div()
                .w(size(theme::ICON_SIZE_SMALL))
                .flex_none()
                .flex()
                .justify_center()
                .when(checked, |d| d.child("\u{2713}")),
        )
        .child(
            div()
                .id(ElementId::Name(format!("{id}-label").into()))
                .flex_1()
                .child(label.clone())
                .test_support(),
        )
        .child(
            div()
                .flex_none()
                .pl(size(theme::SPACE_16))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(keys.to_owned()),
        )
        .aria_label(label)
}

/// A row: a check mark when `checked`, the label, and its keys at the right.
pub(crate) fn item(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
    keys: &str,
) -> Stateful<Div> {
    row(id, label, checked, keys)
        .cursor_pointer()
        .text_color(color(theme::FOREGROUND))
        .hover(|style| style.bg(color(theme::SELECTED)))
        .aria_selected(checked)
}

/// A row that cannot act: what it would do is not built.
pub(crate) fn disabled(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    disabled_because(id, label, "Not available yet")
}

/// A row that cannot act here, with why.
pub(crate) fn disabled_because(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    why: &'static str,
) -> Stateful<Div> {
    row(id, label, false, "")
        .cursor_default()
        .text_color(color(theme::SUBTLE))
        .tooltip(move |window, cx| Tooltip::new(why).build(window, cx))
}

/// Where a submenu opens beside its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// For menus from the toolbar at the window's right edge.
    Left,
    /// For the menu bar's, at its left edge.
    Right,
}

/// A row that opens `sub` beside it, on `side`, while `open`.
pub(crate) fn submenu<E: IntoElement>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    open: bool,
    side: Side,
    sub: impl FnOnce() -> E,
) -> Stateful<Div> {
    item(id, label, false, "\u{203a}")
        .relative()
        .when(open, |row| {
            let holder = div().absolute().top(-size(theme::SPACE_4));
            let holder = match side {
                Side::Left => holder.right(relative(1.)).mr(size(theme::SPACE_2)),
                Side::Right => holder.left(relative(1.)).ml(size(theme::SPACE_2)),
            };
            row.bg(color(theme::SELECTED)).child(holder.child(sub()))
        })
}

pub(crate) fn line() -> Div {
    div()
        .h(px(1.))
        .my(size(theme::SPACE_4))
        .bg(color(theme::BORDER_STRONG))
}
