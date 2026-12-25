//! Small pieces shared by the regions: chips, dots, icons, headings, fonts.

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use coris_settings::{AppearanceSettings, FontUse};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    App, Div, ElementId, Entity, FontWeight, Global, Image, ImageFormat, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Svg, TestSupportExt as _, div,
    img,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// The fonts in use (`016`), set by `crate::apply_theme`.
#[derive(Clone, PartialEq)]
pub struct Fonts {
    pub ui: SharedString,
    pub mono: SharedString,
}

/// The families installed, read once at start: it takes too long to do at
/// each change of the settings.
pub(crate) struct InstalledFonts(pub Vec<String>);

impl Global for InstalledFonts {}

impl Global for Fonts {}

impl Fonts {
    /// Reads the installed families, which [`Self::of`] chooses from.
    pub fn install(cx: &mut App) {
        let installed = cx.text_system().all_font_names();
        cx.set_global(InstalledFonts(installed));
    }

    /// The fonts to draw with for `appearance`.
    pub(crate) fn of(appearance: &AppearanceSettings, cx: &App) -> Self {
        let installed = &cx.global::<InstalledFonts>().0;
        let family = |font: FontUse, chosen: &Option<String>, system: &'static str| {
            let name = font.in_use(chosen.as_deref(), installed).name;
            if name == font.system_name() {
                system.into()
            } else {
                name.into()
            }
        };
        Self {
            ui: family(
                FontUse::Interface,
                &appearance.interface_font,
                theme::UI_FONT_FALLBACK,
            ),
            mono: family(
                FontUse::Code,
                &appearance.code_font,
                theme::MONO_FONT_FALLBACK,
            ),
        }
    }

    pub fn mono(cx: &App) -> SharedString {
        cx.global::<Self>().mono.clone()
    }
}

/// An editor in a view of code: no frame, and ligatures as chosen.
pub fn code_editor(state: &Entity<EditorState>) -> Editor {
    Editor::new(state)
        .bordered(false)
        .font_features(theme::ligatures())
}

/// A rounded label with an outline, as the design's `.chip`.
pub fn chip() -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_5))
        .h(theme::room(theme::CHIP_HEIGHT, theme::TEXT_XS))
        .px(size(theme::SPACE_7))
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_XS))
        .text_color(color(theme::FOREGROUND))
        .whitespace_nowrap()
}

/// Marks a branch checked out in the session's own worktree.
pub fn worktree_icon(id: impl Into<ElementId>) -> impl IntoElement {
    div()
        .id(id)
        .flex_shrink_0()
        .aria_label("Own worktree")
        .tooltip(|window, cx| Tooltip::new("Own worktree").build(window, cx))
        .child(codicon(
            Codicon::Worktree,
            theme::BRANCH_ICON_SIZE,
            theme::MUTED,
        ))
        .test_support()
}

/// A drawn image and the pasted bytes it was made from.
type Thumbnail = (Weak<[u8]>, Arc<Image>);

thread_local! {
    /// Pasted images by their bytes, so a frame does not copy and hash them
    /// again. An entry goes when the last attachment holding its bytes does.
    static THUMBNAILS: RefCell<Vec<Thumbnail>> = const { RefCell::new(Vec::new()) };
}

/// An attached image as a 64 × 48 tile (`ChatDetails.dc.html`, card 4);
/// `None` when its bytes are gone or GPUI cannot draw its type, and the
/// caller shows a chip instead.
pub fn thumbnail(
    id: impl Into<ElementId>,
    attachment: &coris_agent::Attachment,
) -> Option<Stateful<Div>> {
    let coris_agent::AttachmentSource::Image {
        mime,
        bytes: Some(bytes),
    } = &attachment.source
    else {
        return None;
    };
    let format = ImageFormat::from_mime_type(mime)?;
    let image = THUMBNAILS.with_borrow_mut(|cache| {
        cache.retain(|(held, _)| held.strong_count() > 0);
        if let Some((_, image)) = cache
            .iter()
            .find(|(held, _)| std::ptr::addr_eq(held.as_ptr(), Arc::as_ptr(bytes)))
        {
            return image.clone();
        }
        let image = Arc::new(Image::from_bytes(format, bytes.to_vec()));
        cache.push((Arc::downgrade(bytes), image.clone()));
        image
    });
    Some(
        div()
            .id(id)
            .relative()
            .flex_shrink_0()
            .w(size(theme::THUMBNAIL_WIDTH))
            .h(size(theme::THUMBNAIL_HEIGHT))
            .rounded(size(theme::THUMBNAIL_RADIUS))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .aria_label(attachment.name.clone())
            .child(
                // Absolute, or a tall image's aspect ratio sets the height
                // and `Cover` has nothing to crop to.
                img(image)
                    .debug_selector(|| "thumbnail-image".into())
                    .absolute()
                    .size_full()
                    .rounded(size(theme::THUMBNAIL_RADIUS))
                    .object_fit(ObjectFit::Cover),
            ),
    )
}

/// The round "×" on a thumbnail's top right corner; the caller adds the click.
pub fn thumbnail_remove(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top(-size(theme::THUMBNAIL_REMOVE_OFFSET))
        .right(-size(theme::THUMBNAIL_REMOVE_OFFSET))
        .size(size(theme::THUMBNAIL_REMOVE_SIZE))
        .rounded_full()
        .bg(color(theme::BORDER_STRONG))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .aria_label("Remove attachment")
        .child(codicon(
            Codicon::Close,
            theme::THUMBNAIL_REMOVE_ICON,
            theme::FOREGROUND,
        ))
}

/// A key cap of the quick pick (`.kbd`): one key of a binding.
pub fn key_cap(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w(size(theme::KEY_CAP_MIN_WIDTH))
        .h(theme::room(theme::KEYCAP_HEIGHT, theme::TEXT_KEY_CAP))
        .px(size(theme::SPACE_4))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .font_family(Fonts::mono(cx))
        .text_size(theme::code(theme::TEXT_KEY_CAP))
        .text_color(color(theme::FOREGROUND))
        .child(text.into())
}

/// The key caps of a binding as `palette::binding_label` writes it: one cap
/// per word, 4 apart ("Ctrl Shift P" is three).
pub fn key_caps(label: &str, cx: &App) -> Div {
    let mut row = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_4));
    for key in label.split_whitespace() {
        row = row.child(key_cap(key.to_owned(), cx));
    }
    row
}

/// A filled circle, for agent activity and language server state.
pub fn dot(token: u32, diameter: f32) -> Div {
    div()
        .flex_shrink_0()
        .size(size(diameter))
        .rounded_full()
        .bg(color(token))
}

/// `glyph` turning, once every 900 ms. Painted once: the window turns it in
/// the scene it has, so the view is not drawn again each frame. Still under
/// reduced motion.
pub fn turning(glyph: Svg) -> Svg {
    glyph.with_timed_transformation(gpui_kit::TimedTransformation::rotation(
        std::time::Duration::from_millis(900),
        gpui_kit::Transformation::default(),
    ))
}

/// `glyph` turning: a git call or a turn is running.
pub fn spinning(glyph: Svg, id: &'static str) -> gpui_kit::AnyElement {
    use gpui_kit::{InteractiveElement as _, TestSupportExt as _};
    div()
        .id(id)
        .flex_none()
        .flex()
        .child(turning(glyph))
        .test_support()
        .into_any_element()
}

/// A thin bar sliding along the bottom of its parent, which must be
/// `relative`: VS Code's progress bar while a call runs.
pub fn progress_bar(id: &'static str) -> gpui_kit::AnyElement {
    use gpui_kit::{InteractiveElement as _, TestSupportExt as _};
    div()
        .id(id)
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(gpui_kit::px(2.))
        .overflow_hidden()
        .child(gpui_kit::AnimationExt::with_animation(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(gpui_kit::relative(0.3))
                .bg(color(theme::PRIMARY)),
            id,
            gpui_kit::Animation::new(std::time::Duration::from_millis(1200)).repeat(),
            |bar, delta| bar.left(gpui_kit::relative(delta * 1.3 - 0.3)),
        ))
        .test_support()
        .into_any_element()
}

/// Panel heading: 11 px, semibold, muted, in capitals.
pub fn heading(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text.into())
}

/// Markdown tables, in the chat and in a file preview (`050`): no fill,
/// `BORDER_STRONG` lines around every cell, a semibold header in
/// `FOREGROUND_BRIGHT`, cells padded 6 × 13, and sideways scrolling when
/// wider than the text. Returns the table, header and cell refinements.
pub fn markdown_table() -> (
    gpui_kit::StyleRefinement,
    gpui_kit::StyleRefinement,
    gpui_kit::StyleRefinement,
) {
    use gpui_kit::{FontWeight, StyleRefinement, Styled as _};
    let mut table = StyleRefinement::default()
        .bg(gpui_kit::transparent_black())
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(0.));
    table.overflow.x = Some(gpui_kit::Overflow::Scroll);
    let head = StyleRefinement::default()
        .bg(gpui_kit::transparent_black())
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .font_weight(FontWeight::SEMIBOLD);
    let cell = StyleRefinement::default()
        .px(size(MARKDOWN_CELL_X))
        .py(size(MARKDOWN_CELL_Y));
    (table, head, cell)
}

/// Markdown inline code, in the chat and in a file preview (`050`, `057`
/// FR-005): mono at 0.9 of the code size in `SUCCESS` on `SELECTED`, radius 3.
pub fn markdown_inline_code(mono: gpui_kit::SharedString) -> gpui_kit::StyleRefinement {
    use gpui_kit::{StyleRefinement, Styled as _};
    StyleRefinement::default()
        .font_family(mono)
        .font_features(theme::ligatures())
        .text_size(theme::code(theme::TEXT_BASE) * 0.9)
        .text_color(color(theme::SUCCESS))
        .bg(color(theme::SELECTED))
        .rounded(size(3.))
        .px(size(4.))
        .py(size(1.))
}

/// A Markdown table cell's padding (VS Code: `6px 13px`).
const MARKDOWN_CELL_X: f32 = 13.;
const MARKDOWN_CELL_Y: f32 = 6.;
