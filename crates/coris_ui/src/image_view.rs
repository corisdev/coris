//! A file shown as a picture (`specs/050-media-preview`): a raster image,
//! decoded off the UI thread, or an SVG drawn from its buffer at the zoom so
//! it stays sharp, or a diagram (`079`). Zoom steps, Fit and placement come from
//! `coris_project::media`; this module only draws and forwards input.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use coris_project::media::{self, MediaKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, DevicePixels, FocusHandle,
    Image, ImageFormat, ImageSource, InteractiveElement as _, IntoElement, ParentElement as _,
    ParsedSvg, PinchEvent, Pixels, Point, RenderImage, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, SvgSize, Task, TestSupportExt as _, canvas, div,
    img, point, px,
};

use crate::Shell;
use crate::diagram_tab::DiagramTabId;
use crate::diagrams::Diagrams;
use crate::editor::DocId;
use crate::theme::{self, color, size};
use crate::widgets::chip;

/// Room around an image larger than the view.
pub const MARGIN: f32 = 16.;
/// The side of a checkerboard square.
const TILE: f32 = 8.;
/// An SVG is drawn at twice its shown size, so it is sharp on a Retina
/// screen without asking the window for its scale.
const SVG_DENSITY: f32 = 2.;
/// The longest side an SVG is drawn at; beyond it the picture is scaled.
const SVG_MAX: f32 = 8192.;

/// The zoom of an image tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    /// As large as the view allows, never above 100 %.
    Fit,
    Scale(f32),
}

impl Zoom {
    /// "Fit" or "150%", as the status bar shows it.
    pub fn label(self) -> String {
        match self {
            Zoom::Fit => "Fit".into(),
            Zoom::Scale(scale) => format!("{}%", (scale * 100.).round()),
        }
    }

    /// The scale of a picture in `view`.
    fn scale(self, natural: (f32, f32), view: Bounds<Pixels>) -> f32 {
        let view = (f32::from(view.size.width), f32::from(view.size.height));
        match self {
            Zoom::Fit => media::fit_scale(natural, view, MARGIN),
            Zoom::Scale(scale) => scale,
        }
    }
}

/// What holds a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureId {
    File(DocId),
    Diagram(DiagramTabId),
}

/// What the view of one tab has decoded, parsed and laid out.
#[derive(Default)]
pub struct Drawn {
    /// The picture's size in pixels, once decoded or parsed.
    natural: Option<(f32, f32)>,
    /// The decoded raster, or the SVG drawn at its current size.
    image: Option<Arc<RenderImage>>,
    /// The file is not an image the renderer can decode.
    failed: bool,
    /// The hash of the SVG text last parsed, and what it parsed to.
    svg: Option<(u64, Option<Arc<ParsedSvg>>)>,
    /// The pixel size the SVG was last drawn at.
    svg_size: (i32, i32),
    /// The SVG being parsed or drawn off the UI thread.
    drawing: Option<Task<()>>,
    /// The view's bounds as last laid out, for Fit and zoom at the pointer.
    view: Bounds<Pixels>,
    /// The scale last drawn (Fit resolved), where zoom steps start.
    scale: f32,
}

/// The picture of a file tab: its zoom and scroll, and what is drawn.
#[derive(Clone)]
pub struct Picture {
    pub kind: MediaKind,
    /// The file's size in bytes; for an SVG, its text's.
    pub bytes: u64,
    pub zoom: Zoom,
    scroll: ScrollHandle,
    drawn: Rc<RefCell<Drawn>>,
}

impl Picture {
    pub fn new(kind: MediaKind, bytes: u64) -> Self {
        Self {
            kind,
            bytes,
            zoom: Zoom::Fit,
            scroll: ScrollHandle::new(),
            drawn: Rc::default(),
        }
    }

    /// The same picture for another tab: its own zoom and scroll.
    pub fn twin(&self) -> Self {
        let twin = Self::new(self.kind, self.bytes);
        if self.kind.is_raster() {
            let drawn = self.drawn.borrow();
            let mut mine = twin.drawn.borrow_mut();
            mine.natural = drawn.natural;
            mine.image = drawn.image.clone();
            mine.failed = drawn.failed;
        }
        twin
    }

    /// The size in pixels, once known.
    pub fn natural(&self) -> Option<(u32, u32)> {
        self.drawn
            .borrow()
            .natural
            .map(|(w, h)| (w.round() as u32, h.round() as u32))
    }

    /// The pixels an SVG was last drawn with.
    #[cfg(test)]
    pub fn pixels(&self) -> Option<(i32, i32)> {
        let drawn = self.drawn.borrow();
        drawn.image.as_ref().map(|_| drawn.svg_size)
    }

    /// Whether the file could not be decoded.
    pub fn failed(&self) -> bool {
        self.drawn.borrow().failed
    }

    /// A raster decoded by [`load`]: `None` when it could not be.
    pub fn set_image(&self, image: Option<Arc<RenderImage>>, cx: &mut App) {
        let mut drawn = self.drawn.borrow_mut();
        drawn.failed = image.is_none();
        drawn.natural = image.as_ref().map(|i| {
            let size = i.size(0);
            (size.width.0 as f32, size.height.0 as f32)
        });
        let old = std::mem::replace(&mut drawn.image, image);
        release(old, cx);
    }

    /// Frees what was drawn, when the tab closes.
    pub fn release(&self, cx: &mut App) {
        let old = self.drawn.borrow_mut().image.take();
        release(old, cx);
    }

    /// The zoom a click (or Alt-click) steps to from what is drawn.
    fn step(&self, out: bool) -> Option<f32> {
        let scale = self.drawn.borrow().scale;
        if out {
            media::zoom_out(scale)
        } else {
            media::zoom_in(scale)
        }
    }

    /// The scale drawn last, where wheel and pinch zoom start.
    fn scale(&self) -> f32 {
        self.drawn.borrow().scale
    }

    /// The scroll that keeps the picture point under `at` (window
    /// coordinates, or the view's middle) in place as the scale goes to `to`.
    fn scroll_for(&self, to: f32, at: Option<Point<Pixels>>) -> Option<Point<Pixels>> {
        let drawn = self.drawn.borrow();
        let natural = drawn.natural?;
        let view = drawn.view;
        let at = at.unwrap_or_else(|| view.center()) - view.origin;
        let offset = self.scroll.offset();
        let axis = |image: f32, view: f32, scroll: Pixels, pointer: Pixels| {
            media::zoom_scroll(
                image,
                view,
                MARGIN,
                (-f32::from(scroll), f32::from(pointer)),
                (drawn.scale, to),
            )
        };
        let x = axis(natural.0, f32::from(view.size.width), offset.x, at.x);
        let y = axis(natural.1, f32::from(view.size.height), offset.y, at.y);
        Some(point(px(-x), px(-y)))
    }

    /// Parses the SVG `text` when it changed, and draws it at the zoom, off
    /// the UI thread. The last picture shows meanwhile, scaled.
    fn draw_svg(&self, text: &str, cx: &mut Context<Shell>) {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let hash = hasher.finish();
        let mut drawn = self.drawn.borrow_mut();
        if drawn.drawing.is_some() {
            return;
        }
        let parsed = drawn.svg.clone().filter(|(h, _)| *h == hash);
        let known = parsed.as_ref().and(drawn.natural);
        let (zoom, view) = (self.zoom, drawn.view);
        let size = move |natural| svg_size(natural, zoom.scale(natural, view));
        match &parsed {
            Some((_, None)) => return,
            Some(_) if known.map(size) == Some(drawn.svg_size) => return,
            _ => {}
        }
        let renderer = cx.svg_renderer();
        let text = parsed.is_none().then(|| text.to_owned());
        let job = cx.background_spawn(async move {
            let svg = match (parsed, text) {
                (Some((_, svg)), _) => svg?,
                (None, text) => Arc::new(renderer.parse_svg(text?.as_bytes()).ok()?),
            };
            let natural = match known {
                Some(natural) => natural,
                None => {
                    let one = renderer.render_parsed(&svg, 1.).ok()?.size(0);
                    let density = gpui_kit::SMOOTH_SVG_SCALE_FACTOR;
                    (one.width.0 as f32 / density, one.height.0 as f32 / density)
                }
            };
            let (w, h) = size(natural);
            let exact = SvgSize::ExactSize(gpui_kit::size(DevicePixels(w), DevicePixels(h)));
            let image = renderer.render_parsed(&svg, exact).ok()?;
            Some((svg, natural, (w, h), image))
        });
        let drawn_later = Rc::downgrade(&self.drawn);
        drawn.drawing = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            this.update(cx, |_, cx| {
                let Some(drawn) = drawn_later.upgrade() else {
                    return;
                };
                let mut drawn = drawn.borrow_mut();
                drawn.drawing = None;
                drawn.failed = result.is_none();
                let old = match result {
                    Some((svg, natural, size, image)) => {
                        drawn.svg = Some((hash, Some(svg)));
                        drawn.natural = Some(natural);
                        drawn.svg_size = size;
                        drawn.image.replace(image)
                    }
                    None => {
                        drawn.svg = Some((hash, None));
                        drawn.natural = None;
                        drawn.image.take()
                    }
                };
                drop(drawn);
                release(old, cx);
                cx.notify();
            })
            .ok();
        }));
    }
}

/// The pixels an SVG is drawn with at `scale`.
fn svg_size((w, h): (f32, f32), scale: f32) -> (i32, i32) {
    let cap = (SVG_MAX / (w.max(h) * scale * SVG_DENSITY)).min(1.);
    let side = |v: f32| ((v * scale * SVG_DENSITY * cap).round() as i32).max(1);
    (side(w), side(h))
}

/// Takes a drawn image off the GPU when no other tab shows it.
fn release(image: Option<Arc<RenderImage>>, cx: &mut App) {
    if let Some(image) = image.filter(|i| Arc::strong_count(i) == 1) {
        cx.drop_image(image, None);
    }
}

/// Reads and decodes a raster file off the UI thread; `None` when it cannot.
pub fn load(path: PathBuf, kind: MediaKind, cx: &mut App) -> Task<Option<Arc<RenderImage>>> {
    let format = match kind {
        MediaKind::Png => ImageFormat::Png,
        MediaKind::Jpeg => ImageFormat::Jpeg,
        MediaKind::Gif => ImageFormat::Gif,
        MediaKind::Webp => ImageFormat::Webp,
        MediaKind::Bmp => ImageFormat::Bmp,
        MediaKind::Ico => ImageFormat::Ico,
        MediaKind::Tiff => ImageFormat::Tiff,
        MediaKind::Svg => ImageFormat::Svg,
    };
    let renderer = cx.svg_renderer();
    cx.background_spawn(async move {
        let bytes = std::fs::read(&path).ok()?;
        Image::from_bytes(format, bytes)
            .to_image_data(renderer)
            .ok()
    })
}

/// The status bar's part for an image tab.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageStatus {
    pub id: PictureId,
    /// The kind of a diagram, which has no size worth a word.
    pub kind: Option<&'static str>,
    pub natural: Option<(u32, u32)>,
    pub bytes: u64,
    pub zoom: Zoom,
    /// The zoom menu is open.
    pub menu: bool,
}

/// "1280 × 720", "48.2 KiB" and the zoom, which opens a menu of Fit and
/// the steps.
pub fn status(status: &ImageStatus, cx: &mut Context<Shell>) -> impl IntoElement {
    let id = status.id;
    let menu = status.menu.then(|| {
        let item = |zoom: Zoom| {
            let current = zoom == status.zoom;
            div()
                .id(gpui_kit::SharedString::from(format!(
                    "image-zoom-{}",
                    zoom.label()
                )))
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_4))
                .cursor_pointer()
                .when(current, |r| r.bg(color(theme::SELECTED)))
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                .child(zoom.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.zoom_menu = false;
                    this.set_image_zoom(id, zoom, None, cx);
                }))
                .test_support()
        };
        gpui_kit::deferred(
            div()
                .id("image-zoom-menu")
                .absolute()
                .bottom_full()
                .right_0()
                .mb(size(theme::SPACE_4))
                .py(size(theme::SPACE_4))
                .flex()
                .flex_col()
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .shadow_lg()
                .occlude()
                .child(item(Zoom::Fit))
                .children(
                    media::ZOOM_STEPS
                        .into_iter()
                        .rev()
                        .map(|s| item(Zoom::Scale(s))),
                )
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.zoom_menu = false;
                    cx.notify();
                }))
                .test_support(),
        )
    });
    let facts = status.kind.is_none();
    let size_text = status
        .natural
        .filter(|_| facts)
        .map(|(w, h)| format!("{w} \u{d7} {h}"));
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_16))
        .children(size_text.map(|text| {
            div()
                .id("image-size")
                .aria_label(text.clone())
                .child(text)
                .test_support()
        }))
        .when(facts, |bar| {
            bar.child(
                div()
                    .id("image-bytes")
                    .child(coris_project::doc::human_size(status.bytes))
                    .test_support(),
            )
        })
        .children(status.kind.map(|kind| {
            div()
                .id("diagram-kind")
                .aria_label(kind)
                .child(kind)
                .test_support()
        }))
        .child(
            div()
                .relative()
                .child(
                    div()
                        .id("image-zoom")
                        .cursor_pointer()
                        .aria_label(format!("Zoom {}", status.zoom.label()))
                        .child(status.zoom.label())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.zoom_menu = !this.zoom_menu;
                            cx.notify();
                        }))
                        .test_support(),
                )
                .children(menu),
        )
}

/// The view of a picture: `svg` is the buffer's text for an SVG.
pub fn render(
    id: PictureId,
    picture: &Picture,
    svg: Option<&str>,
    name: &str,
    focus: &FocusHandle,
    cx: &mut Context<Shell>,
) -> AnyElement {
    if let Some(text) = svg {
        picture.draw_svg(text, cx);
    }
    let (natural, view) = {
        let drawn = picture.drawn.borrow();
        (drawn.natural, drawn.view)
    };
    let view_size = (f32::from(view.size.width), f32::from(view.size.height));
    let scale = natural.map(|n| picture.zoom.scale(n, view));
    let drawn = picture.drawn.clone();
    let measure = canvas(
        move |bounds, window, _| {
            let mut drawn = drawn.borrow_mut();
            if drawn.view != bounds {
                drawn.view = bounds;
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let message = |text: String| {
        div()
            .id("image-message")
            .absolute()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(size(theme::SPACE_10))
            .text_color(color(theme::MUTED))
            .child(text)
    };
    let failed = picture.failed();
    let image = picture.drawn.borrow().image.clone();
    let body = match (natural, scale, image) {
        _ if failed && svg.is_some() => message("This SVG could not be drawn.".into())
            .test_support()
            .into_any_element(),
        _ if failed => message(format!("{name} could not be shown as an image."))
            .child(
                chip()
                    .id("image-open-as-text")
                    .cursor_pointer()
                    .child("Open as Text")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if let PictureId::File(id) = id {
                            this.open_image_as_text(id, window, cx)
                        }
                    }))
                    .test_support(),
            )
            .test_support()
            .into_any_element(),
        (Some(natural), Some(scale), Some(image)) if view_size.0 > 0. => {
            picture.drawn.borrow_mut().scale = scale;
            let (content_w, x) = media::place(natural.0, scale, view_size.0, MARGIN);
            let (content_h, y) = media::place(natural.1, scale, view_size.1, MARGIN);
            div()
                .id("image-scroll")
                .absolute()
                .size_full()
                .overflow_scroll()
                .track_scroll(&picture.scroll)
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    if e.modifiers.secondary(cx) {
                        let dy = f32::from(e.delta.pixel_delta(px(20.)).y);
                        this.zoom_image_by(id, 2f32.powf(dy / 200.), e.position, cx);
                        cx.stop_propagation();
                    }
                }))
                .on_pinch(cx.listener(move |this, e: &PinchEvent, _, cx| {
                    this.zoom_image_by(id, 1. + e.delta, e.position, cx);
                }))
                .child(
                    div().relative().w(px(content_w)).h(px(content_h)).child(
                        div()
                            .id("image")
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .w(px(natural.0 * scale))
                            .h(px(natural.1 * scale))
                            .child(checkerboard())
                            .child(img(ImageSource::Render(image)).absolute().size_full())
                            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                                this.step_image_zoom(id, e.modifiers().alt, Some(e.position()), cx)
                            }))
                            .test_support(),
                    ),
                )
                .into_any_element()
        }
        _ => div().into_any_element(),
    };
    div()
        .id("image-view")
        .track_focus(focus)
        .size_full()
        .relative()
        .overflow_hidden()
        .font_family(cx.global::<crate::widgets::Fonts>().ui.clone())
        .text_size(theme::text(theme::TEXT_BASE))
        .bg(color(match id {
            PictureId::File(_) => theme::BACKGROUND,
            // The background a diagram is drawn on, so it has no edge.
            PictureId::Diagram(_) => theme::SUNKEN,
        }))
        .child(measure)
        .child(body)
        .test_support()
        .into_any_element()
}

/// The checkerboard behind a picture, painted only where it shows.
fn checkerboard() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, (), window, _| {
            let visible = bounds.intersect(&window.content_mask().bounds);
            if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
                return;
            }
            window.paint_quad(gpui_kit::fill(visible, color(theme::PANEL)));
            let left = f32::from(visible.origin.x - bounds.origin.x);
            let top = f32::from(visible.origin.y - bounds.origin.y);
            let (first_col, first_row) = ((left / TILE) as i32, (top / TILE) as i32);
            let cols = (f32::from(visible.size.width) / TILE).ceil() as i32 + 1;
            let rows = (f32::from(visible.size.height) / TILE).ceil() as i32 + 1;
            for row in first_row..first_row + rows {
                for col in first_col..first_col + cols {
                    if (row + col) % 2 != 0 {
                        continue;
                    }
                    let tile = Bounds::new(
                        bounds.origin + point(px(col as f32 * TILE), px(row as f32 * TILE)),
                        gpui_kit::size(px(TILE), px(TILE)),
                    )
                    .intersect(&visible);
                    if tile.size.width > px(0.) && tile.size.height > px(0.) {
                        window.paint_quad(gpui_kit::fill(tile, color(theme::ELEVATED)));
                    }
                }
            }
        },
    )
    .absolute()
    .size_full()
}

impl Shell {
    /// A click zooms one step in, an Alt-click one step out, around the
    /// pointer; the zoom menu passes no pointer and zooms around the middle.
    pub(crate) fn step_image_zoom(
        &mut self,
        id: PictureId,
        out: bool,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let Some(to) = self.picture(id, cx).and_then(|p| p.step(out)) else {
            return;
        };
        self.set_image_zoom(id, Zoom::Scale(to), at, cx);
    }

    /// Wheel and pinch zoom: the scale drawn times `factor`.
    fn zoom_image_by(
        &mut self,
        id: PictureId,
        factor: f32,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(scale) = self.picture(id, cx).map(|p| p.scale()) else {
            return;
        };
        let to = media::clamp_zoom(scale * factor);
        self.set_image_zoom(id, Zoom::Scale(to), Some(at), cx);
    }

    /// Sets the zoom of the image tab `id`, keeping the point under `at`.
    pub(crate) fn set_image_zoom(
        &mut self,
        id: PictureId,
        zoom: Zoom,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let Some(picture) = self.picture(id, cx) else {
            return;
        };
        let scroll = match zoom {
            Zoom::Scale(to) => picture.scroll_for(to, at),
            Zoom::Fit => Some(Point::default()),
        };
        match id {
            PictureId::File(id) => self.editors.update(cx, |e, cx| e.set_zoom(id, zoom, cx)),
            PictureId::Diagram(id) => self.set_diagram_zoom(id, zoom),
        }
        if let Some(offset) = scroll {
            picture.scroll.set_offset(offset);
        }
        cx.notify();
    }

    /// "Open as Text" on an image that could not be decoded.
    fn open_image_as_text(
        &mut self,
        id: DocId,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let opened = self
            .editors
            .update(cx, |e, cx| e.open_as_text(id, window, cx));
        if let Err(e) = opened {
            crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
        }
    }

    /// The status bar's part while the active tab shows a picture.
    pub(crate) fn image_status(&self, cx: &App) -> Option<ImageStatus> {
        if let crate::CenterTab::Diagram(id) = self.center {
            let tab = self.diagram_tab(id)?;
            return Some(ImageStatus {
                id: PictureId::Diagram(id),
                kind: Some(Diagrams::kind_of(&tab.source, cx)?),
                natural: None,
                bytes: 0,
                zoom: tab.picture.zoom,
                menu: self.zoom_menu,
            });
        }
        let id = self.active_doc()?;
        let doc = self.editors.read(cx).doc(id)?;
        let picture = doc.picture.as_ref()?;
        let bytes = if picture.kind.is_raster() {
            picture.bytes
        } else if doc.preview {
            doc.state.read(cx).value().len() as u64
        } else {
            return None;
        };
        let kind = if coris_project::diagram::is_diagram_file(&doc.path) {
            let source = doc.state.read(cx).value();
            Some(Diagrams::kind_of(&source, cx)?)
        } else {
            None
        };
        Some(ImageStatus {
            id: PictureId::File(id),
            kind,
            natural: picture.natural(),
            bytes,
            zoom: picture.zoom,
            menu: self.zoom_menu,
        })
    }

    fn picture(&self, id: PictureId, cx: &App) -> Option<Picture> {
        match id {
            PictureId::File(id) => self.editors.read(cx).doc(id)?.picture.clone(),
            PictureId::Diagram(id) => Some(self.diagram_tab(id)?.picture.clone()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    /// A 4 × 2 png, red at half opacity.
    pub(crate) const PNG: [u8; 74] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 6,
        0, 0, 0, 127, 168, 125, 99, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 208,
        128, 140, 25, 208, 5, 0, 209, 142, 11, 249, 46, 202, 90, 28, 0, 0, 0, 0, 73, 69, 78, 68,
        174, 66, 96, 130,
    ];
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="60"><rect width="120" height="60" fill="#61afef"/></svg>"##;

    /// Opens `rel` from the Explorer and lets it decode.
    fn open_row(cx: &mut TestAppContext, o: &Opened, rel: &str) {
        click(cx, o.window, &format!("files-row-proj-{rel}"));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_png_opens_as_a_picture_and_the_status_bar_describes_it(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| std::fs::write(p.join("dot.png"), PNG).unwrap());
        open_row(cx, &o, "dot.png");
        assert!(present(cx, o.window, "image"));
        assert!(!present(cx, o.window, "blame-toggle"));
        assert!(!present(cx, o.window, "cursor-position"));
        assert_eq!(label(cx, o.window, "image-size"), "4 \u{d7} 2");
        assert_eq!(label(cx, o.window, "image-zoom"), "Zoom Fit");
        // Save writes nothing: the file keeps its bytes.
        let path = o.proj().join("dot.png");
        let shell = o.shell.clone();
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                let id = s.active_doc().unwrap();
                s.editors.update(cx, |e, cx| e.save(id, cx)).unwrap();
            })
        });
        assert_eq!(std::fs::read(path).unwrap(), PNG);
    }

    #[gpui_kit::test]
    fn clicks_and_the_menu_set_the_zoom(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| std::fs::write(p.join("dot.png"), PNG).unwrap());
        open_row(cx, &o, "dot.png");
        // A small image fits at 100 %; a click goes one step up.
        click(cx, o.window, "image");
        assert_eq!(label(cx, o.window, "image-zoom"), "Zoom 150%");
        click(cx, o.window, "image-zoom");
        assert!(present(cx, o.window, "image-zoom-menu"));
        click(cx, o.window, "image-zoom-2000%");
        assert!(!present(cx, o.window, "image-zoom-menu"));
        assert_eq!(label(cx, o.window, "image-zoom"), "Zoom 2000%");
        // At the last step a click does nothing.
        click(cx, o.window, "image");
        assert_eq!(label(cx, o.window, "image-zoom"), "Zoom 2000%");
        click(cx, o.window, "image-zoom");
        click(cx, o.window, "image-zoom-Fit");
        assert_eq!(label(cx, o.window, "image-zoom"), "Zoom Fit");
    }

    #[gpui_kit::test]
    fn an_image_that_cannot_be_decoded_offers_its_text(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "fake.png", "not a picture\n"));
        open_row(cx, &o, "fake.png");
        assert!(!present(cx, o.window, "image"));
        assert!(present(cx, o.window, "image-open-as-text"));
        click(cx, o.window, "image-open-as-text");
        assert!(!present(cx, o.window, "image-view"));
        assert!(present(cx, o.window, "cursor-position"));
    }

    #[gpui_kit::test]
    fn an_svg_opens_rendered_and_draws_its_unsaved_text(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "logo.svg", SVG));
        open_row(cx, &o, "logo.svg");
        assert!(present(cx, o.window, "image"));
        assert_eq!(label(cx, o.window, "markdown-toggle"), "Show Source");
        assert_eq!(label(cx, o.window, "image-size"), "120 \u{d7} 60");
        click(cx, o.window, "markdown-toggle");
        assert!(!present(cx, o.window, "image-view"));
        assert!(present(cx, o.window, "cursor-position"));
        // An edit that breaks it shows in the picture before any save.
        let shell = o.shell.clone();
        let state = cx.update(|cx| {
            let s = shell.read(cx);
            let id = s.active_doc().unwrap();
            s.editors.read(cx).doc(id).unwrap().state.clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| s.insert("oops", window, cx))
        })
        .unwrap();
        click(cx, o.window, "markdown-toggle");
        assert!(present(cx, o.window, "image-message"));
        assert_eq!(label(cx, o.window, "markdown-toggle"), "Show Source");
    }
}
