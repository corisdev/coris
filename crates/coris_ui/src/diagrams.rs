//! Mermaid diagrams in Markdown (`079`): the pictures, drawn off the UI
//! thread and kept, and the block that shows one in a text, with its source
//! and its buttons. What a text means and why it is not drawn come from
//! `coris_project::diagram`.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher as _};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use coris_agent::SessionId;
use coris_project::diagram::{self, Cancel, Diagram, Look, Measure, Refusal, TextRun};
use futures::FutureExt as _;
use futures::channel::oneshot;
use gpui_kit::component::text::{MarkdownExtensions, MarkdownNode, TextView, markdown_ast};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, DevicePixels, ElementId,
    Entity, EventEmitter, FocusHandle, Global, ImageSource, InteractiveElement as _,
    IntoElement as _, ListOffset, ListState, ParentElement as _, Pixels, RenderImage, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, SvgRenderer, SvgSize, SvgTextFont,
    TestSupportExt as _, WeakEntity, Window, canvas, div, img, px,
};

use crate::Shell;
use crate::diagram_tab::DiagramTabId;
use crate::editor::DocId;
use crate::icons::{Codicon, codicon};
use crate::image_view::{self, PictureId};
use crate::plan_tab::PlanTabId;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// How many are drawn at once.
const AT_ONCE: usize = 2;
/// How many pictures and refusals are kept.
const KEPT: usize = 64;
/// The interface waits no longer: a step of the library may not stop.
const PATIENCE: Duration = Duration::from_millis(2500);
/// GPUI's own threads have small stacks, and an overflow ends the program.
const STACK: usize = 8 << 20;
/// Drawn at twice the shown size, so it is sharp on a Retina screen.
const DENSITY: f32 = 2.;
/// The longest side drawn, in pixels.
pub(crate) const MAX_SIDE: f32 = 8192.;

const NODE: &str = "coris-diagram";

/// Where a text with diagrams is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Place {
    /// The agent's message at `row` of a session.
    Message { session: SessionId, row: usize },
    /// The card of the plan at `row`; its text may be cut into pieces, each
    /// from a part of the plan.
    Plan {
        session: SessionId,
        row: usize,
        part: usize,
    },
    /// The part `part` of a plan in its own tab.
    PlanPart { tab: PlanTabId, part: usize },
    /// The preview of a file.
    File(DocId),
    /// A tab of its own.
    Alone(DiagramTabId),
    /// A finished text with no place of its own, in `row` of a session: a
    /// sub-agent's answer, an earlier attempt.
    Fixed {
        session: SessionId,
        row: Option<usize>,
        name: ElementId,
    },
}

/// One diagram in a text: its place, where its block starts, and its text,
/// so that another text in that place starts afresh.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Spot {
    pub place: Place,
    pub start: usize,
    text: u64,
}

impl Spot {
    pub fn new(place: Place, start: usize, source: &str) -> Self {
        Self {
            place,
            start,
            text: hash(source),
        }
    }
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// A diagram and its pixels, as wide as a text column at most.
#[derive(Clone)]
pub(crate) struct Picture {
    pub diagram: Arc<Diagram>,
    pub image: Arc<RenderImage>,
}

pub(crate) type Answer = Result<Picture, Refusal>;

/// What a thread needs to draw one.
struct Job {
    source: SharedString,
    look: Look,
    renderer: SvgRenderer,
    cancel: Cancel,
}

/// Starts a job; its answer comes when it ends.
type Draw = Rc<dyn Fn(Job, &App) -> oneshot::Receiver<Answer>>;

enum State {
    Waiting { source: SharedString, look: Look },
    Drawing,
    Done(Answer),
}

struct Entry {
    state: State,
    /// When it was last asked for, in [`Diagrams::asks`].
    asked: u64,
    /// The drawings that had ended by then.
    round: u64,
    /// The sources on screen that wait for it, as last laid out.
    waiting: HashMap<Spot, Bounds<Pixels>>,
}

/// A picture, or a reason, takes the place of these sources.
pub(crate) struct Settled {
    spots: Vec<(Spot, Bounds<Pixels>)>,
    answer: Answer,
}

/// The diagrams of the app: at most two are drawn at once, the last asked for
/// first, and the 64 used last are kept.
pub(crate) struct Diagrams {
    entries: HashMap<u64, Entry>,
    asks: u64,
    rounds: u64,
    running: usize,
    /// Diagrams that show their source by the user's choice, and where it
    /// was last laid out.
    sources: HashMap<Spot, Option<Bounds<Pixels>>>,
    draw: Draw,
}

impl EventEmitter<Settled> for Diagrams {}

struct Shared(Entity<Diagrams>);

impl Global for Shared {}

impl Diagrams {
    pub fn global(cx: &mut App) -> Entity<Diagrams> {
        if !cx.has_global::<Shared>() {
            let diagrams = cx.new(|_| Self::new(Rc::new(spawn)));
            cx.set_global(Shared(diagrams));
        }
        cx.global::<Shared>().0.clone()
    }

    /// Whether nothing is being drawn, for a screenshot to wait for.
    #[cfg(feature = "visual-test")]
    pub fn is_idle(&self) -> bool {
        self.running == 0
    }

    fn new(draw: Draw) -> Self {
        Self {
            entries: HashMap::new(),
            asks: 0,
            rounds: 0,
            running: 0,
            sources: HashMap::new(),
            draw,
        }
    }

    /// The picture of `source` or why there is none; `None` while it waits or
    /// is drawn. Called by each frame that shows it.
    pub fn ask(&mut self, source: &SharedString, cx: &mut Context<Self>) -> Option<Answer> {
        let look = look(cx);
        let key = hash((source, &look));
        self.asks += 1;
        let (asked, round) = (self.asks, self.rounds);
        let entry = self.entries.entry(key).or_insert_with(|| Entry {
            state: State::Waiting {
                source: source.clone(),
                look,
            },
            asked,
            round,
            waiting: HashMap::new(),
        });
        entry.asked = asked;
        entry.round = round;
        let answer = match &entry.state {
            State::Done(answer) => Some(answer.clone()),
            _ => None,
        };
        if answer.is_none() {
            self.start(cx);
        }
        answer
    }

    /// The kind of `source`, once it is drawn.
    pub fn kind_of(source: &str, cx: &App) -> Option<&'static str> {
        let key = hash((source, &look(cx)));
        match &cx
            .try_global::<Shared>()?
            .0
            .read(cx)
            .entries
            .get(&key)?
            .state
        {
            State::Done(Ok(picture)) => Some(picture.diagram.kind.label()),
            _ => None,
        }
    }

    /// Remembers where the source of a diagram that waits was laid out.
    fn seen(&mut self, spot: &Spot, source: &SharedString, seen: Bounds<Pixels>, cx: &App) {
        if let Some(place) = self.sources.get_mut(spot) {
            *place = Some(seen);
            return;
        }
        let key = hash((source, &look(cx)));
        if let Some(entry) = self.entries.get_mut(&key)
            && !matches!(entry.state, State::Done(_))
        {
            entry.waiting.insert(spot.clone(), seen);
        }
    }

    /// Whether the user chose the source of this diagram.
    fn shows_source(&self, spot: &Spot) -> bool {
        self.sources.contains_key(spot)
    }

    /// Starts what waits, the last asked for first. What no frame asked for
    /// since the drawing before the last ended is off screen: forgotten.
    fn start(&mut self, cx: &mut Context<Self>) {
        let rounds = self.rounds;
        self.entries.retain(|_, entry| {
            !matches!(entry.state, State::Waiting { .. }) || entry.round + 1 >= rounds
        });
        while self.running < AT_ONCE {
            let next = self
                .entries
                .iter_mut()
                .filter(|(_, entry)| matches!(entry.state, State::Waiting { .. }))
                .max_by_key(|(_, entry)| entry.asked);
            let Some((&key, entry)) = next else {
                return;
            };
            let State::Waiting { source, look } =
                std::mem::replace(&mut entry.state, State::Drawing)
            else {
                return;
            };
            self.running += 1;
            let cancel = Cancel::default();
            let job = Job {
                source,
                look,
                renderer: cx.svg_renderer(),
                cancel: cancel.clone(),
            };
            let mut answer = (self.draw)(job, cx).fuse();
            cx.spawn(async move |this, cx| {
                let timer = cx.background_executor().timer(PATIENCE);
                let in_time = futures::select_biased! {
                    answer = answer => Some(answer.unwrap_or_else(|_| Err(Refusal::unread()))),
                    _ = timer.fuse() => None,
                };
                let late = in_time.is_none();
                let result = in_time.unwrap_or(Err(Refusal::TooLarge));
                this.update(cx, |this, cx| this.settle(key, result, cx))
                    .ok();
                if late {
                    // Its thread keeps its place among the two until it ends.
                    cancel.cancel();
                    answer.await.ok();
                }
                this.update(cx, |this, cx| {
                    this.running -= 1;
                    this.start(cx);
                })
                .ok();
            })
            .detach();
        }
    }

    fn settle(&mut self, key: u64, answer: Answer, cx: &mut Context<Self>) {
        self.rounds += 1;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.state = State::Done(answer.clone());
            let spots = entry.waiting.drain().collect();
            cx.emit(Settled { spots, answer });
        }
        let mut done: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.state, State::Done(_)))
            .map(|(key, entry)| (entry.asked, *key))
            .collect();
        done.sort_unstable();
        for (_, key) in done.iter().take(done.len().saturating_sub(KEPT)) {
            if let Some(entry) = self.entries.remove(key)
                && let State::Done(Ok(picture)) = entry.state
            {
                cx.drop_image(picture.image, None);
            }
        }
        cx.notify();
    }
}

/// Runs a job on a thread of its own. Under test it runs on the test's
/// executor, which knows when it has ended.
fn spawn(job: Job, cx: &App) -> oneshot::Receiver<Answer> {
    let (tx, rx) = oneshot::channel();
    let run = move || {
        tx.send(work(job)).ok();
    };
    if cfg!(test) {
        cx.background_executor()
            .spawn(async move { run() })
            .detach();
    } else {
        // Without a thread the sender is dropped, and the text is not drawn.
        std::thread::Builder::new()
            .name("diagram".into())
            .stack_size(STACK)
            .spawn(run)
            .ok();
    }
    rx
}

/// Text to pixels, on a thread of its own.
fn work(job: Job) -> Answer {
    let renderer = job.renderer.clone();
    // The first text loads the system's fonts, which on a slow machine takes
    // longer than a drawing may: before its time starts.
    let any = SvgTextFont {
        family: &job.look.ui_font,
        size: job.look.text_size as f32,
        weight: "normal",
        style: "normal",
    };
    renderer.measure_text_width("a", &any).ok();
    let measure: Measure = Arc::new(move |run: &TextRun| {
        let font = SvgTextFont {
            family: run.font,
            size: run.size,
            weight: run.weight,
            style: if run.italic { "italic" } else { "normal" },
        };
        renderer.measure_text_width(run.text, &font).ok()
    });
    let diagram = diagram::draw(&job.source, &job.look, measure, &job.cancel)?;
    let (w, h) = diagram.size;
    let scale = (theme::CHAT_MAX_WIDTH / w).min(1.) * DENSITY;
    let scale = scale.min(MAX_SIDE / w.max(h));
    let side = |v: f32| DevicePixels(((v * scale).round() as i32).max(1));
    let image = job
        .renderer
        .parse_svg(diagram.svg.as_bytes())
        .and_then(|svg| {
            let size = gpui_kit::size(side(w), side(h));
            job.renderer.render_parsed(&svg, SvgSize::ExactSize(size))
        })
        .map_err(|_| Refusal::unread())?;
    Ok(Picture {
        diagram: Arc::new(diagram),
        image,
    })
}

/// The colours and fonts of the theme in use.
pub(crate) fn look(cx: &App) -> Look {
    let fonts = cx.global::<Fonts>();
    let canvas = crate::themes::shown(theme::SUNKEN);
    let [_, r, g, b] = canvas.to_be_bytes().map(u32::from);
    Look {
        dark: r * 299 + g * 587 + b * 114 < 128_000,
        canvas,
        surface: crate::themes::shown(theme::ELEVATED),
        text: crate::themes::shown(theme::FOREGROUND_BRIGHT),
        label: crate::themes::shown(theme::FOREGROUND),
        border: crate::themes::shown(theme::PRIMARY),
        line: crate::themes::shown(theme::MUTED),
        guide: crate::themes::shown(theme::BORDER_STRONG),
        note: crate::themes::shown(theme::WARNING_TINT),
        // The name of that font's file, which is what an SVG looks for.
        ui_font: match fonts.ui.as_ref() {
            theme::UI_FONT_FALLBACK => "System Font".into(),
            name => name.into(),
        },
        mono_font: fonts.mono.to_string(),
        text_size: theme::TEXT_BASE as u32,
    }
}

/// How a place draws a code block, for the source of a diagram.
pub(crate) type CodeBlock = Arc<dyn Fn(ElementId, String) -> AnyElement + Send + Sync>;

/// `base` with finished Mermaid blocks as pictures. The parser is the same
/// for every place, so a new value does not parse the text again.
pub(crate) fn extend(
    base: MarkdownExtensions,
    place: Place,
    code: CodeBlock,
    shell: &WeakEntity<Shell>,
) -> MarkdownExtensions {
    let shell = shell.clone();
    base.block_parser(|node, cx| {
        let markdown_ast::Node::Code(code) = node else {
            return None;
        };
        let markdown = cx.node_source(node)?;
        let ours = code.lang.as_deref().is_some_and(diagram::is_mermaid);
        // One that is still arriving stays a code block.
        (ours && diagram::is_closed(markdown)).then(|| {
            MarkdownNode::new(NODE, SharedString::from(&code.value))
                .text(code.value.clone())
                .markdown(markdown.to_owned())
        })
    })
    .block_renderer(NODE, move |node, window, cx| {
        let source = node.data::<SharedString>().cloned().unwrap_or_default();
        let start = node.source_range().map_or(0, |range| range.start);
        Block {
            spot: Spot::new(place.clone(), start, &source),
            source,
            code: code.clone(),
            shell: shell.clone(),
        }
        .render(window, cx)
    })
}

/// `view` with its diagrams; `base` is what else its Markdown may hold.
pub(crate) fn drawn(
    view: TextView,
    base: MarkdownExtensions,
    place: Place,
    mono: &SharedString,
    shell: &WeakEntity<Shell>,
) -> TextView {
    let mono = mono.clone();
    let code: CodeBlock =
        Arc::new(move |id, text| crate::chat::agent_markdown(id, text, &mono).into_any_element());
    view.markdown_extensions(extend(base, place, code, shell))
}

/// A diagram in a text.
#[derive(Clone)]
struct Block {
    spot: Spot,
    source: SharedString,
    code: CodeBlock,
    shell: WeakEntity<Shell>,
}

/// The size a picture is shown at in a column `width` wide.
fn shown_size((w, h): (f32, f32), width: f32) -> (f32, f32) {
    let scale = ((width - 2. * theme::SPACE_16) / w).clamp(0., 1.);
    (w * scale, h * scale)
}

impl Block {
    fn id(&self, part: &str) -> SharedString {
        format!("{part}-{}", self.spot.start).into()
    }

    fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let diagrams = Diagrams::global(cx);
        if self.source.trim().is_empty() {
            return self.source_block().into_any_element();
        }
        if diagrams.read(cx).shows_source(&self.spot) {
            let block = self.clone();
            let back = crate::chat::link(self.id("diagram-show").into(), "Show Diagram")
                .role(Role::Button)
                .aria_label("Show Diagram")
                .tab_index(0)
                .focus_visible(|s| s.underline())
                .on_click(move |_, _, cx| block.show_diagram(cx));
            return div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .child(self.placed())
                .child(
                    div()
                        .flex()
                        .text_size(theme::text(theme::TEXT_TAB))
                        .line_height(theme::line(LINK_LINE, theme::TEXT_TAB))
                        .child(back.test_support()),
                )
                .into_any_element();
        }
        match diagrams.update(cx, |d, cx| d.ask(&self.source, cx)) {
            Some(Ok(picture)) => self.picture(picture, window, cx),
            Some(Err(refusal)) => self.refused(&refusal).into_any_element(),
            None => self.placed().into_any_element(),
        }
    }

    /// The source as any code block.
    fn source_block(&self) -> gpui_kit::Div {
        let text = diagram::fenced(&self.source);
        div()
            .id(self.id("diagram-source"))
            .child((self.code)(self.id("diagram-code").into(), text))
            .test_support()
            .map(|code| div().child(code))
    }

    /// The source, telling where it is, for the picture to take its place.
    fn placed(&self) -> gpui_kit::Div {
        let (spot, source) = (self.spot.clone(), self.source.clone());
        self.source_block().relative().child(
            canvas(
                move |block, _, cx| {
                    Diagrams::global(cx).update(cx, |d, cx| d.seen(&spot, &source, block, cx));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }

    /// The source, and why there is no picture.
    fn refused(&self, refusal: &Refusal) -> gpui_kit::Div {
        let text = refusal.text();
        let (icon, tint) = match refusal.can_ask() {
            true => (Codicon::Warning, theme::WARNING),
            false => (Codicon::Info, theme::MUTED),
        };
        let ask = match &self.spot.place {
            Place::Message { session, .. } if refusal.can_ask() => Some(session.clone()),
            _ => None,
        };
        let line = div()
            .id(self.id("diagram-reason"))
            .aria_label(text.clone())
            .flex()
            .items_start()
            .gap(size(theme::SPACE_7))
            .text_size(theme::text(theme::TEXT_TAB))
            .line_height(theme::line(REASON_LINE, theme::TEXT_TAB))
            .text_color(color(theme::MUTED))
            .child(
                div()
                    .flex_shrink_0()
                    .pt(size(theme::SPACE_2))
                    .child(codicon(icon, theme::ICON_SIZE_SMALL, tint)),
            )
            .child(div().min_w_0().child(text))
            .children(ask.map(|session| {
                let message = diagram::fix_message(&self.source, refusal);
                crate::chat::link(self.id("diagram-ask").into(), "Ask the agent to fix it")
                    .flex_shrink_0()
                    .text_color(color(theme::AGENT))
                    .role(Role::Button)
                    .aria_label("Ask the agent to fix it")
                    .tab_index(0)
                    .focus_visible(|s| s.underline())
                    .on_click(crate::chat::act(&self.shell, move |this, window, cx| {
                        this.add_to_composer(&session, message.clone(), window, cx)
                    }))
                    .test_support()
            }))
            .test_support();
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(self.source_block())
            .child(line)
    }

    fn picture(self, picture: Picture, window: &mut Window, cx: &mut App) -> AnyElement {
        let diagram = &picture.diagram;
        let (w, h) = diagram.size;
        let kind = diagram.kind.label();
        let name = match &diagram.title {
            Some(title) => format!("{kind}: {title}"),
            None => kind.to_owned(),
        };
        let focus = window
            .use_keyed_state(self.id("diagram-focus"), cx, |_, cx| {
                cx.focus_handle().tab_stop(true).tab_index(0)
            })
            .read(cx)
            .clone();
        let focused = focus.contains_focused(window, cx);
        let group = self.id("diagram-group");
        let (show, copy) = (self.clone(), self.source.clone());
        let buttons = div()
            .id(self.id("diagram-buttons"))
            .absolute()
            .top(size(theme::SPACE_6))
            .right(size(theme::SPACE_6))
            .flex()
            .gap(size(theme::SPACE_2))
            .p(px(1.))
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .when(!focused, |b| {
                b.opacity(0.).group_hover(group.clone(), |b| b.opacity(1.))
            })
            .child(
                self.button("diagram-show-source", "Show Source", Codicon::Code)
                    .on_click(move |_, _, cx| show.show_source(cx))
                    .test_support(),
            )
            .child(
                self.button("diagram-copy", "Copy Source", Codicon::Copy)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.to_string()))
                    })
                    .test_support(),
            );
        let open = Rc::new({
            let block = self.clone();
            let name = diagram.title.clone().unwrap_or_else(|| kind.to_owned());
            move |window: &mut Window, cx: &mut App| {
                block
                    .shell
                    .update(cx, |shell, cx| {
                        shell.open_diagram(&block.spot, &block.source, &name, window, cx)
                    })
                    .ok();
            }
        });
        let buttons = buttons.child({
            let open = open.clone();
            self.button("diagram-open", "Open in Tab", Codicon::GoToFile)
                .on_click(move |_, window, cx| open(window, cx))
                .test_support()
        });
        let (keyed, on_key) = (focus.clone(), open.clone());
        div()
            .id(self.id("diagram"))
            .test_support()
            .group(group)
            .track_focus(&focus)
            .role(Role::Image)
            .aria_label(name)
            .relative()
            .w_full()
            .flex()
            .justify_center()
            // The border is inside the design's 16 px.
            .p(size(theme::SPACE_16 - 1.))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::SUNKEN))
            .border_1()
            .border_color(color(theme::SUNKEN))
            .focus_visible(|s| s.border_color(color(theme::PRIMARY)))
            .child(
                img(ImageSource::Render(picture.image.clone()))
                    .w(px(w))
                    .max_w_full()
                    .aspect_ratio(w / h),
            )
            .child(buttons)
            .on_mouse_down(gpui_kit::MouseButton::Left, move |e, window, cx| {
                if e.click_count == 2 {
                    open(window, cx);
                }
            })
            .on_key_down(move |e, window, cx| {
                // Not that of one of the buttons.
                if e.keystroke.key == "enter" && keyed.is_focused(window) {
                    on_key(window, cx);
                    cx.stop_propagation();
                }
            })
            .into_any_element()
    }

    fn button(
        &self,
        id: &str,
        label: &'static str,
        icon: Codicon,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        crate::sidebar::action(self.id(id), label, icon)
            .tab_index(0)
            .focus_visible(|s| s.bg(color(theme::BORDER_STRONG)))
    }

    /// Show Source: the block's top stays where it is.
    fn show_source(&self, cx: &mut App) {
        let spot = self.spot.clone();
        Diagrams::global(cx).update(cx, |d, _| d.sources.insert(spot, None));
        self.shell
            .update(cx, |shell, cx| {
                shell.measure_diagram(&self.spot.place, None, cx)
            })
            .ok();
    }

    /// Show Diagram: as when the picture arrives.
    fn show_diagram(&self, cx: &mut App) {
        let (seen, answer) = Diagrams::global(cx).update(cx, |d, cx| {
            let seen = d.sources.remove(&self.spot).flatten();
            (seen, d.ask(&self.source, cx))
        });
        self.shell
            .update(cx, |shell, cx| match (seen, answer) {
                (Some(seen), Some(answer)) => {
                    let spots = vec![(self.spot.clone(), seen)];
                    // The link leaves with the source.
                    shell.settle_diagrams(
                        &spots,
                        &answer,
                        theme::SPACE_6 + theme::line(LINK_LINE, theme::TEXT_TAB).as_f32(),
                        cx,
                    );
                }
                _ => shell.measure_diagram(&self.spot.place, None, cx),
            })
            .ok();
    }
}

/// A diagram alone, with the zoom of the image view: a Mermaid file, or a
/// tab. One that is not drawn shows its source and the reason.
pub(crate) fn alone(
    id: PictureId,
    place: Place,
    picture: &image_view::Picture,
    source: SharedString,
    as_text: bool,
    focus: &FocusHandle,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let answer = Diagrams::global(cx).update(cx, |d, cx| d.ask(&source, cx));
    let refusal = match answer {
        // An empty text has no reason.
        _ if source.trim().is_empty() => None,
        Some(Err(refusal)) => Some(refusal),
        _ if as_text => None,
        Some(Ok(drawn)) => {
            let svg = Some(drawn.diagram.svg.as_str());
            return image_view::render(id, picture, svg, "", focus, cx);
        }
        // The last one stays while a new text is drawn.
        None => return image_view::render(id, picture, None, "", focus, cx),
    };
    let mono = cx.global::<Fonts>().mono.clone();
    let block = Block {
        spot: Spot::new(place, 0, &source),
        source,
        code: Arc::new(move |id, text| {
            crate::chat::agent_markdown(id, text, &mono).into_any_element()
        }),
        shell: cx.entity().downgrade(),
    };
    div()
        .id("diagram-text")
        .track_focus(focus)
        .size_full()
        .overflow_y_scroll()
        .p(size(theme::SPACE_16))
        .font_family(cx.global::<Fonts>().ui.clone())
        .child(match refusal {
            Some(refusal) => block.refused(&refusal),
            None => block.source_block(),
        })
        .test_support()
        .into_any_element()
}

/// The height of the reason a text is not drawn, on a line of its own.
const REASON_LINE: f32 = 19.;
/// The height of the line of Show Diagram.
const LINK_LINE: f32 = 19.;

impl Shell {
    /// A picture took the place of its source: rows are measured again, and
    /// what is read under a diagram that starts above the view stays where it
    /// is (FR-005).
    pub(crate) fn diagram_settled(&mut self, settled: &Settled, cx: &mut Context<Self>) {
        self.settle_diagrams(&settled.spots, &settled.answer, 0., cx);
    }

    /// `under` is the height of what goes with the source.
    fn settle_diagrams(
        &mut self,
        spots: &[(Spot, Bounds<Pixels>)],
        answer: &Answer,
        under: f32,
        cx: &mut Context<Self>,
    ) {
        for (spot, seen) in spots {
            let (old, width) = (f32::from(seen.size.height), f32::from(seen.size.width));
            let new = match answer {
                Ok(picture) => shown_size(picture.diagram.size, width).1 + 2. * theme::SPACE_16,
                Err(_) => old + theme::SPACE_6 + theme::line(REASON_LINE, theme::TEXT_TAB).as_f32(),
            };
            let moved = Moved {
                top: seen.top(),
                by: px(new - old - under),
            };
            self.measure_diagram(&spot.place, Some(moved), cx);
        }
        cx.notify();
    }

    /// Measures the row of a diagram again and keeps what is read in place.
    fn measure_diagram(&mut self, place: &Place, moved: Option<Moved>, cx: &mut Context<Self>) {
        match place {
            Place::Message { session, row }
            | Place::Plan { session, row, .. }
            | Place::Fixed {
                session,
                row: Some(row),
                ..
            } => {
                if let Some(s) = self.agents.read(cx).session(session) {
                    measure_row(&s.list, *row, moved);
                }
            }
            Place::PlanPart { tab, part } => {
                if let Some(list) = self.plan_tab_list(*tab) {
                    measure_row(&list, part + 1, moved);
                }
            }
            Place::File(doc) => {
                if let Some(doc) = self.editors.read(cx).doc(*doc)
                    && let Some(shift) = shift(moved, doc.preview_scroll.bounds())
                {
                    let mut offset = doc.preview_scroll.offset();
                    offset.y -= shift;
                    doc.preview_scroll.set_offset(offset);
                }
            }
            Place::Fixed { row: None, .. } | Place::Alone(_) => {}
        }
        cx.notify();
    }
}

/// A block whose top was at `top` grew by `by`.
#[derive(Clone, Copy)]
struct Moved {
    top: Pixels,
    by: Pixels,
}

/// How far to scroll so that what is under the block stays in place: not at
/// all when it starts in the view, and never past its top.
fn shift(moved: Option<Moved>, view: Bounds<Pixels>) -> Option<Pixels> {
    let moved = moved?;
    let hidden = view.top() - moved.top;
    (hidden > px(0.)).then(|| moved.by.max(-hidden))
}

fn measure_row(list: &ListState, row: usize, moved: Option<Moved>) {
    let top = list.logical_scroll_top();
    if let Some(shift) = shift(moved, list.viewport_bounds())
        && top.item_ix == row
        && !list.is_following_tail()
    {
        list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: (top.offset_in_item + shift).max(px(0.)),
        });
    }
    list.remeasure_items(row..row + 1);
}

#[cfg(test)]
pub(crate) mod tests;
