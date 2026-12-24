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
pub async fn trust_fixture_hook(
    mut command: tokio::process::Command,
    cwd: &std::path::Path,
    profile: &std::path::Path,
    deadline: tokio::time::Instant,
) -> std::io::Result<()> {
    use std::{fs, io, io::Write as _, process::Stdio};
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
    use tokio::time::timeout_at;

    let mut server = command
        .args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = server
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("missing App Server stdin"))?;
    let mut lines = BufReader::new(
        server
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing App Server stdout"))?,
    )
    .lines();
    let requests = [
        json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"fixture","version":"1"},"capabilities":{"experimentalApi":true}}}),
        json!({"method":"initialized"}),
        json!({"id":2,"method":"hooks/list","params":{"cwds":[cwd.canonicalize()?]}}),
    ];
    timeout_at(deadline, async {
        for request in requests {
            input.write_all(format!("{request}\n").as_bytes()).await?;
            let Some(id) = request.get("id") else {
                continue;
            };
            let reply = loop {
                let line = lines
                    .next_line()
                    .await?
                    .ok_or_else(|| io::Error::other("fixture App Server closed"))?;
                let reply: Value = serde_json::from_str(&line)?;
                if reply["id"] == *id {
                    break reply;
                }
            };
            if reply.get("error").is_some() {
                return Err(io::Error::other(format!(
                    "fixture hook request failed: {reply}"
                )));
            }
            if *id == 2 {
                let Some([hook]) = reply["result"]["data"][0]["hooks"]
                    .as_array()
                    .map(Vec::as_slice)
                else {
                    return Err(io::Error::other(
                        "expected one hook in the disposable profile",
                    ));
                };
                let mut config = fs::OpenOptions::new()
                    .append(true)
                    .open(profile.join("config.toml"))?;
                writeln!(
                    config,
                    "\n[hooks.state.{}]\ntrusted_hash = {}",
                    hook["key"], hook["currentHash"]
                )?;
            }
        }
        Ok(())
    })
    .await
    .map_err(io::Error::other)??;
    server.kill().await?;
    Ok(())
}
