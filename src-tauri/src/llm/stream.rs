//! SSE chunk parser and JSON-path delta extraction.
//!
//! An event is one or more `data:` lines (LF or CRLF) ended by a blank line;
//! other fields are ignored and `data: [DONE]` is a no-op. Some providers omit
//! the final newline, so a pending event is flushed at EOF. Bytes are decoded
//! only as complete JSON payloads; invalid UTF-8 or malformed JSON is an error.

use crate::llm::LlmError;
use futures_util::StreamExt;

pub struct StreamOutcome {
    pub full_response: String,
    pub usage: Option<serde_json::Value>,
}

pub async fn stream_sse(
    response: reqwest::Response,
    on_delta: &mut impl FnMut(String) -> Result<(), LlmError>,
    mut extract_delta: impl FnMut(&serde_json::Value) -> Result<Option<String>, LlmError>,
) -> Result<StreamOutcome, LlmError> {
    let mut full_response = String::new();
    let mut usage: Option<serde_json::Value> = None;
    let mut buf: Vec<u8> = Vec::new();
    let mut data: Option<Vec<u8>> = None;
    let mut stream = response.bytes_stream();

    while let Some(bytes) = stream.next().await {
        buf.extend_from_slice(&bytes?);
        let mut start = 0;
        while let Some(i) = buf[start..].iter().position(|&b| b == b'\n') {
            process_line(
                &buf[start..start + i],
                &mut data,
                on_delta,
                &mut extract_delta,
                &mut full_response,
                &mut usage,
            )?;
            start += i + 1;
        }
        buf.drain(..start);
    }
    if !buf.is_empty() {
        process_line(
            &buf,
            &mut data,
            on_delta,
            &mut extract_delta,
            &mut full_response,
            &mut usage,
        )?;
    }
    if let Some(d) = data {
        dispatch(&d, on_delta, &mut extract_delta, &mut full_response, &mut usage)?;
    }

    Ok(StreamOutcome {
        full_response,
        usage,
    })
}

fn process_line(
    line: &[u8],
    data: &mut Option<Vec<u8>>,
    on_delta: &mut impl FnMut(String) -> Result<(), LlmError>,
    extract_delta: &mut impl FnMut(&serde_json::Value) -> Result<Option<String>, LlmError>,
    full_response: &mut String,
    usage: &mut Option<serde_json::Value>,
) -> Result<(), LlmError> {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.is_empty() {
        if let Some(d) = data.take() {
            dispatch(&d, on_delta, extract_delta, full_response, usage)?;
        }
    } else if let Some(value) = line.strip_prefix(b"data:") {
        let value = value.strip_prefix(b" ").unwrap_or(value);
        match data {
            Some(d) => {
                d.push(b'\n');
                d.extend_from_slice(value);
            }
            None => *data = Some(value.to_vec()),
        }
    }
    Ok(())
}

fn dispatch(
    payload: &[u8],
    on_delta: &mut impl FnMut(String) -> Result<(), LlmError>,
    extract_delta: &mut impl FnMut(&serde_json::Value) -> Result<Option<String>, LlmError>,
    full_response: &mut String,
    usage: &mut Option<serde_json::Value>,
) -> Result<(), LlmError> {
    let payload = payload.trim_ascii();
    if payload.is_empty() || payload == b"[DONE]" {
        return Ok(());
    }
    let parsed: serde_json::Value = serde_json::from_slice(payload)?;
    if usage.is_none() {
        if let Some(u) = parsed.get("usage").filter(|u| !u.is_null()) {
            *usage = Some(u.clone());
        }
    }
    if let Some(delta) = extract_delta(&parsed)? {
        if !delta.is_empty() {
            full_response.push_str(&delta);
            on_delta(delta)?;
        }
    }
    Ok(())
}

/// Resolve a dotted/bracketed JSON path like `choices[0].delta.content`.
/// Returns the string value at that path, or `None` if missing or
/// non-string.
pub fn extract_by_path(value: &serde_json::Value, path: &str) -> Option<String> {
    if path.is_empty() {
        return value.as_str().map(String::from);
    }
    let mut current = value;
    let normalized: String = path
        .chars()
        .map(|c| match c {
            '[' => '.',
            ']' => '\0',
            other => other,
        })
        .filter(|c| *c != '\0')
        .collect();
    for key in normalized.split('.') {
        if key.is_empty() {
            continue;
        }
        current = if let Ok(idx) = key.parse::<usize>() {
            current.as_array()?.get(idx)?
        } else {
            current.get(key)?
        };
    }
    current.as_str().map(String::from)
}

/// Streaming-delta extractor that mirrors the JS `getStreamingContent`:
/// try `default_path` with `.message.` → `.delta.` swapped, then a set
/// of known-good fallbacks, then `default_path` itself.
pub fn extract_streaming_delta(
    parsed: &serde_json::Value,
    default_path: &str,
) -> Option<String> {
    let modified = default_path.replace(".message.", ".delta.");
    let paths: [&str; 6] = [
        modified.as_str(),
        "choices[0].delta.content",
        "candidates[0].content.parts[0].text",
        "delta.text",
        "text",
        default_path,
    ];
    for p in paths {
        if let Some(s) = extract_by_path(parsed, p) {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

/// One Anthropic Messages reply, rebuilt from its SSE events (or its JSON body) so it can be sent back as an
/// `assistant` turn. Every protocol violation is an error: a tool loop on a half-understood reply would act on garbage.
#[derive(Default)]
pub struct AnthropicReply {
    pub content: Vec<serde_json::Value>,
    pub stop_reason: Option<String>,
    partial_json: Vec<String>,
}

fn protocol(msg: impl std::fmt::Display) -> LlmError {
    LlmError::Protocol(msg.to_string())
}

fn check_block(block: &serde_json::Value) -> Result<(), LlmError> {
    match block["type"].as_str() {
        Some("text") if block["text"].is_string() => Ok(()),
        Some("thinking") if block["thinking"].is_string() && block["signature"].is_string() => Ok(()),
        Some("redacted_thinking") if block["data"].is_string() => Ok(()),
        Some("tool_use") if block["id"].is_string() && block["name"].is_string() => Ok(()),
        _ => Err(protocol(format!("unsupported content block {block}"))),
    }
}

impl AnthropicReply {
    pub fn from_message(json: &serde_json::Value) -> Result<Self, LlmError> {
        let content = json["content"]
            .as_array()
            .ok_or_else(|| protocol(format!("message without content: {json}")))?
            .clone();
        for block in &content {
            check_block(block)?;
        }
        let stop_reason = json["stop_reason"].as_str().map(String::from);
        Ok(Self { content, stop_reason, partial_json: Vec::new() })
    }

    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter(|b| b["type"] == "text")
            .map(|b| b["text"].as_str().expect("checked by check_block"))
            .collect()
    }

    /// One SSE event; returns its text delta.
    pub fn on_event(&mut self, ev: &serde_json::Value) -> Result<Option<String>, LlmError> {
        let block = |reply: &mut Self| -> Result<usize, LlmError> {
            let i = ev["index"].as_u64().ok_or_else(|| protocol(format!("event without index: {ev}")))? as usize;
            match i < reply.content.len() {
                true => Ok(i),
                false => Err(protocol(format!("event for unknown block {i}: {ev}"))),
            }
        };
        match ev["type"].as_str() {
            Some("message_start" | "ping" | "message_stop") => {}
            Some("content_block_start") => {
                let b = ev["content_block"].clone();
                check_block(&b)?;
                if ev["index"].as_u64() != Some(self.content.len() as u64) {
                    return Err(protocol(format!("block out of order: {ev}")));
                }
                self.content.push(b);
                self.partial_json.push(String::new());
            }
            Some("content_block_delta") => {
                let i = block(self)?;
                let d = &ev["delta"];
                // (block type, delta field, block field); thinking goes back to the API unmodified, so it is kept whole
                let (kind, field, into) = match d["type"].as_str() {
                    Some("text_delta") => ("text", "text", Some("text")),
                    Some("thinking_delta") => ("thinking", "thinking", Some("thinking")),
                    Some("signature_delta") => ("thinking", "signature", Some("signature")),
                    Some("input_json_delta") => ("tool_use", "partial_json", None),
                    _ => return Err(protocol(format!("unsupported delta: {ev}"))),
                };
                let piece = d[field].as_str().ok_or_else(|| protocol(format!("delta without {field}: {ev}")))?;
                if self.content[i]["type"] != kind {
                    return Err(protocol(format!("delta for a {} block: {ev}", self.content[i]["type"])));
                }
                match into {
                    None => self.partial_json[i].push_str(piece),
                    Some(key) => {
                        let mut s = self.content[i][key].as_str().expect("checked by check_block").to_string();
                        s.push_str(piece);
                        self.content[i][key] = s.into();
                    }
                }
                if kind == "text" {
                    return Ok(Some(piece.to_string()));
                }
            }
            Some("content_block_stop") => {
                let i = block(self)?;
                if self.content[i]["type"] == "tool_use" && !self.partial_json[i].is_empty() {
                    self.content[i]["input"] = serde_json::from_str(&self.partial_json[i])?;
                }
            }
            Some("message_delta") => {
                if let Some(r) = ev["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(r.to_string());
                }
            }
            Some("error") => return Err(protocol(format!("stream error: {}", ev["error"]))),
            _ => return Err(protocol(format!("unknown event {ev}"))),
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(chunks: Vec<Vec<u8>>) -> Result<(StreamOutcome, Vec<String>), LlmError> {
        let body = reqwest::Body::wrap_stream(futures_util::stream::iter(
            chunks.into_iter().map(Ok::<_, std::io::Error>),
        ));
        let response = reqwest::Response::from(tauri::http::Response::new(body));
        let mut events = Vec::new();
        let outcome = stream_sse(
            response,
            &mut |d| {
                events.push(d);
                Ok(())
            },
            |v| Ok(extract_by_path(v, "choices[0].delta.content")),
        )
        .await;
        outcome.map(|o| (o, events))
    }

    #[tokio::test]
    async fn utf8_split_at_every_offset() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"café 日本 🎉\"}}]}\n\ndata: [DONE]\n\n"
            .as_bytes()
            .to_vec();
        let (whole, whole_events) = run(vec![body.clone()]).await.unwrap();
        assert_eq!(whole.full_response, "café 日本 🎉");
        assert_eq!(whole_events.len(), 1);

        let mut splits: Vec<Vec<Vec<u8>>> = (1..body.len())
            .map(|i| vec![body[..i].to_vec(), body[i..].to_vec()])
            .collect();
        splits.push(body.iter().map(|b| vec![*b]).collect());
        for chunks in splits {
            let (o, events) = run(chunks).await.unwrap();
            assert_eq!(o.full_response, whole.full_response);
            assert_eq!(events, whole_events);
        }
    }

    #[tokio::test]
    async fn frames() {
        let d = |s: &str| format!("{{\"choices\":[{{\"delta\":{{\"content\":\"{s}\"}}}}]}}");
        let cases: Vec<(Vec<u8>, &str)> = vec![
            (format!("data: {}\r\n\r\ndata: {}\r\n\r\n", d("a"), d("b")).into_bytes(), "ab"),
            (b"data: {\"choices\":[{\"delta\":\ndata: {\"content\":\"x\"}}]}\n\n".to_vec(), "x"),
            (
                format!(": keepalive\nevent: foo\nid: 1\nretry: 10\ndata: {}\n\n", d("y")).into_bytes(),
                "y",
            ),
            (b"data: [DONE]\n\n".to_vec(), ""),
            (format!("data: {}\n\ndata: {}", d("p"), d("q")).into_bytes(), "pq"),
        ];
        for (input, expected) in cases {
            let (o, _) = run(vec![input.clone()]).await.unwrap();
            assert_eq!(o.full_response, expected, "{}", String::from_utf8_lossy(&input));
        }
    }

    #[tokio::test]
    async fn usage_captured() {
        let (o, _) = run(vec![b"data: {\"choices\":[],\"usage\":{\"total_tokens\":3}}\n\n".to_vec()])
            .await
            .unwrap();
        assert_eq!(o.usage, Some(serde_json::json!({"total_tokens": 3})));
    }

    fn anthropic(events: &[serde_json::Value]) -> Result<(AnthropicReply, String), LlmError> {
        let mut reply = AnthropicReply::default();
        let mut text = String::new();
        for ev in events {
            text.extend(reply.on_event(ev)?);
        }
        Ok((reply, text))
    }

    #[test]
    fn anthropic_tool_use_rebuilt() {
        use serde_json::json;
        let (reply, text) = anthropic(&[
            json!({"type": "message_start", "message": {}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "hmm"}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "sig"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "Let me "}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "look."}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "t1", "name": "screenshot", "input": {}}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"a\":"}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "1}"}}),
            json!({"type": "content_block_stop", "index": 2}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}}),
            json!({"type": "message_stop"}),
        ])
        .unwrap();
        assert_eq!(text, "Let me look.");
        assert_eq!(reply.stop_reason.as_deref(), Some("tool_use"));
        assert_eq!(
            reply.content,
            vec![
                json!({"type": "thinking", "thinking": "hmm", "signature": "sig"}),
                json!({"type": "text", "text": "Let me look."}),
                json!({"type": "tool_use", "id": "t1", "name": "screenshot", "input": {"a": 1}}),
            ]
        );
    }

    #[test]
    fn anthropic_violations_error() {
        use serde_json::json;
        let start = |b| json!({"type": "content_block_start", "index": 0, "content_block": b});
        let cases = [
            vec![start(json!({"type": "tool_use", "name": "screenshot", "input": {}}))],
            vec![start(json!({"type": "thinking", "thinking": ""}))], // no signature
            vec![start(json!({"type": "server_tool_use", "id": "s", "name": "web_search"}))],
            vec![json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})],
            vec![json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "x"}})],
            vec![
                start(json!({"type": "text", "text": ""})),
                json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{}"}}),
            ],
            vec![json!({"type": "error", "error": {"type": "overloaded_error"}})],
            vec![json!({"type": "surprise"})],
        ];
        for events in cases {
            assert!(matches!(anthropic(&events), Err(LlmError::Protocol(_))), "{events:?}");
        }
        assert!(AnthropicReply::from_message(&json!({"content": [{"type": "tool_use", "name": "x"}]})).is_err());
    }

    #[tokio::test]
    async fn invalid_frames_error() {
        let cases: Vec<Vec<u8>> = vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"\xff\"}}]}\n\n".to_vec(),
            b"data: {nope\n\n".to_vec(),
        ];
        for input in cases {
            assert!(matches!(run(vec![input]).await, Err(LlmError::Json(_))));
        }
    }
}
