//! Pictures an agent's tools returned, under their steps in the chat and
//! large over the window (`088` US3, contracts/ui.md "Pictures"). What a
//! picture is and its limits are `coris_agent::pictures`; here it is decoded
//! off the interface's thread and drawn.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use coris_agent::pictures::{LeftOut, PictureData, first_frame};
use coris_agent::{SessionId, ToolCall, ToolPicture};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Pixels, RenderImage, RenderOnce, Role,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Task, TestSupportExt as _,
    WeakEntity, Window, div, img, px,
};

use crate::Shell;
use crate::chat::{act, link};
use crate::question_card::clock;
use crate::theme::{self, color, size};

/// The most decoded pictures a window keeps: those used last.
const KEPT: usize = 16;
/// The room around a picture shown large.
const LARGE_MARGIN: f32 = 48.;
const BORDER: f32 = 1.;

enum State {
    Loading { _task: Task<()> },
    Done(Arc<RenderImage>),
    Broken,
}

struct Decoded {
    /// Keeps the data, so that its address stays the entry's own.
    _data: PictureData,
    state: State,
    /// The frame and the place in it that last asked for the picture.
    asked: (u64, usize),
}

/// The pictures of one window.
#[derive(Default)]
pub(crate) struct Pictures {
    /// By the address of the picture's data.
    decoded: HashMap<usize, Decoded>,
    frame: u64,
    asks: usize,
    /// The pictures shown whole: the call and the picture's place in it.
    whole: HashSet<(SessionId, String, usize)>,
    /// The one shown large, and its name.
    pub large: Option<(ToolPicture, String)>,
}

impl Pictures {
    /// A new frame begins: what it does not ask for may go.
    pub fn next_frame(&mut self) {
        self.frame += 1;
        self.asks = 0;
    }

    /// Whether nothing is being decoded, for a screenshot to wait for.
    #[cfg(feature = "visual-test")]
    pub fn is_idle(&self) -> bool {
        !(self.decoded.values()).any(|d| matches!(d.state, State::Loading { .. }))
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.decoded.len()
    }
}

impl Shell {
    /// The pixels of a picture; `None` while it is decoded or waits for room,
    /// an error when it cannot be drawn. Called by each frame that shows it.
    fn tool_picture(
        &mut self,
        data: &PictureData,
        cx: &mut Context<Self>,
    ) -> Option<Result<Arc<RenderImage>, ()>> {
        let pictures = &mut self.pictures;
        pictures.asks += 1;
        let asked = (pictures.frame, pictures.asks);
        let key = data.0.as_ptr().addr();
        if let Some(decoded) = pictures.decoded.get_mut(&key) {
            decoded.asked = asked;
            return match &decoded.state {
                State::Loading { .. } => None,
                State::Done(image) => Some(Ok(image.clone())),
                State::Broken => Some(Err(())),
            };
        }
        if pictures.decoded.len() >= KEPT {
            let (&oldest, decoded) = pictures.decoded.iter().min_by_key(|(_, d)| d.asked)?;
            // All the others are on screen: this one waits.
            if decoded.asked.0 == pictures.frame {
                return None;
            }
            if let Some(gone) = pictures.decoded.remove(&oldest)
                && let State::Done(image) = gone.state
            {
                cx.drop_image(image, None);
            }
        }
        let held = data.clone();
        let decoding = cx.background_spawn(async move {
            let mut image = first_frame(&held.0)?;
            // GPUI draws BGRA.
            for pixel in image.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            Some(RenderImage::new(vec![image::Frame::new(image)]))
        });
        let _task = cx.spawn(async move |this, cx| {
            let image = decoding.await;
            this.update(cx, |this, cx| {
                if let Some(decoded) = this.pictures.decoded.get_mut(&key) {
                    decoded.state = match image {
                        Some(image) => State::Done(Arc::new(image)),
                        None => State::Broken,
                    };
                }
                cx.notify();
            })
            .ok();
        });
        pictures.decoded.insert(
            key,
            Decoded {
                _data: data.clone(),
                state: State::Loading { _task },
                asked,
            },
        );
        None
    }

    fn toggle_whole(&mut self, key: &(SessionId, String, usize), cx: &mut Context<Self>) {
        if !self.pictures.whole.remove(key) {
            self.pictures.whole.insert(key.clone());
        }
        if let Some(s) = self.agents.read(cx).session(&key.0) {
            s.list.pause_following_tail();
        }
        cx.notify();
    }

    pub(crate) fn close_picture(&mut self, cx: &mut Context<Self>) {
        self.pictures.large = None;
        cx.notify();
    }

    /// The picture shown large, over the window.
    pub(crate) fn picture_overlay(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (picture, name) = self.pictures.large.as_ref()?;
        let (w, h) = picture.size?;
        let room = window.viewport_size();
        let fit = |side: u32, room: Pixels| (f32::from(room) - 2. * LARGE_MARGIN) / side as f32;
        let scale = fit(w, room.width).min(fit(h, room.height)).clamp(0.01, 1.);
        Some(
            div()
                .id("picture-large")
                .role(Role::Button)
                .aria_label(format!("{name}. Close"))
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui_kit::black().opacity(theme::OVERLAY_OPACITY))
                .on_click(cx.listener(|this, _, _, cx| this.close_picture(cx)))
                .child(
                    div()
                        .id("picture-large-image")
                        .w(px(w as f32 * scale))
                        .h(px(h as f32 * scale))
                        .child(Drawn {
                            picture: picture.clone(),
                            shell: cx.entity().downgrade(),
                        })
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        )
    }
}

/// Fills its parent with a picture, once it is decoded.
#[derive(IntoElement)]
struct Drawn {
    picture: ToolPicture,
    shell: WeakEntity<Shell>,
}

impl RenderOnce for Drawn {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let image = self.picture.data.as_ref().and_then(|data| {
            let ask = self
                .shell
                .update(cx, |this, cx| this.tool_picture(data, cx));
            ask.ok().flatten()
        });
        let (image, broken) = match image {
            Some(Ok(image)) => (Some(image), None),
            Some(Err(())) => (None, broken(&self.picture)),
            None => (None, None),
        };
        div()
            .size_full()
            .children(image.map(|image| {
                img(image)
                    .id("tool-picture-image")
                    .size_full()
                    // Inside the frame's border; a frame does not clip to its
                    // corners.
                    .rounded(size(theme::RADIUS_BUTTON - 1.))
                    .object_fit(ObjectFit::Fill)
                    .test_support()
            }))
            .children(broken.map(|line| div().p(size(theme::SPACE_10)).child(line)))
    }
}

/// The line of a picture whose head could be read and whose rest could not.
fn broken(picture: &ToolPicture) -> Option<String> {
    let mut picture = picture.clone();
    picture.leave_out(LeftOut::Broken);
    picture.line()
}

/// Where the pictures of a row are drawn.
pub(crate) struct Place<'a> {
    /// The row, for the names of its parts.
    pub row: String,
    /// The room for a picture, across.
    pub column: Pixels,
    pub shell: &'a WeakEntity<Shell>,
    pub sid: &'a SessionId,
}

/// The pictures these calls returned, and a line for each that is not shown;
/// `None` when there are none.
pub(crate) fn under<'a>(
    calls: impl IntoIterator<Item = &'a ToolCall>,
    at: &Place,
) -> Option<AnyElement> {
    let mut rows = Vec::new();
    for call in calls {
        for (n, picture) in call.pictures.iter().enumerate() {
            let id = format!("{}-{}", at.row, rows.len());
            rows.push(match picture.line() {
                Some(line) => note(id, line),
                None => Framed::new(call, n, picture, id, at).into_any_element(),
            });
        }
        if call.lost_picture() {
            let line = "The agent took a picture but did not pass it on.";
            rows.push(note(format!("{}-{}", at.row, rows.len()), line.into()));
        }
    }
    (!rows.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .py(size(theme::SPACE_6))
            .children(rows)
            .into_any_element()
    })
}

fn note(id: String, line: String) -> AnyElement {
    div()
        .id(ElementId::Name(format!("picture-note-{id}").into()))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_10))
        .border_1()
        .border_dashed()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_BUTTON))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .aria_label(line.clone())
        .child(line)
        .test_support()
        .into_any_element()
}

/// A picture under its step: cut when it is tall, until the user asks for all
/// of it.
#[derive(IntoElement)]
struct Framed {
    picture: ToolPicture,
    name: String,
    /// `<row>-<n>`, the end of its parts' names.
    id: String,
    size: (f32, f32),
    key: (SessionId, String, usize),
    shell: WeakEntity<Shell>,
}

impl Framed {
    fn new(call: &ToolCall, n: usize, picture: &ToolPicture, id: String, at: &Place) -> Self {
        let (w, h) = picture.size.unwrap_or((1, 1));
        let width = (w as f32).min(f32::from(at.column) - 2. * BORDER).max(1.);
        let tool = (call.mcp.as_ref()).map_or_else(|| call.title.clone(), |mcp| mcp.label());
        Framed {
            picture: picture.clone(),
            name: format!("Picture from {tool}, {}", clock(picture.at)),
            id,
            size: (width, (width * h as f32 / w as f32).max(1.)),
            key: (at.sid.clone(), call.id.clone(), n),
            shell: at.shell.clone(),
        }
    }
}

impl RenderOnce for Framed {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Framed {
            picture,
            name,
            id,
            size: (width, height),
            key,
            shell,
        } = self;
        let whole = (shell.upgrade()).is_some_and(|s| s.read(cx).pictures.whole.contains(&key));
        let tall = height + 2. * BORDER > theme::PICTURE_HEIGHT;
        let shown = if whole || !tall {
            height + 2. * BORDER
        } else {
            theme::PICTURE_HEIGHT
        };
        let large = (picture.clone(), name.clone());
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(size(theme::SPACE_4))
            .child(
                div()
                    .id(ElementId::Name(format!("picture-{id}").into()))
                    .w(px(width + 2. * BORDER))
                    .h(px(shown))
                    .overflow_hidden()
                    .rounded(size(theme::RADIUS_BUTTON))
                    // Cut: the picture goes on below.
                    .when(tall && !whole, |d| d.rounded_b(px(0.)))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::SUNKEN))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .cursor_pointer()
                    .role(Role::Button)
                    .aria_label(name)
                    .on_click(act(&shell, move |this, _, cx| {
                        this.pictures.large = Some(large.clone());
                        cx.notify();
                    }))
                    .child(div().w_full().h(px(height)).child(Drawn {
                        picture,
                        shell: shell.clone(),
                    }))
                    .test_support(),
            )
            .when(tall, |d| {
                let label = if whole {
                    "Show less"
                } else {
                    "Show all of the picture"
                };
                let id = ElementId::Name(format!("picture-all-{id}").into());
                d.child(
                    link(id, label)
                        .text_size(theme::text(theme::TEXT_SM))
                        .role(Role::Button)
                        .aria_label(label)
                        .on_click(act(&shell, move |this, _, cx| this.toggle_whole(&key, cx)))
                        .test_support(),
                )
            })
    }
}
