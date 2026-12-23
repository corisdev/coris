//! JSON-RPC 2.0 messages with `Content-Length` framing (research R3).

use std::io::{BufRead, Write};

use serde_json::{Value, json};

/// The largest message read; a bigger header is a broken stream.
const MAX_MESSAGE: usize = 256 << 20;

const CONTENT_MODIFIED: i64 = -32801;

/// One message from the other side.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Incoming {
    /// An answer to one of our requests. `Err` holds the error message.
    Response {
        id: i64,
        result: Result<Value, String>,
    },
    /// The server dropped our request, as what it reads changed meanwhile
    /// (`ContentModified`).
    Outdated {
        id: i64,
    },
    /// A request we must answer.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// Reads one framed message; `Ok(None)` at the end of the stream.
pub(crate) fn read_message(reader: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut length = None;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let header = line.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let length = length.filter(|l| *l <= MAX_MESSAGE).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "bad Content-Length")
    })?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Writes one framed message.
pub(crate) fn write_message(writer: &mut impl Write, body: &[u8]) -> std::io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(body)?;
    writer.flush()
}

pub(crate) fn request(id: i64, method: &str, params: Value) -> Vec<u8> {
    to_bytes(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
}

pub(crate) fn notification(method: &str, params: Value) -> Vec<u8> {
    to_bytes(&json!({ "jsonrpc": "2.0", "method": method, "params": params }))
}

pub(crate) fn response(id: &Value, result: Value) -> Vec<u8> {
    to_bytes(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub(crate) fn error_response(id: &Value, code: i64, message: &str) -> Vec<u8> {
    to_bytes(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    }))
}

fn to_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

/// Sorts a message; `None` for one that is none of the three.
pub(crate) fn classify(mut message: Value) -> Option<Incoming> {
    let object = message.as_object_mut()?;
    let method = object
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let params = object.remove("params").unwrap_or(Value::Null);
    match (object.remove("id"), method) {
        (Some(id), Some(method)) => Some(Incoming::Request { id, method, params }),
        (None, Some(method)) => Some(Incoming::Notification { method, params }),
        (Some(id), None) => {
            let id = id.as_i64()?;
            let error = object.remove("error");
            if (error.as_ref()).is_some_and(|e| e["code"] == CONTENT_MODIFIED) {
                return Some(Incoming::Outdated { id });
            }
            let result = match error {
                Some(error) => Err(error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_owned()),
                // A missing result and `"result": null` both mean "nothing".
                None => Ok(object.remove("result").unwrap_or(Value::Null)),
            };
            Some(Incoming::Response { id, result })
        }
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn writes_and_reads_framed_messages() {
        let mut buf = Vec::new();
        write_message(&mut buf, &request(1, "initialize", json!({}))).unwrap();
        write_message(&mut buf, &notification("exit", Value::Null)).unwrap();
        let text = String::from_utf8(buf.clone()).unwrap();
        assert!(text.starts_with("Content-Length: "));
        let mut reader = Cursor::new(buf);
        let first = read_message(&mut reader).unwrap().unwrap();
        assert_eq!(first["method"], "initialize");
        let second = read_message(&mut reader).unwrap().unwrap();
        assert_eq!(second["method"], "exit");
        assert!(read_message(&mut reader).unwrap().is_none());
    }

    #[test]
    fn other_headers_and_case_are_accepted() {
        let body = br#"{"jsonrpc":"2.0","id":3,"result":null}"#;
        let raw = format!(
            "content-length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n",
            body.len()
        );
        let mut data = raw.into_bytes();
        data.extend_from_slice(body);
        let message = read_message(&mut Cursor::new(data)).unwrap().unwrap();
        assert_eq!(
            classify(message),
            Some(Incoming::Response {
                id: 3,
                result: Ok(Value::Null)
            })
        );
    }

    #[test]
    fn a_missing_length_is_an_error() {
        let mut reader = Cursor::new(b"X: 1\r\n\r\n{}".to_vec());
        assert!(read_message(&mut reader).is_err());
    }

    #[test]
    fn classifies_requests_notifications_and_errors() {
        let request = json!({"jsonrpc":"2.0","id":"a","method":"workspace/configuration","params":{"items":[]}});
        assert!(matches!(
            classify(request),
            Some(Incoming::Request { method, .. }) if method == "workspace/configuration"
        ));
        let note = json!({"jsonrpc":"2.0","method":"$/progress","params":{}});
        assert!(matches!(
            classify(note),
            Some(Incoming::Notification { .. })
        ));
        let error = json!({"jsonrpc":"2.0","id":7,"error":{"code":-32601,"message":"no"}});
        assert_eq!(
            classify(error),
            Some(Incoming::Response {
                id: 7,
                result: Err("no".into())
            })
        );
        let missing = json!({"jsonrpc":"2.0","id":8});
        assert_eq!(
            classify(missing),
            Some(Incoming::Response {
                id: 8,
                result: Ok(Value::Null)
            })
        );
    }
}
