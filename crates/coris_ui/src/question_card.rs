//! The card an agent's question is shown on (`040` US4): chips, numbered
//! options, an "Other" field, and the keys. It renders the core's request
//! and the user's draft; the choices live in `coris_agent::QuestionDraft`.

use coris_agent::{QuestionBody, QuestionDraft, QuestionRequest, QuestionState, SessionId};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};

use crate::Shell;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// What the card needs besides the request: the draft and where the keys go.
#[derive(Clone)]
pub struct CardState {
    pub draft: QuestionDraft,
    pub other: Entity<TextareaState>,
    pub focus: FocusHandle,
    /// The form's values, with what is typed in its fields.
    pub form: coris_agent::FormDraft,
    pub fields: Vec<(String, Entity<TextareaState>)>,
}

fn eid(prefix: &str, ix: usize) -> ElementId {
    ElementId::Name(format!("{prefix}-{ix}").into())
}

/// A click or key on the card: `f` runs on the shell with the session.
fn on_shell(
    shell: &WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&mut Shell, &mut Window, &mut gpui_kit::Context<Shell>),
) {
    shell.update(cx, |this, cx| f(this, window, cx)).ok();
}

fn edit(
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&mut QuestionDraft, &[coris_agent::Question]),
) {
    let sid = sid.clone();
    on_shell(shell, window, cx, move |this, window, cx| {
        this.agents
            .update(cx, |a, cx| a.edit_question(&sid, window, cx, f));
    });
}

fn submit(shell: &WeakEntity<Shell>, sid: &SessionId, window: &mut Window, cx: &mut App) {
    let sid = sid.clone();
    on_shell(shell, window, cx, move |this, window, cx| {
        this.agents
            .update(cx, |a, cx| a.submit_question(&sid, window, cx));
    });
}

fn dismiss(shell: &WeakEntity<Shell>, sid: &SessionId, window: &mut Window, cx: &mut App) {
    let sid = sid.clone();
    on_shell(shell, window, cx, move |this, _, cx| {
        this.agents.read(cx).dismiss_questions(&sid);
    });
}

/// "hh:mm" of a Unix-millisecond time, in the local zone.
pub(crate) fn clock(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms as i64)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// What the adapter asks to sign in an MCP server: the server follows.
pub(crate) const MCP_SIGN_IN: &str = "Authenticate with MCP server ";

pub fn question_element(
    ix: usize,
    request: &QuestionRequest,
    agent: &str,
    card: Option<&CardState>,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    mono: &SharedString,
) -> AnyElement {
    if request.state != QuestionState::Pending {
        return folded(ix, request).into_any_element();
    }
    let Some(card) = card else {
        return div().id(eid("entry", ix)).into_any_element();
    };
    let QuestionBody::Questions(questions) = &request.body else {
        return server_card(ix, request, card, shell, sid);
    };
    let draft = &card.draft;
    let count = questions.len();
    let current = draft.current.min(count.saturating_sub(1));
    let q = &questions[current];
    let last = draft.is_last(count);

    let title = if count == 1 {
        format!("{agent} has a question")
    } else {
        format!("{agent} has {count} questions")
    };
    let mut chips = div().flex().flex_wrap().gap(size(theme::SPACE_6));
    for (n, question) in questions.iter().enumerate() {
        let (shell, sid) = (shell.clone(), sid.clone());
        let on = n == current;
        chips = chips.child(
            div()
                .id(ElementId::Name(format!("question-chip-{ix}-{n}").into()))
                .px(size(theme::SPACE_8))
                .py(size(theme::SPACE_2))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .rounded(size(theme::RADIUS_CHIP))
                .border_1()
                .cursor_pointer()
                .text_size(theme::text(theme::TEXT_SM))
                .border_color(color(if on {
                    theme::PRIMARY
                } else {
                    theme::BORDER_STRONG
                }))
                .text_color(color(if on {
                    theme::FOREGROUND_BRIGHT
                } else {
                    theme::MUTED
                }))
                .when(draft.is_answered(n), |c| {
                    c.child(codicon(Codicon::Check, theme::TEXT_SM, theme::PRIMARY))
                })
                .child(question.header.clone())
                .on_click(move |_, window, cx| {
                    edit(&shell, &sid, window, cx, move |d, qs| d.go_to(qs.len(), n));
                })
                .test_support(),
        );
    }

    let mut options = div().flex().flex_col().gap(size(theme::SPACE_4));
    for (n, option) in q.options.iter().enumerate() {
        let (shell, sid) = (shell.clone(), sid.clone());
        let picked = draft.picked(current).contains(&n);
        let hot = draft.highlight == n;
        options = options.child(
            div()
                .id(ElementId::Name(format!("question-option-{ix}-{n}").into()))
                .flex()
                .gap(size(theme::SPACE_8))
                .p(size(theme::SPACE_8))
                .rounded(size(theme::RADIUS_BUTTON))
                .border_1()
                .cursor_pointer()
                .border_color(color(if picked {
                    theme::PRIMARY
                } else if hot {
                    theme::BORDER_STRONG
                } else {
                    theme::PANEL
                }))
                .child(
                    div()
                        .size(theme::room(theme::NUMBER_HINT_SIZE, theme::TEXT_XS))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(size(theme::RADIUS_CHIP))
                        .bg(color(theme::SUNKEN))
                        .text_color(color(theme::MUTED))
                        .text_size(theme::text(theme::TEXT_XS))
                        .child(format!("{}", n + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .gap(size(theme::SPACE_6))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(option.label.clone())
                                .when(option.recommended, |d| {
                                    d.child(
                                        div()
                                            .text_size(theme::text(theme::TEXT_XS))
                                            .text_color(color(theme::PRIMARY))
                                            .child("Recommended"),
                                    )
                                }),
                        )
                        .children(option.description.clone().map(|text| {
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(text)
                        })),
                )
                .when(picked, |d| {
                    d.child(codicon(Codicon::Check, theme::TEXT_SM, theme::PRIMARY))
                })
                .on_click(move |_, window, cx| {
                    edit(&shell, &sid, window, cx, move |d, qs| d.pick(qs, n));
                })
                .test_support(),
        );
    }
    // The highlighted option's preview, under the list.
    let has_previews = q.options.iter().any(|o| o.preview.is_some());
    let preview = q
        .options
        .get(draft.highlight)
        .and_then(|o| o.preview.clone());

    let note = match (draft.picked(current).first(), draft.other(current).trim()) {
        (Some(p), other) if !other.is_empty() && !q.several => {
            let label = q.options.get(*p).map_or("", |o| o.label.as_str());
            format!("Sent as a note on \u{201c}{label}\u{201d}")
        }
        _ if q.several => format!("{} selected", draft.picked(current).len()),
        _ => String::new(),
    };

    let button = |id: &'static str, label: &str, hint: &str, primary: bool| {
        div()
            .id(eid(id, ix))
            .h(size(theme::CONTROL_HEIGHT))
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .cursor_pointer()
            .text_size(theme::text(theme::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .when(primary, |b| {
                b.bg(color(theme::fill(theme::PRIMARY)))
                    .border_color(color(theme::fill(theme::PRIMARY)))
                    .text_color(color(theme::ON_FILL))
            })
            .when(!primary, |b| {
                b.bg(color(theme::ELEVATED))
                    .border_color(color(theme::BORDER_STRONG))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
            })
            .child(label.to_owned())
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_XS))
                    .opacity(0.7)
                    .child(hint.to_owned()),
            )
    };
    let skip = {
        let (shell, sid) = (shell.clone(), sid.clone());
        button("question-skip", "Skip", "", false)
            .on_click(move |_, window, cx| {
                edit(&shell, &sid, window, cx, |d, qs| d.skip(qs.len()));
            })
            .test_support()
    };
    let back = (current > 0).then(|| {
        let (shell, sid) = (shell.clone(), sid.clone());
        button("question-back", "Back", "Shift Tab", false)
            .on_click(move |_, window, cx| {
                edit(&shell, &sid, window, cx, |d, qs| {
                    d.go_to(qs.len(), d.current.saturating_sub(1))
                });
            })
            .test_support()
    });
    let forward = {
        let (shell, sid) = (shell.clone(), sid.clone());
        let label = match (last, count) {
            (true, 1) => "Submit",
            (true, _) => "Submit answers",
            _ => "Next",
        };
        button("question-next", label, "\u{23ce}", true)
            .on_click(move |_, window, cx| {
                if last {
                    submit(&shell, &sid, window, cx);
                } else {
                    edit(&shell, &sid, window, cx, |d, qs| {
                        d.go_to(qs.len(), d.current + 1)
                    });
                }
            })
            .test_support()
    };

    let key_shell = shell.clone();
    let key_sid = sid.clone();
    div()
        .id(eid("entry", ix))
        .child(
            div()
                .id(eid("question", ix))
                .track_focus(&card.focus)
                .key_context("QuestionCard")
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    on_key(&key_shell, &key_sid, event, window, cx)
                })
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .p(size(theme::SPACE_14))
                .border_1()
                .border_color(color(theme::PRIMARY))
                .rounded(size(theme::RADIUS_CARD))
                .bg(color(theme::PANEL))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .font_weight(FontWeight::MEDIUM)
                        .child(codicon(
                            Codicon::CommentDiscussion,
                            theme::TEXT_BASE,
                            theme::PRIMARY,
                        ))
                        .child(title),
                )
                .when(count > 1, |d| d.child(chips))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(size(theme::SPACE_2))
                        .child(
                            div()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(q.text.clone()),
                        )
                        .when(q.several, |d| {
                            d.child(
                                div()
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(theme::MUTED))
                                    .child("Choose any"),
                            )
                        }),
                )
                // With previews the list takes 45% and the preview the rest;
                // a narrow chat wraps the preview under the list.
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(size(theme::SPACE_10))
                        .child(if has_previews {
                            options
                                .w(gpui_kit::relative(0.45))
                                .min_w(size(theme::QUESTION_LIST_MIN))
                        } else {
                            options.w_full()
                        })
                        .children(preview.map(|text| {
                            div()
                                .id(eid("question-preview", ix))
                                .flex_1()
                                .min_w(size(theme::QUESTION_LIST_MIN))
                                .p(size(theme::SPACE_10))
                                .rounded(size(theme::RADIUS_BUTTON))
                                .bg(color(theme::SUNKEN))
                                .font_family(mono.clone())
                                .text_size(theme::code(theme::TEXT_SM))
                                .child(SharedString::from(text))
                                .test_support()
                        })),
                )
                .children((q.other_key.is_some()).then(|| {
                    div()
                        .id(eid("question-other", ix))
                        .px(size(theme::SPACE_8))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .child(Textarea::new(&card.other))
                        .test_support()
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .flex()
                                .gap(size(theme::SPACE_8))
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(format!("{} of {count}", current + 1))
                                .child(note),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(size(theme::SPACE_8))
                                .child(skip)
                                .children(back)
                                .child(forward),
                        ),
                )
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// Keys while the card has focus (contract "Question card").
fn on_key(
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let key = event.keystroke.key.as_str();
    let m = &event.keystroke.modifiers;
    let typing = shell
        .upgrade()
        .and_then(|s| {
            s.read(cx)
                .agents
                .read(cx)
                .pending_question_of(sid)
                .map(|(_, ui)| ui.other.clone())
        })
        .is_some_and(|other| {
            gpui_kit::Focusable::focus_handle(other.read(cx), cx).is_focused(window)
        });
    match key {
        "escape" => dismiss(shell, sid, window, cx),
        "enter" if m.control || m.platform => submit(shell, sid, window, cx),
        "enter" if !typing => {
            let (shell, sid) = (shell.clone(), sid.clone());
            // The last question submits; the others go to the next one.
            let last = shell
                .upgrade()
                .and_then(|s| {
                    s.read(cx)
                        .agents
                        .read(cx)
                        .pending_question_of(&sid)
                        .map(|(r, ui)| match &r.body {
                            QuestionBody::Questions(q) => ui.draft.is_last(q.len()),
                            _ => true,
                        })
                })
                .unwrap_or(true);
            if last {
                submit(&shell, &sid, window, cx);
            } else {
                edit(&shell, &sid, window, cx, |d, qs| {
                    d.go_to(qs.len(), d.current + 1)
                });
            }
        }
        "tab" => {
            let back = m.shift;
            edit(shell, sid, window, cx, move |d, qs| {
                let to = if back {
                    d.current.checked_sub(1).unwrap_or(qs.len() - 1)
                } else {
                    (d.current + 1) % qs.len()
                };
                d.go_to(qs.len(), to);
            });
        }
        "up" | "down" if !typing => {
            let down = key == "down";
            edit(shell, sid, window, cx, move |d, qs| {
                d.move_highlight(qs, down)
            });
        }
        " " | "space" if !typing => {
            edit(shell, sid, window, cx, |d, qs| d.pick(qs, d.highlight));
        }
        digit if !typing && digit.len() == 1 && ("1"..="9").contains(&digit) => {
            let n = digit.parse::<usize>().unwrap_or(1) - 1;
            edit(shell, sid, window, cx, move |d, qs| d.pick(qs, n));
        }
        _ => {}
    }
}

/// A settled question: one line, opened to the answers.
fn folded(ix: usize, request: &QuestionRequest) -> gpui_kit::Stateful<gpui_kit::Div> {
    let title = match &request.state {
        QuestionState::Answered { answers, at } => {
            let n = answers.len().max(1);
            format!(
                "You answered {n} question{} \u{b7} {}",
                if n == 1 { "" } else { "s" },
                clock(*at)
            )
        }
        QuestionState::Dismissed { at } => {
            format!("Questions dismissed \u{b7} Esc at {}", clock(*at))
        }
        QuestionState::Declined { at } => format!("Declined \u{b7} {}", clock(*at)),
        QuestionState::Opened | QuestionState::Completed => "Link opened".to_owned(),
        _ => "Questions withdrawn".to_owned(),
    };
    let lines = request.folded_lines();
    div().id(eid("entry", ix)).child(
        div()
            .id(eid("question-folded", ix))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(title)
            .children(lines.into_iter().map(|l| {
                div().child(match l.note {
                    Some(note) => format!("{} \u{2192} {} ({note})", l.header, l.answer),
                    None => format!("{} \u{2192} {}", l.header, l.answer),
                })
            }))
            .test_support(),
    )
}

/// A button of the server cards.
fn action(
    ix: usize,
    id: &'static str,
    label: &str,
    hint: &str,
    primary: bool,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(eid(id, ix))
        .h(size(theme::CONTROL_HEIGHT))
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .text_size(theme::text(theme::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .when(on, |b| b.cursor_pointer())
        .when(!on, |b| b.opacity(0.4))
        .when(primary, |b| {
            b.bg(color(theme::fill(theme::PRIMARY)))
                .border_color(color(theme::fill(theme::PRIMARY)))
                .text_color(color(theme::ON_FILL))
        })
        .when(!primary, |b| {
            b.bg(color(theme::ELEVATED))
                .border_color(color(theme::BORDER_STRONG))
                .text_color(color(theme::FOREGROUND_BRIGHT))
        })
        .child(label.to_owned())
        .child(
            div()
                .text_size(theme::text(theme::TEXT_XS))
                .opacity(0.7)
                .child(hint.to_owned()),
        )
}

/// An MCP server's form, a link it wants opened, or a form Coris cannot show.
fn server_card(
    ix: usize,
    request: &QuestionRequest,
    card: &CardState,
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
) -> AnyElement {
    let decline = |label: &'static str| {
        let (shell, sid) = (shell.clone(), sid.clone());
        action(ix, "question-decline", label, "Esc", false, true)
            .on_click(move |_, window, cx| {
                on_shell(&shell, window, cx, |this, _, cx| {
                    this.agents.read(cx).decline_question(&sid)
                })
            })
            .test_support()
    };
    let mut body = div().flex().flex_col().gap(size(theme::SPACE_10));
    let mut buttons = div().flex().gap(size(theme::SPACE_8)).justify_end();
    // The sign-in an MCP server of the session asks for (`052`).
    let signs_in = match &request.body {
        QuestionBody::Link { .. } => request.message.strip_prefix(MCP_SIGN_IN),
        _ => None,
    };
    let title = match &request.body {
        QuestionBody::Link { .. } if signs_in.is_some() => "Sign in to an MCP server",
        QuestionBody::Link { .. } => "A server needs a page opened",
        QuestionBody::Unsupported => "Coris cannot show this form",
        _ => "MCP server needs details",
    };
    body = body.child(
        div()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(match signs_in {
                Some(name) => format!("{name} needs you to sign in"),
                None => request.message.clone(),
            }),
    );
    if signs_in.is_some() {
        body = body.child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(
                    "Its tools stay off in this session until you do. \
                     The page opens in your browser.",
                ),
        );
    }
    match &request.body {
        QuestionBody::Form(fields) => {
            let errors = card.form.errors(fields);
            let touched = |f: &coris_agent::FormField| card.form.get(&f.key).is_some();
            for field in fields {
                let mut row = div().flex().flex_col().gap(size(theme::SPACE_4)).child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(format!(
                            "{}{}",
                            field.title,
                            if field.required { " *" } else { "" }
                        )),
                );
                if let Some(text) = &field.description {
                    row = row.child(
                        div()
                            .text_size(theme::text(theme::TEXT_XS))
                            .text_color(color(theme::SUBTLE))
                            .child(text.clone()),
                    );
                }
                let key = field.key.clone();
                let input = card.fields.iter().find(|(k, _)| *k == key);
                row = match (&field.kind, input) {
                    (
                        coris_agent::FieldKind::Text { .. } | coris_agent::FieldKind::Number { .. },
                        Some((_, input)),
                    ) => row.child(
                        div()
                            .id(ElementId::Name(format!("form-field-{ix}-{key}").into()))
                            .px(size(theme::SPACE_8))
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::BORDER_STRONG))
                            .child(Textarea::new(input))
                            .test_support(),
                    ),
                    (coris_agent::FieldKind::Choice { options, .. }, _) => {
                        let chosen = match card.form.get(&key) {
                            Some(coris_agent::FieldValue::Text(t)) => Some(t.clone()),
                            _ => None,
                        };
                        row.child(choices(
                            ix,
                            &key,
                            options,
                            shell,
                            sid,
                            |v| chosen.as_deref() == Some(v),
                            false,
                        ))
                    }
                    (coris_agent::FieldKind::Choices { options, .. }, _) => {
                        let chosen = match card.form.get(&key) {
                            Some(coris_agent::FieldValue::Texts(t)) => t.clone(),
                            _ => Vec::new(),
                        };
                        row.child(choices(
                            ix,
                            &key,
                            options,
                            shell,
                            sid,
                            |v| chosen.iter().any(|c| c == v),
                            true,
                        ))
                    }
                    (coris_agent::FieldKind::Check { default }, _) => {
                        let on = match card.form.get(&key) {
                            Some(&coris_agent::FieldValue::Bool(b)) => b,
                            _ => *default,
                        };
                        let (shell, sid, k) = (shell.clone(), sid.clone(), key.clone());
                        row.child(
                            div()
                                .id(ElementId::Name(format!("form-check-{ix}-{key}").into()))
                                .flex()
                                .gap(size(theme::SPACE_6))
                                .cursor_pointer()
                                .child(if on { "\u{2611}" } else { "\u{2610}" })
                                .on_click(move |_, window, cx| {
                                    let (sid, k) = (sid.clone(), k.clone());
                                    on_shell(&shell, window, cx, move |this, _, cx| {
                                        this.agents.update(cx, |a, cx| {
                                            a.edit_form(&sid, cx, |d| d.flip(&k))
                                        })
                                    })
                                })
                                .test_support(),
                        )
                    }
                    _ => row,
                };
                if let Some(why) = errors.get(&field.key)
                    && (touched(field)
                        || !field.required
                        || card.fields.iter().any(|(k, _)| *k == field.key))
                {
                    row = row.child(
                        div()
                            .id(ElementId::Name(
                                format!("form-error-{ix}-{}", field.key).into(),
                            ))
                            .text_size(theme::text(theme::TEXT_XS))
                            .text_color(color(theme::DANGER))
                            .child(why.clone())
                            .test_support(),
                    );
                }
                body = body.child(row);
            }
            let valid = errors.is_empty();
            let (shell, sid) = (shell.clone(), sid.clone());
            buttons = buttons.child(decline("Decline")).child(
                action(ix, "question-send", "Send", "\u{23ce}", true, valid)
                    .on_click(move |_, window, cx| {
                        let sid = sid.clone();
                        on_shell(&shell, window, cx, move |this, _, cx| {
                            this.agents.update(cx, |a, cx| a.send_form(&sid, cx))
                        })
                    })
                    .test_support(),
            );
        }
        QuestionBody::Link { url, .. } => {
            let opened = request.state == QuestionState::Opened;
            body = body.child(
                div()
                    .id(eid("question-url", ix))
                    .p(size(theme::SPACE_8))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::SUNKEN))
                    .font_family("monospace")
                    .text_size(theme::code(theme::TEXT_SM))
                    .child(url.clone())
                    .test_support(),
            );
            let web = url.starts_with("https://") || url.starts_with("http://");
            let (shell, sid, url) = (shell.clone(), sid.clone(), url.clone());
            buttons = buttons
                .child(decline(if signs_in.is_some() {
                    "Not now"
                } else {
                    "Decline"
                }))
                .child(
                    action(
                        ix,
                        "question-open",
                        if signs_in.is_some() {
                            "Open sign-in page"
                        } else {
                            "Open in browser"
                        },
                        "",
                        true,
                        web,
                    )
                    .on_click(move |_, window, cx| {
                        if web {
                            cx.open_url(&url);
                            let sid = sid.clone();
                            on_shell(&shell, window, cx, move |this, _, cx| {
                                let request = this
                                    .agents
                                    .read(cx)
                                    .session(&sid)
                                    .and_then(|s| s.pending_question())
                                    .map(|q| q.id);
                                if let Some(request) = request {
                                    this.agents.read(cx).reply_question(
                                        &sid,
                                        request,
                                        coris_agent::QuestionReply::Open,
                                    );
                                }
                            })
                        }
                    })
                    .test_support(),
                );
            let _ = opened;
        }
        _ => {
            buttons = buttons.child(decline("Decline"));
        }
    }
    let key_shell = shell.clone();
    let key_sid = sid.clone();
    div()
        .id(eid("entry", ix))
        .child(
            div()
                .id(eid("question", ix))
                .track_focus(&card.focus)
                .key_context("QuestionCard")
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        let sid = key_sid.clone();
                        on_shell(&key_shell, window, cx, move |this, _, cx| {
                            this.agents.read(cx).decline_question(&sid)
                        });
                    }
                })
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_10))
                .p(size(theme::SPACE_14))
                .border_1()
                .border_color(color(theme::PRIMARY))
                .rounded(size(theme::RADIUS_CARD))
                .bg(color(theme::PANEL))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .font_weight(FontWeight::MEDIUM)
                        .child(codicon(Codicon::Plug, theme::TEXT_BASE, theme::PRIMARY))
                        .child(title),
                )
                .child(body)
                .child(buttons)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// The choices of a dropdown-like field: one row each, a ring or a box.
fn choices(
    ix: usize,
    key: &str,
    options: &[(String, String)],
    shell: &WeakEntity<Shell>,
    sid: &SessionId,
    chosen: impl Fn(&str) -> bool,
    several: bool,
) -> gpui_kit::Div {
    let mut list = div().flex().flex_col().gap(size(theme::SPACE_2));
    for (n, (value, title)) in options.iter().enumerate() {
        let (shell, sid, key, value) = (shell.clone(), sid.clone(), key.to_owned(), value.clone());
        let on = chosen(&value);
        list = list.child(
            div()
                .id(ElementId::Name(
                    format!("form-choice-{ix}-{key}-{n}").into(),
                ))
                .flex()
                .gap(size(theme::SPACE_6))
                .cursor_pointer()
                .text_color(color(if on {
                    theme::PRIMARY
                } else {
                    theme::FOREGROUND
                }))
                .child(match (several, on) {
                    (true, true) => "\u{2611}",
                    (true, false) => "\u{2610}",
                    (false, true) => "\u{25c9}",
                    (false, false) => "\u{25cb}",
                })
                .child(title.clone())
                .on_click(move |_, window, cx| {
                    let (sid, key, value) = (sid.clone(), key.clone(), value.clone());
                    on_shell(&shell, window, cx, move |this, _, cx| {
                        this.agents.update(cx, |a, cx| {
                            a.edit_form(&sid, cx, |d| {
                                if several {
                                    d.toggle(&key, &value)
                                } else {
                                    d.set_choice(&key, &value)
                                }
                            })
                        })
                    })
                })
                .test_support(),
        );
    }
    list
}
