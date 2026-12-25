//! Parts shared by the views of the right sidebar (`Main.dc.html` @
//! `fc62caf`): the title row with its actions, tree rows with indent guides,
//! twisties, count badges and section headers.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Div, ElementId, FontWeight, InteractiveElement as _, ParentElement as _, Role,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, div,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// The 35 px title row: the view's name and its actions on the right.
pub fn title_row(title: impl Into<SharedString>, actions: Vec<AnyElement>) -> Div {
    div()
        .h(theme::height(theme::SIDEBAR_TITLE_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_2))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .whitespace_nowrap()
        .child(div().min_w_0().truncate().child(title.into()))
        .child(div().flex_1())
        .children(actions)
}

/// A 22 px square action with a Codicon, its label as tooltip.
pub fn action(
    element_id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Codicon,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(element_id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .text_color(color(theme::MUTED))
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::BORDER_STRONG)))
        .role(Role::Button)
        .aria_label(label.clone())
        .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
}

/// An action that cannot run yet: drawn faded, with the reason as tooltip.
pub fn disabled_action(
    element_id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Codicon,
    reason: &'static str,
) -> Stateful<Div> {
    let label = label.into();
    let tip: SharedString = format!("{label} ({reason})").into();
    div()
        .id(element_id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .text_color(color(theme::MUTED))
        .opacity(theme::DISABLED_OPACITY)
        .role(Role::Button)
        .aria_label(label)
        .aria_description(reason)
        .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// Where the content of a tree row at `depth` starts.
pub fn tree_inset(depth: usize) -> f32 {
    theme::TREE_INSET + theme::TREE_INDENT * depth as f32
}

/// A 22 px tree row at `depth`, with an indent guide for every level above
/// it. The caller adds the twisty, icon and label.
pub fn tree_row(depth: usize) -> Div {
    let mut row = div()
        .relative()
        .w_full()
        .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_5))
        .pl(size(tree_inset(depth)))
        .pr(size(theme::SPACE_10))
        .text_size(theme::text(theme::TEXT_BASE))
        .whitespace_nowrap();
    for level in 1..=depth {
        row = row.child(guide(tree_inset(level)));
    }
    row
}

/// A vertical indent guide at `left`.
pub fn guide(left: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(size(left))
        .w(gpui_kit::px(1.))
        .bg(color(theme::INDENT_GUIDE))
}

/// The 16 px twisty: a chevron for something that opens, empty otherwise.
pub fn twisty(open: Option<bool>) -> Div {
    div()
        .size(size(theme::TREE_TWISTY_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_color(color(theme::MUTED))
        .when_some(open, |this, open| {
            this.child(codicon(
                if open {
                    Codicon::ChevronDown
                } else {
                    Codicon::ChevronRight
                },
                theme::TREE_CHEVRON_SIZE,
                theme::MUTED,
            ))
        })
}

/// A round count badge (`.bd`).
pub fn badge(count: impl Into<SharedString>) -> Div {
    div()
        .min_w(size(theme::BADGE_MIN_WIDTH))
        .h(theme::room(theme::BADGE_SIZE, theme::TEXT_XS))
        .px(size(theme::SPACE_5))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color(theme::BORDER_STRONG))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .text_size(theme::text(theme::TEXT_XS))
        .child(count.into())
}

/// A collapsible section header of a view (`.sh`): "Changes", "Repositories".
pub fn section_header(
    element_id: impl Into<ElementId>,
    title: &'static str,
    open: bool,
) -> Stateful<Div> {
    div()
        .id(element_id)
        .h(theme::room(theme::SECTION_HEADER_HEIGHT, theme::TEXT_XS))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_2))
        .pl(size(theme::SPACE_4))
        .pr(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::BOLD)
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .whitespace_nowrap()
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(title)
        .aria_expanded(open)
        .child(twisty(Some(open)))
        .child(title)
}
