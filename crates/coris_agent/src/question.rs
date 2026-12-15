//! Questions the agent asks the user, and forms and links its MCP servers
//! ask for (`040` US4 and US5): what the card shows, how an answer is built
//! and what the agent gets back. No protocol type appears here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::RequestId;

/// What an agent or a server asks, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionRequest {
    pub id: RequestId,
    pub source: QuestionSource,
    pub message: String,
    pub body: QuestionBody,
    pub state: QuestionState,
    /// Unix milliseconds the request arrived.
    pub asked_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionSource {
    /// The agent's own question tool, with the tool call it belongs to.
    Agent { tool_call: Option<String> },
    /// A form or link from an MCP server (its name is not sent).
    McpServer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionBody {
    Questions(Vec<Question>),
    Form(Vec<FormField>),
    Link {
        url: String,
        elicitation_id: String,
    },
    /// A form Coris cannot show: the user can only decline it.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// The key the answer goes under.
    pub key: String,
    /// The short title on the question's chip.
    pub header: String,
    pub text: String,
    pub options: Vec<QuestionOption>,
    /// Several answers are allowed.
    pub several: bool,
    /// The key of the free-text "Other" field, when the agent has one.
    pub other_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    /// What goes back to the agent.
    pub value: String,
    /// What is shown: the value without a trailing "(Recommended)".
    pub label: String,
    pub description: Option<String>,
    pub recommended: bool,
    pub preview: Option<String>,
}

impl QuestionOption {
    pub fn new(value: &str, description: Option<String>, preview: Option<String>) -> Self {
        let trimmed = value.trim_end();
        let (label, recommended) = match trimmed.strip_suffix("(Recommended)") {
            Some(rest) => (rest.trim_end().to_owned(), true),
            None => (value.to_owned(), false),
        };
        QuestionOption {
            value: value.to_owned(),
            label,
            description,
            recommended,
            preview,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormField {
    pub key: String,
    pub title: String,
    pub description: Option<String>,
    pub required: bool,
    pub kind: FieldKind,
}

// The bounds are never NaN: they come from a JSON number.
impl Eq for FormField {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FieldKind {
    Text {
        min: Option<u32>,
        max: Option<u32>,
        pattern: Option<String>,
        default: Option<String>,
    },
    Number {
        integer: bool,
        min: Option<f64>,
        max: Option<f64>,
        default: Option<f64>,
    },
    /// One of these `(value, title)` choices.
    Choice {
        options: Vec<(String, String)>,
        default: Option<String>,
    },
    Choices {
        options: Vec<(String, String)>,
        min: Option<u64>,
        max: Option<u64>,
        default: Vec<String>,
    },
    Check {
        default: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FieldValue {
    Text(String),
    Integer(i64),
    Number(f64),
    Bool(bool),
    Texts(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionState {
    Pending,
    Answered {
        answers: Vec<Answer>,
        at: u64,
    },
    /// Esc, or a message sent instead.
    Dismissed {
        at: u64,
    },
    /// An MCP form or link the user declined.
    Declined {
        at: u64,
    },
    /// The agent took it back, the turn was cancelled or the session closed.
    Withdrawn,
    /// A link the user opened, waiting for the server to say it is done.
    Opened,
    Completed,
}

impl QuestionState {
    pub fn is_open(&self) -> bool {
        matches!(self, QuestionState::Pending)
    }
}

/// What the user picked for one question.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub key: String,
    pub picks: Vec<String>,
    /// The "Other" text, trimmed.
    pub other: Option<String>,
}

impl Answer {
    pub fn is_skipped(&self) -> bool {
        self.picks.is_empty() && self.other.as_deref().is_none_or(str::is_empty)
    }
}

/// What the user does with a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Submit(Vec<Answer>),
    Form(BTreeMap<String, FieldValue>),
    /// Esc on the questions, or a message sent instead.
    Dismiss,
    Decline,
    Cancel,
    /// Open the link.
    Open,
}

/// What goes back to the agent.
#[derive(Debug, Clone, PartialEq)]
pub enum FormReply {
    Accept(BTreeMap<String, FieldValue>),
    Decline,
    Cancel,
}

impl QuestionRequest {
    /// Settles the request: its new state, and what the agent is told. `None`
    /// when it is not waiting any more, or the reply does not fit it.
    pub fn answer(&mut self, reply: Reply, at: u64) -> Option<FormReply> {
        let fits = matches!(
            (&self.body, &reply),
            (_, Reply::Cancel)
                | (
                    QuestionBody::Questions(_),
                    Reply::Submit(_) | Reply::Dismiss
                )
                | (QuestionBody::Form(_), Reply::Form(_) | Reply::Decline)
                | (QuestionBody::Link { .. }, Reply::Open | Reply::Decline)
                | (QuestionBody::Unsupported, Reply::Decline)
        );
        if !self.state.is_open() || !fits {
            return None;
        }
        match reply {
            Reply::Submit(answers) => {
                let content = self.content(&answers);
                self.state = QuestionState::Answered { answers, at };
                Some(FormReply::Accept(content))
            }
            Reply::Form(values) => {
                self.state = QuestionState::Answered {
                    answers: Vec::new(),
                    at,
                };
                Some(FormReply::Accept(values))
            }
            Reply::Dismiss => {
                self.state = QuestionState::Dismissed { at };
                Some(FormReply::Decline)
            }
            Reply::Decline => {
                self.state = QuestionState::Declined { at };
                Some(FormReply::Decline)
            }
            Reply::Open => {
                self.state = QuestionState::Opened;
                Some(FormReply::Accept(BTreeMap::new()))
            }
            Reply::Cancel => {
                self.state = QuestionState::Withdrawn;
                Some(FormReply::Cancel)
            }
        }
    }

    /// The server says the link step is over.
    pub fn complete(&mut self) -> bool {
        if self.state == QuestionState::Opened {
            self.state = QuestionState::Completed;
            return true;
        }
        false
    }

    /// The response content for these answers: a question the user skipped
    /// is left out.
    fn content(&self, answers: &[Answer]) -> BTreeMap<String, FieldValue> {
        let QuestionBody::Questions(questions) = &self.body else {
            return BTreeMap::new();
        };
        let mut content = BTreeMap::new();
        for question in questions {
            let Some(answer) = answers.iter().find(|a| a.key == question.key) else {
                continue;
            };
            if answer.is_skipped() {
                continue;
            }
            match (question.several, answer.picks.as_slice()) {
                (_, []) => {}
                (true, picks) => {
                    content.insert(question.key.clone(), FieldValue::Texts(picks.to_vec()));
                }
                (false, [pick, ..]) => {
                    content.insert(question.key.clone(), FieldValue::Text(pick.clone()));
                }
            }
            if let (Some(key), Some(other)) = (&question.other_key, &answer.other)
                && !other.is_empty()
            {
                content.insert(key.clone(), FieldValue::Text(other.clone()));
            }
        }
        content
    }

    /// One line per question of an answered request, as the folded card
    /// shows it: the header, the answer, and a note.
    pub fn folded_lines(&self) -> Vec<FoldedLine> {
        let (QuestionBody::Questions(questions), QuestionState::Answered { answers, .. }) =
            (&self.body, &self.state)
        else {
            return Vec::new();
        };
        questions
            .iter()
            .map(|question| {
                let answer = answers.iter().find(|a| a.key == question.key);
                let label = |value: &String| {
                    question
                        .options
                        .iter()
                        .find(|o| o.value == *value)
                        .map_or(value.clone(), |o| o.label.clone())
                };
                match answer {
                    Some(a) if !a.is_skipped() && !a.picks.is_empty() => FoldedLine {
                        header: question.header.clone(),
                        answer: a.picks.iter().map(label).collect::<Vec<_>>().join(", "),
                        note: a.other.clone().filter(|o| !o.is_empty()),
                    },
                    Some(a) if !a.is_skipped() => FoldedLine {
                        header: question.header.clone(),
                        answer: a.other.clone().unwrap_or_default(),
                        note: None,
                    },
                    _ => FoldedLine {
                        header: question.header.clone(),
                        answer: "skipped".into(),
                        note: None,
                    },
                }
            })
            .collect()
    }

    /// The headers of the questions, for the status chip and notification.
    pub fn headers(&self) -> Vec<String> {
        match &self.body {
            QuestionBody::Questions(q) => q.iter().map(|q| q.header.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// "has 2 questions" for a notification or a tooltip.
    pub fn title(&self) -> String {
        match &self.body {
            QuestionBody::Questions(q) if q.len() == 1 => "has a question".into(),
            QuestionBody::Questions(q) => format!("has {} questions", q.len()),
            QuestionBody::Link { .. } => "needs a link opened".into(),
            _ => "needs details".into(),
        }
    }
}

/// One line of a folded card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldedLine {
    pub header: String,
    pub answer: String,
    pub note: Option<String>,
}

impl FormField {
    /// Whether `value` (`None`: nothing entered) satisfies the field.
    pub fn check(&self, value: Option<&FieldValue>) -> Result<(), String> {
        let empty = match value {
            None => true,
            Some(FieldValue::Text(t)) => t.trim().is_empty(),
            Some(FieldValue::Texts(t)) => t.is_empty(),
            Some(_) => false,
        };
        if empty {
            return if self.required && !matches!(self.kind, FieldKind::Check { .. }) {
                Err("Required".into())
            } else {
                Ok(())
            };
        }
        let value = value.expect("not empty");
        match (&self.kind, value) {
            (
                FieldKind::Text {
                    min, max, pattern, ..
                },
                FieldValue::Text(text),
            ) => {
                let len = text.chars().count() as u32;
                if min.is_some_and(|m| len < m) {
                    return Err(format!("At least {} characters", min.unwrap_or(0)));
                }
                if max.is_some_and(|m| len > m) {
                    return Err(format!("At most {} characters", max.unwrap_or(0)));
                }
                if let Some(pattern) = pattern
                    && !simple_pattern(pattern, text)
                {
                    return Err("Does not match the expected format".into());
                }
                Ok(())
            }
            (
                FieldKind::Number {
                    integer, min, max, ..
                },
                FieldValue::Integer(_) | FieldValue::Number(_),
            ) => {
                let n = match value {
                    FieldValue::Integer(i) => *i as f64,
                    FieldValue::Number(f) => *f,
                    _ => unreachable!("matched above"),
                };
                if *integer && n.fract() != 0.0 {
                    return Err("Enter a whole number".into());
                }
                if min.is_some_and(|m| n < m) {
                    return Err(format!("At least {}", min.unwrap_or(0.0)));
                }
                if max.is_some_and(|m| n > m) {
                    return Err(format!("At most {}", max.unwrap_or(0.0)));
                }
                Ok(())
            }
            (FieldKind::Choice { options, .. }, FieldValue::Text(text)) => {
                if options.iter().any(|(v, _)| v == text) {
                    Ok(())
                } else {
                    Err("Pick one of the choices".into())
                }
            }
            (
                FieldKind::Choices {
                    options, min, max, ..
                },
                FieldValue::Texts(picks),
            ) => {
                if picks.iter().any(|p| !options.iter().any(|(v, _)| v == p)) {
                    return Err("Pick from the choices".into());
                }
                let n = picks.len() as u64;
                if min.is_some_and(|m| n < m) {
                    return Err(format!("Pick at least {}", min.unwrap_or(0)));
                }
                if max.is_some_and(|m| n > m) {
                    return Err(format!("Pick at most {}", max.unwrap_or(0)));
                }
                Ok(())
            }
            (FieldKind::Check { .. }, FieldValue::Bool(_)) => Ok(()),
            _ => Err("Not the kind of value this field takes".into()),
        }
    }
}

/// Checks every field; the first problem of each by key.
pub fn check_form(
    fields: &[FormField],
    values: &BTreeMap<String, FieldValue>,
) -> BTreeMap<String, String> {
    fields
        .iter()
        .filter_map(|f| {
            f.check(values.get(&f.key))
                .err()
                .map(|why| (f.key.clone(), why))
        })
        .collect()
}

/// A pattern is only checked for the shapes servers use most (a literal
/// prefix with `^`, a literal suffix with `$`, or a plain substring); any
/// other pattern is accepted and the server decides.
fn simple_pattern(pattern: &str, text: &str) -> bool {
    let (anchored_start, p) = match pattern.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    let (anchored_end, p) = match p.strip_suffix('$') {
        Some(rest) => (true, rest),
        None => (false, p),
    };
    let literal = !p.chars().any(|c| "\\.[](){}*+?|".contains(c));
    if !literal {
        return true;
    }
    match (anchored_start, anchored_end) {
        (true, true) => text == p,
        (true, false) => text.starts_with(p),
        (false, true) => text.ends_with(p),
        (false, false) => text.contains(p),
    }
}

/// What the user has entered on an MCP server's form, before Send.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormDraft {
    values: BTreeMap<String, FieldValue>,
}

impl FormDraft {
    /// A draft holding each field's default.
    pub fn new(fields: &[FormField]) -> Self {
        let mut values = BTreeMap::new();
        for f in fields {
            let default = match &f.kind {
                FieldKind::Text { default, .. } => default.clone().map(FieldValue::Text),
                FieldKind::Number {
                    integer, default, ..
                } => default.map(|d| {
                    if *integer {
                        FieldValue::Integer(d as i64)
                    } else {
                        FieldValue::Number(d)
                    }
                }),
                FieldKind::Choice { default, .. } => default.clone().map(FieldValue::Text),
                FieldKind::Choices { default, .. } if !default.is_empty() => {
                    Some(FieldValue::Texts(default.clone()))
                }
                FieldKind::Choices { .. } => None,
                FieldKind::Check { default } => Some(FieldValue::Bool(*default)),
            };
            if let Some(v) = default {
                values.insert(f.key.clone(), v);
            }
        }
        FormDraft { values }
    }

    pub fn get(&self, key: &str) -> Option<&FieldValue> {
        self.values.get(key)
    }

    /// Typed text of a text or number field; text that is not a number stays
    /// as text, so the check names the problem.
    pub fn set_text(&mut self, field: &FormField, text: &str) {
        let value = match &field.kind {
            FieldKind::Number { integer, .. } => {
                let t = text.trim();
                match (integer, t.parse::<i64>(), t.parse::<f64>()) {
                    (_, Ok(i), _) => FieldValue::Integer(i),
                    (false, _, Ok(f)) => FieldValue::Number(f),
                    (true, _, Ok(f)) => FieldValue::Number(f),
                    _ => FieldValue::Text(text.to_owned()),
                }
            }
            _ => FieldValue::Text(text.to_owned()),
        };
        self.values.insert(field.key.clone(), value);
    }

    pub fn set_choice(&mut self, key: &str, value: &str) {
        self.values
            .insert(key.to_owned(), FieldValue::Text(value.to_owned()));
    }

    /// Adds or removes one of several choices.
    pub fn toggle(&mut self, key: &str, value: &str) {
        let entry = self
            .values
            .entry(key.to_owned())
            .or_insert_with(|| FieldValue::Texts(Vec::new()));
        if let FieldValue::Texts(picks) = entry {
            match picks.iter().position(|p| p == value) {
                Some(at) => {
                    picks.remove(at);
                }
                None => picks.push(value.to_owned()),
            }
        }
    }

    pub fn flip(&mut self, key: &str) {
        let on = matches!(self.values.get(key), Some(FieldValue::Bool(true)));
        self.values.insert(key.to_owned(), FieldValue::Bool(!on));
    }

    pub fn errors(&self, fields: &[FormField]) -> BTreeMap<String, String> {
        check_form(fields, &self.values)
    }

    /// What goes to the server: the entered values, empty text left out.
    pub fn content(&self) -> BTreeMap<String, FieldValue> {
        self.values
            .iter()
            .filter(|(_, v)| match v {
                FieldValue::Text(t) => !t.trim().is_empty(),
                FieldValue::Texts(t) => !t.is_empty(),
                _ => true,
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

/// What the user has chosen so far on the question card, before Submit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionDraft {
    /// The question on view.
    pub current: usize,
    /// The highlighted option of the question on view (keys Up and Down).
    pub highlight: usize,
    /// Picked option indexes and "Other" text, per question.
    picks: Vec<Vec<usize>>,
    others: Vec<String>,
}

impl QuestionDraft {
    pub fn new(questions: &[Question]) -> Self {
        QuestionDraft {
            current: 0,
            highlight: 0,
            picks: vec![Vec::new(); questions.len()],
            others: vec![String::new(); questions.len()],
        }
    }

    /// Picks an option of the current question: replaces the pick, or
    /// toggles it when several answers are allowed.
    pub fn pick(&mut self, questions: &[Question], option: usize) {
        let Some(q) = questions.get(self.current) else {
            return;
        };
        if option >= q.options.len() {
            return;
        }
        self.highlight = option;
        let picks = &mut self.picks[self.current];
        match (q.several, picks.iter().position(|p| *p == option)) {
            (true, Some(at)) => {
                picks.remove(at);
            }
            (true, None) => picks.push(option),
            (false, _) => *picks = vec![option],
        }
    }

    pub fn move_highlight(&mut self, questions: &[Question], down: bool) {
        let count = questions.get(self.current).map_or(0, |q| q.options.len());
        if count > 0 {
            self.highlight = if down {
                (self.highlight + 1) % count
            } else {
                (self.highlight + count - 1) % count
            };
        }
    }

    pub fn set_other(&mut self, text: &str) {
        if let Some(other) = self.others.get_mut(self.current) {
            *other = text.to_owned();
        }
    }

    pub fn other(&self, question: usize) -> &str {
        self.others.get(question).map_or("", String::as_str)
    }

    pub fn picked(&self, question: usize) -> &[usize] {
        self.picks.get(question).map_or(&[], Vec::as_slice)
    }

    /// A pick or some "Other" text.
    pub fn is_answered(&self, question: usize) -> bool {
        !self.picked(question).is_empty() || !self.other(question).trim().is_empty()
    }

    pub fn go_to(&mut self, count: usize, question: usize) {
        if question < count {
            self.current = question;
            self.highlight = self.picks[question].first().copied().unwrap_or(0);
        }
    }

    /// Leaves the current question unanswered and moves on.
    pub fn skip(&mut self, count: usize) {
        self.picks[self.current].clear();
        self.others[self.current].clear();
        self.go_to(count, self.current + 1);
    }

    pub fn is_last(&self, count: usize) -> bool {
        self.current + 1 >= count
    }

    /// The answers to send, in the order of the questions.
    pub fn answers(&self, questions: &[Question]) -> Vec<Answer> {
        questions
            .iter()
            .enumerate()
            .map(|(i, q)| Answer {
                key: q.key.clone(),
                picks: self.picks[i]
                    .iter()
                    .filter_map(|p| q.options.get(*p).map(|o| o.value.clone()))
                    .collect(),
                other: Some(self.others[i].trim().to_owned()).filter(|t| !t.is_empty()),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(value: &str) -> QuestionOption {
        QuestionOption::new(value, None, None)
    }

    fn question(key: &str, header: &str, several: bool, options: &[&str]) -> Question {
        Question {
            key: key.into(),
            header: header.into(),
            text: format!("{header}?"),
            options: options.iter().map(|o| option(o)).collect(),
            several,
            other_key: Some(format!("{key}_custom")),
        }
    }

    fn request(questions: Vec<Question>) -> QuestionRequest {
        QuestionRequest {
            id: RequestId(1),
            source: QuestionSource::Agent {
                tool_call: Some("t1".into()),
            },
            message: "Please answer".into(),
            body: QuestionBody::Questions(questions),
            state: QuestionState::Pending,
            asked_at: 0,
        }
    }

    fn answer(key: &str, picks: &[&str], other: Option<&str>) -> Answer {
        Answer {
            key: key.into(),
            picks: picks.iter().map(|p| p.to_string()).collect(),
            other: other.map(str::to_owned),
        }
    }

    fn two() -> QuestionRequest {
        request(vec![
            question(
                "question_0",
                "Scope",
                false,
                &["Before (Recommended)", "Always"],
            ),
            question("question_1", "Tests", true, &["Unit", "API", "Property"]),
        ])
    }

    #[test]
    fn recommended_is_read_from_the_label_and_kept_in_the_value() {
        let o = option("Only before shipping (Recommended)");
        assert!(o.recommended);
        assert_eq!(o.label, "Only before shipping");
        assert_eq!(o.value, "Only before shipping (Recommended)");
        assert!(!option("Always").recommended);
    }

    #[test]
    fn a_single_pick_and_several_picks_go_back_under_their_keys() {
        let mut r = two();
        let reply = r
            .answer(
                Reply::Submit(vec![
                    answer("question_0", &["Always"], None),
                    answer("question_1", &["Unit", "API"], None),
                ]),
                10,
            )
            .unwrap();
        let FormReply::Accept(content) = reply else {
            panic!("accepted")
        };
        assert_eq!(content["question_0"], FieldValue::Text("Always".into()));
        assert_eq!(
            content["question_1"],
            FieldValue::Texts(vec!["Unit".into(), "API".into()])
        );
        assert_eq!(content.len(), 2);
        assert!(matches!(r.state, QuestionState::Answered { at: 10, .. }));
    }

    #[test]
    fn other_text_alone_is_the_answer_and_with_a_pick_it_is_a_note() {
        let mut r = two();
        let FormReply::Accept(content) = r
            .answer(
                Reply::Submit(vec![
                    answer("question_0", &[], Some("Only on Fridays")),
                    answer("question_1", &["Unit"], Some("but fast")),
                ]),
                1,
            )
            .unwrap()
        else {
            panic!("accepted")
        };
        assert!(!content.contains_key("question_0"));
        assert_eq!(
            content["question_0_custom"],
            FieldValue::Text("Only on Fridays".into())
        );
        assert_eq!(
            content["question_1_custom"],
            FieldValue::Text("but fast".into())
        );
        let lines = r.folded_lines();
        assert_eq!(lines[0].answer, "Only on Fridays");
        assert_eq!(lines[0].note, None);
        assert_eq!(lines[1].answer, "Unit");
        assert_eq!(lines[1].note.as_deref(), Some("but fast"));
    }

    #[test]
    fn a_skipped_question_is_left_out_and_folds_as_skipped() {
        let mut r = two();
        let FormReply::Accept(content) = r
            .answer(
                Reply::Submit(vec![
                    answer("question_0", &["Always (Recommended)"], None),
                    answer("question_1", &[], Some("   ".trim())),
                ]),
                1,
            )
            .unwrap()
        else {
            panic!("accepted")
        };
        assert!(content.keys().all(|k| k.starts_with("question_0")));
        let lines = r.folded_lines();
        assert_eq!(lines[0].answer, "Always (Recommended)");
        assert_eq!(lines[1].answer, "skipped");
        // Folded lines show the label, not the value.
        let mut labelled = two();
        labelled.answer(
            Reply::Submit(vec![answer("question_0", &["Before (Recommended)"], None)]),
            1,
        );
        assert_eq!(labelled.folded_lines()[0].answer, "Before");
    }

    #[test]
    fn dismiss_declines_and_cancel_withdraws_and_a_final_request_stays() {
        let mut r = two();
        assert_eq!(r.answer(Reply::Dismiss, 5), Some(FormReply::Decline));
        assert_eq!(r.state, QuestionState::Dismissed { at: 5 });
        // Nothing more can be answered.
        assert_eq!(r.answer(Reply::Submit(vec![]), 6), None);
        assert_eq!(r.answer(Reply::Cancel, 6), None);
        let mut c = two();
        assert_eq!(c.answer(Reply::Cancel, 1), Some(FormReply::Cancel));
        assert_eq!(c.state, QuestionState::Withdrawn);
    }

    #[test]
    fn a_reply_that_does_not_fit_the_request_changes_nothing() {
        let mut r = two();
        assert_eq!(r.answer(Reply::Open, 1), None);
        assert_eq!(r.answer(Reply::Decline, 1), None);
        assert_eq!(r.state, QuestionState::Pending);
    }

    #[test]
    fn a_link_opens_then_completes() {
        let mut r = QuestionRequest {
            body: QuestionBody::Link {
                url: "https://example.com/auth".into(),
                elicitation_id: "e1".into(),
            },
            source: QuestionSource::McpServer,
            ..two()
        };
        assert!(!r.complete());
        assert_eq!(
            r.answer(Reply::Open, 1),
            Some(FormReply::Accept(BTreeMap::new()))
        );
        assert_eq!(r.state, QuestionState::Opened);
        assert!(r.complete());
        assert_eq!(r.state, QuestionState::Completed);
    }

    fn field(key: &str, required: bool, kind: FieldKind) -> FormField {
        FormField {
            key: key.into(),
            title: key.into(),
            description: None,
            required,
            kind,
        }
    }

    #[test]
    fn form_fields_check_required_range_length_and_membership() {
        let text = field(
            "title",
            true,
            FieldKind::Text {
                min: Some(3),
                max: Some(5),
                pattern: None,
                default: None,
            },
        );
        assert_eq!(text.check(None), Err("Required".into()));
        assert_eq!(
            text.check(Some(&FieldValue::Text("  ".into()))),
            Err("Required".into())
        );
        assert!(text.check(Some(&FieldValue::Text("ab".into()))).is_err());
        assert!(
            text.check(Some(&FieldValue::Text("abcdef".into())))
                .is_err()
        );
        assert!(text.check(Some(&FieldValue::Text("abcd".into()))).is_ok());

        let number = field(
            "n",
            false,
            FieldKind::Number {
                integer: true,
                min: Some(1.0),
                max: Some(10.0),
                default: None,
            },
        );
        assert!(number.check(None).is_ok());
        assert!(number.check(Some(&FieldValue::Integer(0))).is_err());
        assert!(number.check(Some(&FieldValue::Integer(11))).is_err());
        assert!(number.check(Some(&FieldValue::Number(2.5))).is_err());
        assert!(number.check(Some(&FieldValue::Integer(5))).is_ok());

        let choice = field(
            "c",
            true,
            FieldKind::Choice {
                options: vec![("a".into(), "A".into())],
                default: None,
            },
        );
        assert!(choice.check(Some(&FieldValue::Text("b".into()))).is_err());
        assert!(choice.check(Some(&FieldValue::Text("a".into()))).is_ok());

        let choices = field(
            "m",
            false,
            FieldKind::Choices {
                options: vec![("a".into(), "A".into()), ("b".into(), "B".into())],
                min: Some(1),
                max: Some(1),
                default: vec![],
            },
        );
        assert!(choices.check(None).is_ok());
        assert!(
            choices
                .check(Some(&FieldValue::Texts(vec!["a".into(), "b".into()])))
                .is_err()
        );
        assert!(
            choices
                .check(Some(&FieldValue::Texts(vec!["c".into()])))
                .is_err()
        );
        assert!(
            choices
                .check(Some(&FieldValue::Texts(vec!["a".into()])))
                .is_ok()
        );

        // A required check box may be left unticked.
        let check = field("ok", true, FieldKind::Check { default: false });
        assert!(check.check(Some(&FieldValue::Bool(false))).is_ok());
    }

    #[test]
    fn a_literal_pattern_is_checked_and_others_are_left_to_the_server() {
        let f = |pattern: &str| {
            field(
                "p",
                false,
                FieldKind::Text {
                    min: None,
                    max: None,
                    pattern: Some(pattern.into()),
                    default: None,
                },
            )
        };
        let v = FieldValue::Text("PAY-1".into());
        assert!(f("^PAY-").check(Some(&v)).is_ok());
        assert!(f("^ORD-").check(Some(&v)).is_err());
        assert!(f("^[A-Z]+-\\d$").check(Some(&v)).is_ok());
    }

    #[test]
    fn check_form_reports_each_failing_field_once() {
        let fields = vec![
            field(
                "a",
                true,
                FieldKind::Text {
                    min: None,
                    max: None,
                    pattern: None,
                    default: None,
                },
            ),
            field("b", false, FieldKind::Check { default: false }),
        ];
        let errors = check_form(&fields, &BTreeMap::new());
        assert_eq!(errors.len(), 1);
        assert_eq!(errors["a"], "Required");
    }

    #[test]
    fn the_title_and_headers_name_the_questions() {
        let r = two();
        assert_eq!(r.title(), "has 2 questions");
        assert_eq!(r.headers(), ["Scope", "Tests"]);
        let one = request(vec![question("question_0", "Scope", false, &["a"])]);
        assert_eq!(one.title(), "has a question");
    }

    fn draft_questions() -> Vec<Question> {
        let q = |key: &str, several: bool| Question {
            key: key.into(),
            header: key.into(),
            text: String::new(),
            options: vec![
                QuestionOption::new("a", None, None),
                QuestionOption::new("b", None, None),
            ],
            several,
            other_key: Some(format!("{key}_custom")),
        };
        vec![q("question_0", false), q("question_1", true)]
    }

    #[test]
    fn a_draft_replaces_a_single_pick_and_toggles_several() {
        let qs = draft_questions();
        let mut d = QuestionDraft::new(&qs);
        d.pick(&qs, 0);
        d.pick(&qs, 1);
        assert_eq!(d.picked(0), &[1]);
        d.go_to(2, 1);
        d.pick(&qs, 0);
        d.pick(&qs, 1);
        d.pick(&qs, 0);
        assert_eq!(d.picked(1), &[1]);
        d.pick(&qs, 9);
        assert_eq!(d.picked(1), &[1]);
    }

    #[test]
    fn a_draft_skips_and_builds_the_answers_in_order() {
        let qs = draft_questions();
        let mut d = QuestionDraft::new(&qs);
        d.pick(&qs, 1);
        d.set_other("note");
        d.skip(2);
        assert_eq!(d.current, 1);
        assert!(!d.is_answered(0));
        d.pick(&qs, 0);
        assert!(d.is_last(2));
        let answers = d.answers(&qs);
        assert!(answers[0].is_skipped());
        assert_eq!(answers[1].picks, vec!["a".to_owned()]);
        d.go_to(2, 0);
        d.set_other("  free  ");
        assert_eq!(d.answers(&qs)[0].other.as_deref(), Some("free"));
    }

    #[test]
    fn the_highlight_wraps() {
        let qs = draft_questions();
        let mut d = QuestionDraft::new(&qs);
        d.move_highlight(&qs, false);
        assert_eq!(d.highlight, 1);
        d.move_highlight(&qs, true);
        assert_eq!(d.highlight, 0);
    }

    #[test]
    fn a_form_draft_blocks_until_valid_and_keeps_defaults() {
        let field = |key: &str, required: bool, kind: FieldKind| FormField {
            key: key.into(),
            title: key.into(),
            description: None,
            required,
            kind,
        };
        let fields = vec![
            field(
                "age",
                true,
                FieldKind::Number {
                    integer: true,
                    min: Some(18.0),
                    max: None,
                    default: None,
                },
            ),
            field("ok", false, FieldKind::Check { default: true }),
        ];
        let mut d = FormDraft::new(&fields);
        assert_eq!(
            d.errors(&fields).get("age").map(String::as_str),
            Some("Required")
        );
        d.set_text(&fields[0], "12");
        assert!(d.errors(&fields).contains_key("age"));
        d.set_text(&fields[0], "abc");
        assert!(d.errors(&fields).contains_key("age"));
        d.set_text(&fields[0], "30");
        assert!(d.errors(&fields).is_empty());
        d.flip("ok");
        assert_eq!(d.content().get("ok"), Some(&FieldValue::Bool(false)));
        assert_eq!(d.content().get("age"), Some(&FieldValue::Integer(30)));
    }
}
