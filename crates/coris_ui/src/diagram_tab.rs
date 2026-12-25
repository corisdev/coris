//! A diagram alone in a center tab (`079` US3): the zoom of the image view,
//! its picture saved or copied, and the text it came from followed.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use coris_agent::{Entry, SessionId};
use coris_project::diagram::{self, Diagram};
use coris_project::media::MediaKind;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, DevicePixels, Div,
    FocusHandle, Image, ImageFormat, InteractiveElement as _, IntoElement as _, MouseButton,
    MouseDownEvent, ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, SvgRenderer, SvgSize, TestSupportExt as _, Window, div,
};

use crate::diagrams::{self, Diagrams, MAX_SIDE, Place, Spot};
use crate::editor::DocId;
use crate::icons::{Codicon, codicon};
use crate::image_view::{Picture, PictureId, Zoom};
use crate::theme::{self, color, size};
use crate::toast::{Toast, show};
use crate::{CenterTab, Shell};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiagramTabId(pub usize);

/// The text a diagram came from, and which of its diagrams it is.
#[derive(Clone, Debug, PartialEq)]
enum Origin {
    /// The agent's message of that time.
    Message {
        session: SessionId,
        at: u64,
        index: usize,
    },
    Plan {
        session: SessionId,
        at: u64,
        index: usize,
    },
    File {
        doc: DocId,
        index: usize,
    },
    /// A finished text with no place of its own.
    Fixed(Spot),
}

pub(crate) struct DiagramTab {
    pub id: DiagramTabId,
    origin: Origin,
    /// The last text found at the origin.
    pub source: SharedString,
    /// The title of the last picture, else its kind.
    name: String,
    pub picture: Picture,
    /// Show Source.
    as_text: bool,
    focus: FocusHandle,
}

/// What a tab bar shows of a diagram's tab.
pub struct DiagramTabInfo {
    pub id: DiagramTabId,
    pub name: String,
}

impl Shell {
    pub(crate) fn diagram_tab(&self, id: DiagramTabId) -> Option<&DiagramTab> {
        self.diagram_tabs.iter().find(|t| t.id == id)
    }

    fn diagram_tab_mut(&mut self, id: DiagramTabId) -> Option<&mut DiagramTab> {
        self.diagram_tabs.iter_mut().find(|t| t.id == id)
    }

    pub(crate) fn diagram_tab_infos(&self) -> Vec<DiagramTabInfo> {
        let info = |t: &DiagramTab| DiagramTabInfo {
            id: t.id,
            name: t.name.clone(),
        };
        self.diagram_tabs.iter().map(info).collect()
    }

    /// Open in Tab: the tab of the diagram at `spot`, or a new one.
    pub(crate) fn open_diagram(
        &mut self,
        spot: &Spot,
        source: &SharedString,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let origin = self
            .origin(spot, source, cx)
            .unwrap_or_else(|| Origin::Fixed(spot.clone()));
        let open = self.diagram_tabs.iter().find(|t| t.origin == origin);
        let (id, focus) = match open {
            Some(tab) => (tab.id, tab.focus.clone()),
            None => {
                let id = DiagramTabId(self.next_diagram_tab);
                self.next_diagram_tab += 1;
                let focus = cx.focus_handle();
                self.diagram_tabs.push(DiagramTab {
                    id,
                    origin,
                    source: source.clone(),
                    name: name.to_owned(),
                    picture: Picture::new(MediaKind::Svg, 0),
                    as_text: false,
                    focus: focus.clone(),
                });
                (id, focus)
            }
        };
        self.select_center(CenterTab::Diagram(id), cx);
        window.focus(&focus, cx);
    }

    fn origin(&self, spot: &Spot, source: &str, cx: &App) -> Option<Origin> {
        let agents = self.agents.read(cx);
        // The texts of a plan start after its title, some at one of its parts.
        let plan = |session: &SessionId, at: u64, part: usize| {
            let s = agents.session(session)?;
            let read = s
                .plans
                .read(s.conversation.plan_at(at)?.1, agents.chat_font_size);
            let text = self.origin_text(&plan_origin(session, at), cx)?;
            let from = text.len() - read.body().len();
            let part = read.parts.get(part).map_or(0, |p| p.range.start);
            let index = nearest(&text, source, from + part + spot.start)?;
            Some(Origin::Plan {
                session: session.clone(),
                at,
                index,
            })
        };
        match &spot.place {
            Place::Message { session, row } => {
                let s = agents.session(session)?;
                let Entry::Agent { text, at, .. } = s.conversation.entries().get(*row)? else {
                    return None;
                };
                Some(Origin::Message {
                    session: session.clone(),
                    at: *at,
                    index: nearest(text, source, spot.start)?,
                })
            }
            Place::Plan { session, row, part } => {
                let s = agents.session(session)?;
                let Entry::PlanReview(p) = s.conversation.entries().get(*row)? else {
                    return None;
                };
                plan(session, p.at, *part)
            }
            Place::PlanPart { tab, part } => {
                let (session, at) = self.plan_of_tab(*tab)?;
                plan(&session, at, *part)
            }
            Place::File(doc) => {
                let text = self.editors.read(cx).text(*doc, cx)?;
                Some(Origin::File {
                    doc: *doc,
                    index: nearest(&text, source, spot.start)?,
                })
            }
            Place::Fixed { .. } | Place::Alone(_) => None,
        }
    }

    /// The text of an origin, while it is there.
    fn origin_text(&self, origin: &Origin, cx: &App) -> Option<String> {
        let agents = self.agents.read(cx);
        match origin {
            Origin::Message { session, at, .. } => {
                let entries = agents.session(session)?.conversation.entries();
                entries.iter().find_map(|e| match e {
                    Entry::Agent { text, at: a, .. } if a == at => Some(text.clone()),
                    _ => None,
                })
            }
            Origin::Plan { session, at, .. } => {
                let s = agents.session(session)?;
                Some(s.conversation.plan_at(*at)?.1.text.clone())
            }
            Origin::File { doc, .. } => self.editors.read(cx).text(*doc, cx),
            Origin::Fixed(_) => None,
        }
    }

    /// Reads the text a tab shows a diagram of again; what is gone, or still
    /// arriving, leaves the last one (US3.3).
    fn follow_diagram(&mut self, id: DiagramTabId, cx: &App) {
        let Some(tab) = self.diagram_tab(id) else {
            return;
        };
        let index = match tab.origin {
            Origin::Message { index, .. }
            | Origin::Plan { index, .. }
            | Origin::File { index, .. } => index,
            Origin::Fixed(_) => return,
        };
        let Some(text) = self.origin_text(&tab.origin, cx) else {
            return;
        };
        let block = diagram::blocks(&text).into_iter().nth(index);
        if let Some(block) = block.filter(|b| b.closed && b.source != tab.source.as_ref())
            && let Some(tab) = self.diagram_tab_mut(id)
        {
            tab.source = block.source.into();
        }
    }

    pub(crate) fn close_diagram_tab(&mut self, id: DiagramTabId, cx: &mut Context<Self>) {
        let Some(ix) = self.diagram_tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.diagram_tabs.remove(ix).picture.release(cx);
        if self.center == CenterTab::Diagram(id) {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }

    pub(crate) fn set_diagram_zoom(&mut self, id: DiagramTabId, zoom: Zoom) {
        if let Some(tab) = self.diagram_tab_mut(id) {
            tab.picture.zoom = zoom;
        }
    }

    pub(crate) fn diagram_body(&mut self, id: DiagramTabId, cx: &mut Context<Self>) -> AnyElement {
        self.follow_diagram(id, cx);
        let drawn = self.drawn_diagram(id, cx);
        let Some(tab) = self.diagram_tab_mut(id) else {
            return div().into_any_element();
        };
        if let Some(drawn) = drawn {
            tab.name = match &drawn.title {
                Some(title) => title.clone(),
                None => drawn.kind.label().to_owned(),
            };
        }
        // No place an agent could be asked from.
        let place = Place::Alone(id);
        let (picture, focus) = (tab.picture.clone(), tab.focus.clone());
        let (source, as_text) = (tab.source.clone(), tab.as_text);
        let id = PictureId::Diagram(id);
        diagrams::alone(id, place, &picture, source, as_text, &focus, cx)
    }

    fn drawn_diagram(&self, id: DiagramTabId, cx: &mut Context<Self>) -> Option<Arc<Diagram>> {
        let source = self.diagram_tab(id)?.source.clone();
        let answer = Diagrams::global(cx).update(cx, |d, cx| d.ask(&source, cx));
        Some(answer?.ok()?.diagram)
    }

    /// Save as SVG…, Copy as Image and Show Source, while there is a picture.
    pub(crate) fn diagram_toolbar(
        &mut self,
        id: DiagramTabId,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.follow_diagram(id, cx);
        self.drawn_diagram(id, cx)?;
        let as_text = self.diagram_tab(id)?.as_text;
        let button = |name: &'static str, label: &'static str, icon| {
            crate::sidebar::action(name, label, icon).tab_index(0)
        };
        let (label, icon) = match as_text {
            true => ("Show Diagram", Codicon::Graph),
            false => ("Show Source", Codicon::Code),
        };
        let bar = div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_2))
            .pr(size(theme::SPACE_8))
            .child(
                button("diagram-save", "Save as SVG\u{2026}", Codicon::SaveAs)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.save_diagram(id, window, cx)
                    }))
                    .test_support(),
            )
            .child(
                button("diagram-copy-image", "Copy as Image", Codicon::Copy)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.copy_diagram(id, window, cx)
                    }))
                    .test_support(),
            )
            .child(
                button("diagram-as-text", label, icon)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(tab) = this.diagram_tab_mut(id) {
                            tab.as_text = !as_text;
                        }
                        cx.notify();
                    }))
                    .test_support(),
            );
        Some(bar.into_any_element())
    }

    fn save_diagram(&mut self, id: DiagramTabId, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(diagram), Some(tab)) = (self.drawn_diagram(id, cx), self.diagram_tab(id)) else {
            return;
        };
        let name = crate::session_menu::file_name(&tab.name, "svg");
        let rx = cx.prompt_for_new_path(&self.diagram_folder(tab, cx), Some(&name));
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let written = std::fs::write(&path, &diagram.svg);
                cx.update(|window, cx| {
                    if let Err(e) = written {
                        let text = format!("Could not write {}: {e}", path.display());
                        show(Toast::error(text), window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Where the dialog starts: beside the text the diagram came from.
    fn diagram_folder(&self, tab: &DiagramTab, cx: &App) -> PathBuf {
        let session = |id| {
            let s = self.agents.read(cx).session(id)?;
            Some(s.info.folder.clone())
        };
        let folder = match &tab.origin {
            Origin::Message { session: s, .. } | Origin::Plan { session: s, .. } => session(s),
            Origin::File { doc, .. } => {
                (self.editors.read(cx).doc(*doc)).and_then(|d| Some(d.path.parent()?.to_path_buf()))
            }
            Origin::Fixed(spot) => match &spot.place {
                Place::Fixed { session: s, .. } => session(s),
                _ => None,
            },
        };
        folder
            .or_else(|| Some(self.workspace.projects.first()?.root.clone()))
            .unwrap_or_default()
    }

    fn copy_diagram(&mut self, id: DiagramTabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(diagram) = self.drawn_diagram(id, cx) else {
            return;
        };
        let renderer = cx.svg_renderer();
        let png = cx.background_spawn(async move { png(&diagram, &renderer) });
        cx.spawn_in(window, async move |_, cx| {
            let png = png.await;
            cx.update(|window, cx| match png {
                Some(png) => {
                    let image = Image::from_bytes(ImageFormat::Png, png);
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                }
                None => show(Toast::error("Could not copy the diagram"), window, cx),
            })
            .ok();
        })
        .detach();
    }
}

fn plan_origin(session: &SessionId, at: u64) -> Origin {
    Origin::Plan {
        session: session.clone(),
        at,
        index: 0,
    }
}

/// Which diagram of `text` has this source; the nearest to `start` when the
/// text has it twice.
fn nearest(text: &str, source: &str, start: usize) -> Option<usize> {
    diagram::blocks(text)
        .into_iter()
        .filter(|b| b.source == source)
        .min_by_key(|b| b.range.start.abs_diff(start))
        .map(|b| b.index)
}

/// A diagram at twice its size, at most 8,192 px on its long side.
fn png(diagram: &Diagram, renderer: &SvgRenderer) -> Option<Vec<u8>> {
    let (w, h) = diagram.size;
    let scale = (MAX_SIDE / w.max(h)).min(2.);
    let side = |v: f32| ((v * scale).round() as i32).max(1);
    let (w, h) = (side(w), side(h));
    let svg = renderer.parse_svg(diagram.svg.as_bytes()).ok()?;
    let exact = SvgSize::ExactSize(gpui_kit::size(DevicePixels(w), DevicePixels(h)));
    let image = renderer.render_parsed(&svg, exact).ok()?;
    // GPUI's order is blue first. The background covers it all, so no pixel
    // is transparent.
    let mut pixels = image.as_bytes(0)?.to_vec();
    pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|p| p.swap(0, 2));
    let pixels = image::RgbaImage::from_raw(w as u32, h as u32, pixels)?;
    let mut png = Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

pub(crate) fn tab(
    info: &DiagramTabInfo,
    base: Stateful<Div>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = info.id;
    let tab = CenterTab::Diagram(id);
    base.flex_shrink_0()
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _, _, cx| this.close_diagram_tab(id, cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.open_tab_menu(tab, event.position, cx)
            }),
        )
        .child(codicon(Codicon::Graph, theme::SPACE_14, theme::MUTED))
        .child(
            div()
                .max_w(size(theme::PLAN_MENU_WIDTH))
                .truncate()
                .child(info.name.clone()),
        )
        .child(
            div()
                .id(crate::chat::eid("close-diagram", id.0))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.close_diagram_tab(id, cx)
                }))
                .test_support(),
        )
        .map(|el| crate::groups_view::draggable_tab(el, tab, &info.name))
        .aria_label(info.name.clone())
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests;
