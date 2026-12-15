//! ACP elicitation (`elicitation/create`) in Coris's terms (`040` R4): the
//! Claude adapter's question tool arrives as a form, an MCP server's form or
//! link arrives the same way.

use std::collections::BTreeMap;

use agent_client_protocol::v1::schema::{
    CreateElicitationRequest, CreateElicitationResponse, ElicitationAcceptAction,
    ElicitationAction, ElicitationCapabilities, ElicitationContentValue,
    ElicitationFormCapabilities, ElicitationMode, ElicitationPropertySchema, ElicitationSchema,
    ElicitationScope, ElicitationUrlCapabilities, EnumOption, MultiSelectItems,
};

use crate::RequestId;
use crate::question::{
    FieldKind, FieldValue, FormField, FormReply, Question, QuestionBody, QuestionOption,
    QuestionRequest, QuestionSource, QuestionState,
};

/// The adapter puts an option's preview under this `_meta` key.
const OPTION_META: &str = "_claude/askUserQuestionOption";

/// What Coris can show: forms and links.
pub(super) fn capabilities() -> ElicitationCapabilities {
    ElicitationCapabilities::new()
        .form(ElicitationFormCapabilities::new())
        .url(ElicitationUrlCapabilities::new())
}

/// The session a request belongs to and the request, with a placeholder id
/// the driver replaces. `None` for a request outside a session or of a mode
/// Coris does not know: it is declined.
pub(super) fn request(r: &CreateElicitationRequest) -> Option<(String, QuestionRequest)> {
    let ElicitationScope::Session(scope) = r.scope() else {
        return None;
    };
    let session = scope.session_id.0.to_string();
    let tool_call = scope.tool_call_id.as_ref().map(|t| t.0.to_string());
    let (source, body) = match &r.mode {
        ElicitationMode::Form(form) => {
            let questions = tool_call
                .is_some()
                .then(|| questions(&r.message, &form.requested_schema))
                .flatten();
            match questions {
                Some(q) => (
                    QuestionSource::Agent { tool_call },
                    QuestionBody::Questions(q),
                ),
                None => (
                    QuestionSource::McpServer,
                    form_fields(&form.requested_schema)
                        .map_or(QuestionBody::Unsupported, QuestionBody::Form),
                ),
            }
        }
        ElicitationMode::Url(url) => (
            QuestionSource::McpServer,
            QuestionBody::Link {
                url: url.url.clone(),
                elicitation_id: url.elicitation_id.0.to_string(),
            },
        ),
        _ => return None,
    };
    Some((
        session,
        QuestionRequest {
            id: RequestId(0),
            source,
            message: r.message.clone(),
            body,
            state: QuestionState::Pending,
            asked_at: crate::now_millis(),
        },
    ))
}

/// The answer in ACP's terms.
pub(super) fn response(reply: FormReply) -> CreateElicitationResponse {
    let action = match reply {
        FormReply::Accept(content) => {
            let content: BTreeMap<String, ElicitationContentValue> = content
                .into_iter()
                .map(|(key, value)| {
                    let value = match value {
                        FieldValue::Text(t) => ElicitationContentValue::String(t),
                        FieldValue::Integer(i) => ElicitationContentValue::Integer(i),
                        FieldValue::Number(n) => ElicitationContentValue::Number(n),
                        FieldValue::Bool(b) => ElicitationContentValue::Boolean(b),
                        FieldValue::Texts(t) => ElicitationContentValue::StringArray(t),
                    };
                    (key, value)
                })
                .collect();
            ElicitationAction::Accept(ElicitationAcceptAction::new().content(content))
        }
        FormReply::Decline => ElicitationAction::Decline,
        FormReply::Cancel => ElicitationAction::Cancel,
    };
    CreateElicitationResponse::new(action)
}

fn options(options: &[EnumOption]) -> Vec<QuestionOption> {
    options
        .iter()
        .map(|o| {
            let preview = o
                .meta
                .as_ref()
                .and_then(|m| m.get(OPTION_META))
                .and_then(|v| v.get("preview"))
                .and_then(|p| p.as_str())
                .map(str::to_owned);
            QuestionOption::new(&o.value, o.description.clone(), preview)
        })
        .collect()
}

/// The adapter's question tool: `question_<n>` properties (a string with
/// `oneOf`, or an array with `anyOf`), each with an optional
/// `question_<n>_custom` text field for "Other".
fn questions(message: &str, schema: &ElicitationSchema) -> Option<Vec<Question>> {
    let mut numbered: Vec<(usize, &String, &ElicitationPropertySchema)> = schema
        .properties
        .iter()
        .filter_map(|(key, prop)| {
            let n = key.strip_prefix("question_")?.parse::<usize>().ok()?;
            Some((n, key, prop))
        })
        .collect();
    if numbered.is_empty() {
        return None;
    }
    numbered.sort_by_key(|(n, _, _)| *n);
    numbered
        .into_iter()
        .map(|(n, key, prop)| {
            let (title, description, choices, several) = match prop {
                ElicitationPropertySchema::String(s) => {
                    (&s.title, &s.description, s.one_of.as_deref()?, false)
                }
                ElicitationPropertySchema::Array(a) => match &a.items {
                    MultiSelectItems::Titled(t) => {
                        (&a.title, &a.description, t.options.as_slice(), true)
                    }
                    _ => return None,
                },
                _ => return None,
            };
            let other = format!("{key}_custom");
            Some(Question {
                key: key.clone(),
                header: title
                    .clone()
                    .unwrap_or_else(|| format!("Question {}", n + 1)),
                text: description.clone().unwrap_or_else(|| message.to_owned()),
                options: options(choices),
                several,
                other_key: schema.properties.contains_key(&other).then_some(other),
            })
        })
        .collect()
}

/// An MCP server's form. `None` when a property is of a kind Coris cannot
/// show.
fn form_fields(schema: &ElicitationSchema) -> Option<Vec<FormField>> {
    let required = schema.required.clone().unwrap_or_default();
    schema
        .properties
        .iter()
        .map(|(key, prop)| {
            let (title, description, kind) = match prop {
                ElicitationPropertySchema::String(s) => {
                    let kind = if let Some(one_of) = &s.one_of {
                        FieldKind::Choice {
                            options: one_of
                                .iter()
                                .map(|o| (o.value.clone(), o.title.clone()))
                                .collect(),
                            default: s.default.clone(),
                        }
                    } else if let Some(values) = &s.enum_values {
                        FieldKind::Choice {
                            options: values.iter().map(|v| (v.clone(), v.clone())).collect(),
                            default: s.default.clone(),
                        }
                    } else {
                        FieldKind::Text {
                            min: s.min_length,
                            max: s.max_length,
                            pattern: s.pattern.clone(),
                            default: s.default.clone(),
                        }
                    };
                    (&s.title, &s.description, kind)
                }
                ElicitationPropertySchema::Number(n) => (
                    &n.title,
                    &n.description,
                    FieldKind::Number {
                        integer: false,
                        min: n.minimum,
                        max: n.maximum,
                        default: n.default,
                    },
                ),
                ElicitationPropertySchema::Integer(n) => (
                    &n.title,
                    &n.description,
                    FieldKind::Number {
                        integer: true,
                        min: n.minimum.map(|m| m as f64),
                        max: n.maximum.map(|m| m as f64),
                        default: n.default.map(|d| d as f64),
                    },
                ),
                ElicitationPropertySchema::Boolean(b) => (
                    &b.title,
                    &b.description,
                    FieldKind::Check {
                        default: b.default.unwrap_or(false),
                    },
                ),
                ElicitationPropertySchema::Array(a) => {
                    let choices = match &a.items {
                        MultiSelectItems::String(v) => {
                            v.values.iter().map(|v| (v.clone(), v.clone())).collect()
                        }
                        MultiSelectItems::Titled(t) => t
                            .options
                            .iter()
                            .map(|o| (o.value.clone(), o.title.clone()))
                            .collect(),
                        _ => return None,
                    };
                    (
                        &a.title,
                        &a.description,
                        FieldKind::Choices {
                            options: choices,
                            min: a.min_items,
                            max: a.max_items,
                            default: a.default.clone().unwrap_or_default(),
                        },
                    )
                }
                _ => return None,
            };
            Some(FormField {
                key: key.clone(),
                title: title.clone().unwrap_or_else(|| key.clone()),
                description: description.clone(),
                required: required.contains(key),
                kind,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: serde_json::Value) -> CreateElicitationRequest {
        serde_json::from_value(json).expect("a request")
    }

    fn adapter(questions: serde_json::Value) -> CreateElicitationRequest {
        parse(serde_json::json!({
            "mode": "form",
            "sessionId": "s1",
            "toolCallId": "t1",
            "message": "Please answer the following questions.",
            "requestedSchema": { "type": "object", "properties": questions },
        }))
    }

    fn one_of(labels: &[&str]) -> serde_json::Value {
        serde_json::json!(labels
            .iter()
            .map(|l| serde_json::json!({ "const": l, "title": l, "description": format!("{l}!") }))
            .collect::<Vec<_>>())
    }

    #[test]
    fn the_adapters_questions_become_questions_with_options_and_other() {
        let r = adapter(serde_json::json!({
            "question_0": { "type": "string", "title": "Scope", "description": "Ship it?",
                "oneOf": one_of(&["Only before shipping (Recommended)", "Always"]) },
            "question_0_custom": { "type": "string", "title": "Other" },
            "question_1": { "type": "array", "title": "Tests", "description": "Which?",
                "items": { "anyOf": one_of(&["Unit", "API"]) } },
        }));
        let (session, q) = request(&r).expect("a request");
        assert_eq!(session, "s1");
        assert_eq!(
            q.source,
            QuestionSource::Agent {
                tool_call: Some("t1".into())
            }
        );
        let QuestionBody::Questions(qs) = &q.body else {
            panic!("questions")
        };
        assert_eq!(qs.len(), 2);
        assert_eq!(qs[0].header, "Scope");
        assert_eq!(qs[0].text, "Ship it?");
        assert!(!qs[0].several);
        assert_eq!(qs[0].other_key.as_deref(), Some("question_0_custom"));
        assert!(qs[0].options[0].recommended);
        assert_eq!(qs[0].options[0].label, "Only before shipping");
        assert_eq!(qs[0].options[1].description.as_deref(), Some("Always!"));
        assert!(qs[1].several);
        assert_eq!(qs[1].other_key, None);
        assert_eq!(qs[1].options.len(), 2);
    }

    #[test]
    fn an_options_preview_comes_from_its_meta() {
        let r = adapter(serde_json::json!({
            "question_0": { "type": "string", "title": "Errors", "oneOf": [
                { "const": "enum", "title": "enum",
                  "_meta": { "_claude/askUserQuestionOption": { "preview": "pub enum E {}" } } },
                { "const": "anyhow", "title": "anyhow" } ] },
        }));
        let (_, q) = request(&r).unwrap();
        let QuestionBody::Questions(qs) = &q.body else {
            panic!("questions")
        };
        assert_eq!(qs[0].options[0].preview.as_deref(), Some("pub enum E {}"));
        assert_eq!(qs[0].options[1].preview, None);
        // One question: its text is the message.
        assert_eq!(qs[0].text, "Please answer the following questions.");
    }

    #[test]
    fn a_form_without_a_tool_call_is_a_plain_form() {
        let r = parse(serde_json::json!({
            "mode": "form", "sessionId": "s1", "message": "Details",
            "requestedSchema": { "type": "object", "required": ["title"], "properties": {
                "title": { "type": "string", "title": "Title", "minLength": 3 },
                "count": { "type": "integer", "minimum": 1, "maximum": 5 },
                "ratio": { "type": "number" },
                "notify": { "type": "boolean", "default": true },
                "kind": { "type": "string", "enum": ["bug", "task"] },
                "tags": { "type": "array", "items": { "type": "string", "enum": ["a", "b"] } },
            } },
        }));
        let (_, q) = request(&r).unwrap();
        assert_eq!(q.source, QuestionSource::McpServer);
        let QuestionBody::Form(fields) = &q.body else {
            panic!("a form")
        };
        let by = |k: &str| fields.iter().find(|f| f.key == k).unwrap();
        assert!(by("title").required);
        assert!(!by("count").required);
        assert_eq!(by("title").title, "Title");
        assert!(matches!(
            by("count").kind,
            FieldKind::Number { integer: true, min: Some(m), max: Some(x), .. } if m == 1.0 && x == 5.0
        ));
        assert!(matches!(
            by("notify").kind,
            FieldKind::Check { default: true }
        ));
        assert!(
            matches!(&by("kind").kind, FieldKind::Choice { options, .. } if options.len() == 2)
        );
        assert!(
            matches!(&by("tags").kind, FieldKind::Choices { options, .. } if options.len() == 2)
        );
    }

    #[test]
    fn a_property_coris_cannot_show_makes_the_form_unsupported() {
        let r = parse(serde_json::json!({
            "mode": "form", "sessionId": "s1", "message": "?",
            "requestedSchema": { "type": "object", "properties": {
                "nested": { "type": "object" },
            } },
        }));
        let (_, q) = request(&r).unwrap();
        assert_eq!(q.body, QuestionBody::Unsupported);
    }

    #[test]
    fn a_url_request_is_a_link_and_a_request_outside_a_session_is_refused() {
        let r = parse(serde_json::json!({
            "mode": "url", "sessionId": "s1", "message": "Sign in",
            "elicitationId": "e1", "url": "https://example.com/auth",
        }));
        let (_, q) = request(&r).unwrap();
        assert_eq!(
            q.body,
            QuestionBody::Link {
                url: "https://example.com/auth".into(),
                elicitation_id: "e1".into()
            }
        );
        let outside = parse(serde_json::json!({
            "mode": "url", "requestId": 7, "message": "Sign in",
            "elicitationId": "e2", "url": "https://example.com",
        }));
        assert!(request(&outside).is_none());
    }

    #[test]
    fn replies_go_back_as_accept_decline_or_cancel() {
        let mut content = BTreeMap::new();
        content.insert("question_0".to_owned(), FieldValue::Text("Always".into()));
        content.insert(
            "question_1".to_owned(),
            FieldValue::Texts(vec!["Unit".into(), "API".into()]),
        );
        let json = serde_json::to_value(response(FormReply::Accept(content))).unwrap();
        assert_eq!(json["action"], "accept");
        assert_eq!(json["content"]["question_0"], "Always");
        assert_eq!(
            json["content"]["question_1"],
            serde_json::json!(["Unit", "API"])
        );
        assert_eq!(
            serde_json::to_value(response(FormReply::Decline)).unwrap()["action"],
            "decline"
        );
        assert_eq!(
            serde_json::to_value(response(FormReply::Cancel)).unwrap()["action"],
            "cancel"
        );
    }
}
