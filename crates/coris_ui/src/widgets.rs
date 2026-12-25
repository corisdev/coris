//! Small pieces shared by the regions: chips, dots, icons, headings, fonts.

use std::cell::RefCell;
use std::sync::{Arc, Weak};

use coris_settings::{AppearanceSettings, FontUse, ReduceMotion};
use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    App, AppContext as _, Div, ElementId, Entity, FontWeight, Global, Image, ImageFormat,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Pixels, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Svg, Task,
    TestSupportExt as _, TextSystem, div, font, img, px,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// The fonts in use (`016`), set by `crate::apply_theme`.
#[derive(Clone, PartialEq)]
pub struct Fonts {
    pub ui: SharedString,
    pub mono: SharedString,
}

/// The families installed, by name. Read at start and again when the
/// Appearance page opens: it takes too long to do at each change of the
/// settings.
pub(crate) struct InstalledFonts {
    pub names: Vec<String>,
    /// Those whose letters all have one width, once they are known.
    pub fixed: Option<Vec<String>>,
}

impl Global for InstalledFonts {}

impl InstalledFonts {
    fn names(text: &TextSystem) -> Vec<String> {
        listed(text.all_font_names())
    }

    /// Everything, on a background thread: it takes some tenths of a second.
    pub fn read(cx: &App) -> Task<Self> {
        let text = cx.text_system().clone();
        cx.background_spawn(async move {
            let names = Self::names(&text);
            let of_one_width = |name: &&String| {
                let asked = font((*name).clone());
                let id = text.resolve_font(&asked);
                // A family that cannot be loaded gives another one's.
                let own = text.get_font_for_id(id).is_some_and(|f| f == asked);
                let advance = |letter| text.advance(id, px(100.), letter).ok().map(|a| a.width);
                own && one_width(['i', 'M', '0'].map(advance))
            };
            let fixed = names.iter().filter(of_one_width).cloned().collect();
            Self {
                names,
                fixed: Some(fixed),
            }
        })
    }

    /// Those a font of `font` can be chosen from.
    pub fn choices(&self, font: FontUse) -> &[String] {
        match font {
            FontUse::Interface => &self.names,
            FontUse::Code => self.fixed.as_deref().unwrap_or_default(),
        }
    }
}

/// Without the system's own families, which it does not show either.
fn listed(mut names: Vec<String>) -> Vec<String> {
    names.retain(|name| !name.starts_with('.'));
    names
}

/// The letters of a font for code have one width. A font without one of them
/// is not for code.
fn one_width<const N: usize>(advances: [Option<Pixels>; N]) -> bool {
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(0.01);
    advances[0].is_some_and(|first| advances.iter().all(|a| a.is_some_and(|a| near(a, first))))
}

/// The family that draws `name`, which may stand for the system's font.
pub(crate) fn family_of(font: FontUse, name: &str) -> SharedString {
    match font {
        _ if name != font.system_name() => name.to_owned().into(),
        FontUse::Interface => theme::UI_FONT_FALLBACK.into(),
        FontUse::Code => theme::MONO_FONT_FALLBACK.into(),
    }
}

/// Whether the system asks for less motion; `None` when it does not say.
/// Only the flag it sets can be read, so both choices are tried: without an
/// answer the flag keeps what was there. Then `now` is in use again.
pub(crate) fn system_motion(now: ReduceMotion, cx: &mut App) -> Option<bool> {
    let [calm, moving] = [
        ReduceMotionPreference::Reduce,
        ReduceMotionPreference::Allow,
    ]
    .map(|p| {
        set_reduce_motion_preference(p, cx);
        set_reduce_motion_preference(ReduceMotionPreference::System, cx);
        cx.reduce_motion()
    });
    use_motion(now, cx);
    (calm == moving).then_some(calm)
}

/// Puts `motion` in use. A system that does not say counts as not asking for
/// less, whatever was in use before.
pub(crate) fn use_motion(motion: ReduceMotion, cx: &mut App) {
    let first = match motion {
        ReduceMotion::On => ReduceMotionPreference::Reduce,
        ReduceMotion::Off | ReduceMotion::System => ReduceMotionPreference::Allow,
    };
    set_reduce_motion_preference(first, cx);
    if motion == ReduceMotion::System {
        set_reduce_motion_preference(ReduceMotionPreference::System, cx);
    }
}

impl Global for Fonts {}

impl Fonts {
    /// Reads the names of the installed families, which [`Self::of`]
    /// chooses from.
    pub fn install(cx: &mut App) {
        let names = InstalledFonts::names(cx.text_system());
        cx.set_global(InstalledFonts { names, fixed: None });
    }

    /// The fonts to draw with for `appearance`.
    pub(crate) fn of(appearance: &AppearanceSettings, cx: &App) -> Self {
        let installed = &cx.global::<InstalledFonts>().names;
        let family = |font: FontUse, chosen: &Option<String>| {
            family_of(font, &font.in_use(chosen.as_deref(), installed).name)
        };
        Self {
            ui: family(FontUse::Interface, &appearance.interface_font),
            mono: family(FontUse::Code, &appearance.code_font),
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
/// `relative`: VS Code's progress bar while a call runs. With less motion it
/// is still, over the whole width.
pub fn progress_bar(id: &'static str, cx: &App) -> gpui_kit::AnyElement {
    use gpui_kit::{InteractiveElement as _, TestSupportExt as _};
    let bar = div()
        .id("progress-bar")
        .absolute()
        .top_0()
        .bottom_0()
        .bg(color(theme::PRIMARY));
    let bar = if cx.reduce_motion() {
        bar.w_full()
            .opacity(theme::PROGRESS_STILL_OPACITY)
            .test_support()
            .into_any_element()
    } else {
        gpui_kit::AnimationExt::with_animation(
            bar.w(gpui_kit::relative(0.3)).test_support(),
            id,
            gpui_kit::Animation::new(std::time::Duration::from_millis(1200)).repeat(),
            |bar, delta| bar.left(gpui_kit::relative(delta * 1.3 - 0.3)),
        )
        .into_any_element()
    };
    div()
        .id(id)
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(gpui_kit::px(2.))
        .overflow_hidden()
        .child(bar)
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

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[test]
    fn the_systems_own_families_are_not_listed() {
        let names = [".SF NS", "Inter", ".LastResort"].map(str::to_owned);
        assert_eq!(listed(names.into()), ["Inter"]);
    }

    #[test]
    fn a_font_for_code_has_three_letters_of_one_width() {
        let [narrow, wide] = [Some(px(22.)), Some(px(83.))];
        assert!(one_width([wide, wide, Some(px(83.001))]));
        assert!(!one_width([narrow, wide, wide]));
        assert!(!one_width([wide, wide, narrow]));
        for without in [[None, wide, wide], [wide, None, wide], [wide, wide, None]] {
            assert!(!one_width(without));
        }
        assert!(!one_width([None; 3]));
    }

    /// `016` R16: a test has no system to ask.
    #[gpui_kit::test]
    fn asking_the_system_for_motion_changes_nothing(cx: &mut TestAppContext) {
        cx.update(|cx| {
            for (now, reduced) in [
                (ReduceMotion::On, true),
                (ReduceMotion::System, false),
                (ReduceMotion::Off, false),
            ] {
                assert_eq!(system_motion(now, cx), None);
                assert_eq!(cx.reduce_motion(), reduced, "{now:?}");
            }
        });
    }
}
