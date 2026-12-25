//! The menu bar drawn in the title bar where the platform draws no menus:
//! Linux and Windows (`043`), as VS Code's custom title bar does. It shows
//! the menus handed to the platform (`035`): the same items, an item
//! enabled while its action has a handler on the focus path, with the
//! keymap's keys.

use coris_workspace::menu::Platform;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement as _,
    KeyContext, MenuItem, MouseButton, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, anchored, deferred,
    div, point, px,
};

use crate::Shell;
use crate::theme::{self, color, size};
use crate::title_menu::{Side, disabled_because, item, line, list, submenu};

/// The open menu, by index, and the submenu open in it, by item index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpenMenu {
    pub menu: usize,
    pub sub: Option<usize>,
}

impl Shell {
    /// The menu bar, where the window draws the menus itself.
    pub(crate) fn menu_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.in_window_menus {
            return None;
        }
        let menus = crate::menus::build(Platform::Other, &self.menu_state(cx), cx);
        let context = KeyContext::parse(crate::editing::CONTEXT).ok();
        let mut bar = div()
            .id("menu-bar")
            .h_full()
            .flex()
            .items_center()
            .pl(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_SM));
        for (ix, menu) in menus.into_iter().enumerate() {
            let open = self.menu_open.filter(|m| m.menu == ix);
            let is_open = open.is_some();
            let dropdown = open.map(|open| {
                deferred(
                    div().absolute().top_full().left_0().child(
                        self.menu_list(ix, &menu.items, open.sub, window, &context, cx)
                            .test_support(),
                    ),
                )
                .with_priority(2)
            });
            bar = bar.child(
                div()
                    .id(ElementId::Name(format!("menu-bar-{}", menu.name).into()))
                    .relative()
                    .h(theme::room(theme::MENU_BAR_ITEM_HEIGHT, theme::TEXT_BASE))
                    .px(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .rounded(size(theme::RADIUS_CHIP))
                    .cursor_pointer()
                    .text_color(color(theme::FOREGROUND))
                    .when(is_open, |b| b.bg(color(theme::SELECTED)))
                    .hover(|s| s.bg(color(theme::SELECTED)))
                    .aria_label(menu.name.clone())
                    .child(menu.name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let shown = this.menu_open.is_some_and(|m| m.menu == ix);
                        this.menu_open = (!shown).then_some(OpenMenu {
                            menu: ix,
                            sub: None,
                        });
                        cx.notify();
                    }))
                    // While one is open, pointing at another opens it.
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.menu_open.is_some_and(|m| m.menu != ix) {
                            this.menu_open = Some(OpenMenu {
                                menu: ix,
                                sub: None,
                            });
                            cx.notify();
                        }
                    }))
                    .children(dropdown)
                    .test_support(),
            );
        }
        // Under an open menu, the rest of the window: a press there closes
        // it.
        if self.menu_open.is_some() {
            let viewport = window.viewport_size();
            bar = bar.child(
                deferred(
                    // Below the title bar, so a press on a menu name
                    // reaches it.
                    anchored()
                        .position(point(px(0.), px(theme::TITLE_BAR_HEIGHT)))
                        .child(
                            div()
                                .id("menu-bar-backdrop")
                                .w(viewport.width)
                                .h(viewport.height - px(theme::TITLE_BAR_HEIGHT))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.menu_open = None;
                                        cx.notify();
                                    }),
                                )
                                .test_support(),
                        ),
                )
                .with_priority(1),
            );
        }
        Some(bar.test_support().into_any_element())
    }

    /// Menu `menu`'s items; submenu `sub` open in it.
    fn menu_list(
        &self,
        menu: usize,
        items: &[MenuItem],
        sub: Option<usize>,
        window: &Window,
        context: &Option<KeyContext>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui_kit::Div> {
        let mut out = list("menu-bar-list");
        for (ix, entry) in items.iter().enumerate() {
            let id = format!("menu-{menu}-{ix}");
            match entry {
                MenuItem::Separator => out = out.child(line()),
                MenuItem::SystemMenu(_) => {}
                MenuItem::Action {
                    name,
                    action,
                    checked,
                    ..
                } => {
                    let keys = crate::palette::binding_of_action(window, &**action, context, cx);
                    let row = if window.is_action_available(&**action, cx) {
                        let action = action.boxed_clone();
                        item(id, name.clone(), *checked, &keys).on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.menu_open = None;
                                cx.notify();
                                window.dispatch_action(action.boxed_clone(), cx);
                            },
                        ))
                    } else {
                        disabled_because(id, name.clone(), "Not available here")
                    };
                    out = out.child(row.test_support());
                }
                MenuItem::Submenu(inner) => {
                    let row = if inner.disabled || inner.items.is_empty() {
                        disabled_because(id, inner.name.clone(), "Not available yet")
                    } else {
                        let open = sub == Some(ix);
                        let items = &inner.items;
                        submenu(id, inner.name.clone(), open, Side::Right, || {
                            self.sub_list(items, window, context, cx)
                        })
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.menu_open = Some(OpenMenu {
                                    menu,
                                    sub: (!open).then_some(ix),
                                });
                                cx.notify();
                            },
                        ))
                    };
                    out = out.child(row.test_support());
                }
            }
        }
        out
    }

    /// A submenu's items: actions and separators.
    fn sub_list(
        &self,
        items: &[MenuItem],
        window: &Window,
        context: &Option<KeyContext>,
        cx: &mut Context<Self>,
    ) -> impl gpui_kit::IntoElement + use<> {
        let mut out = list("menu-bar-sublist");
        for (ix, entry) in items.iter().enumerate() {
            let id = format!("menu-sub-{ix}");
            match entry {
                MenuItem::Separator => out = out.child(line()),
                MenuItem::Action {
                    name,
                    action,
                    checked,
                    ..
                } => {
                    let keys = crate::palette::binding_of_action(window, &**action, context, cx);
                    let row = if window.is_action_available(&**action, cx) {
                        let action = action.boxed_clone();
                        item(id, name.clone(), *checked, &keys).on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.menu_open = None;
                                cx.notify();
                                window.dispatch_action(action.boxed_clone(), cx);
                            },
                        ))
                    } else {
                        disabled_because(id, name.clone(), "Not available here")
                    };
                    out = out.child(row.test_support());
                }
                MenuItem::Submenu(_) | MenuItem::SystemMenu(_) => {}
            }
        }
        out.test_support()
    }
}

/// Whether the window draws the menus: where the platform shows none.
pub(crate) fn in_window() -> bool {
    crate::menus::platform() == Platform::Other
}
