//! Messages stream used by the real Claude Code test windows.

use axum::{
    http::header,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

pub fn response(model: &Value, reply: Option<(&str, &str)>, text: &str) -> Response {
    let message = json!({"id":"msg_fixture","type":"message","role":"assistant",
        "content":[],"model":model,"stop_reason":null,"stop_sequence":null,
        "usage":{"input_tokens":1,"output_tokens":0}});
    let mut events = vec![("message_start", json!({"message":message}))];
    if let Some((marker, command)) = reply {
        events.push((
            "content_block_start",
            json!({"index":0,"content_block":{
                "type":"tool_use","id":format!("toolu_{}", marker.replace('-', "_")),
                "name":"Bash","input":{}
            }}),
        ));
        events.push((
            "content_block_delta",
            json!({"index":0,"delta":{
                "type":"input_json_delta","partial_json":json!({
                    "command":command,"description":"Run fixture command"
                }).to_string()
            }}),
        ));
    } else {
        events.extend([
            (
                "content_block_start",
                json!({"index":0,"content_block":{"type":"text","text":""}}),
            ),
            (
                "content_block_delta",
                json!({"index":0,"delta":{"type":"text_delta","text":text}}),
            ),
        ]);
    }
    events.extend([
        ("content_block_stop", json!({"index":0})),
        ("message_delta", json!({"delta":{"stop_reason":if reply.is_some() {"tool_use"} else {"end_turn"},"stop_sequence":null},"usage":{"output_tokens":10}})),
        ("message_stop", json!({})),
    ]);
    let mut response = String::new();
    for (name, mut data) in events {
        use std::fmt::Write as _;
        data["type"] = json!(name);
        write!(response, "event: {name}\ndata: {data}\n\n").unwrap();
    }
    ([(header::CONTENT_TYPE, "text/event-stream")], response).into_response()
}
