//! Responses stream used by the real Codex test windows.

use axum::{
    body::Body,
    http::{Response, header},
};
use serde_json::{Value, json};

pub fn tool(id: &str, command: &str, yield_time_ms: u64) -> Value {
    json!({
        "type": "function_call",
        "name": "exec_command",
        "call_id": id,
        "arguments": json!({
            "cmd": command,
            "login": false,
            "yield_time_ms": yield_time_ms,
        }).to_string(),
    })
}

pub fn text(id: &str, text: &str) -> Value {
    json!({
        "type": "message", "role": "assistant", "id": id,
        "content": [{"type": "output_text", "text": text}],
    })
}

pub fn response(id: &str, model: &str, item: Value) -> Response<Body> {
    let mut response = json!({"id": id, "object": "response", "model": model, "output": []});
    let created = json!({"type":"response.created","response":response});
    response["status"] = json!("completed");
    response["usage"] = json!({"input_tokens":1,"output_tokens":2,"total_tokens":3});
    let body = [
        created,
        json!({"type":"response.output_item.done","item":item}),
        json!({"type":"response.completed","response":response}),
    ]
    .iter()
    .map(|event| {
        format!(
            "event: {}\ndata: {event}\n\n",
            event["type"].as_str().unwrap()
        )
    })
    .collect::<String>();
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from(body))
        .expect("valid fixture response")
}
