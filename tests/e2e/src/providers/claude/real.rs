//! Launch and observe a foreground Claude Code conversation.

#[path = "../../../../support/mock_model/claude.rs"]
mod messages;

use crate::real::{ConversationInput, ModelState, completed_lines, rollout_files};
use axum::{Json, Router, extract::State, routing::post};
use serde_json::{Value, json};
use std::{fs, io, net::SocketAddr, os::unix::fs::DirBuilderExt as _, path::Path, sync::Arc};
use tokio::process::Command;

pub fn router(state: Arc<ModelState>) -> Router {
    Router::new()
        .route("/v1/messages", post(respond))
        .route(
            "/v1/messages/count_tokens",
            post(async || Json(json!({"input_tokens":1}))),
        )
        .with_state(state)
}

async fn respond(
    State(state): State<Arc<ModelState>>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let user = body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["role"] == "user");
    let tool_results: Vec<_> = user
        .clone()
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter(|part| part["type"] == "tool_result")
        .filter_map(|part| part["tool_use_id"].as_str()?.strip_prefix("toolu_"))
        .collect();
    let has_tools = body["tools"]
        .as_array()
        .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == "Bash"));
    let user_text: Vec<_> = user.flat_map(|item| text(&item["content"])).collect();
    let reply = state
        .next(&user_text, &tool_results)
        .await
        .filter(|_| has_tools);
    messages::response(
        &body["model"],
        reply
            .as_ref()
            .map(|(_, command)| (command.call_id.as_str(), command.command.as_str())),
        "Fixture complete.",
    )
}

fn text(content: &Value) -> Vec<&str> {
    match content {
        Value::String(text) => vec![text.as_str()],
        Value::Array(parts) => parts
            .iter()
            .filter_map(|item| item["text"].as_str())
            .collect(),
        _ => Vec::new(),
    }
}

pub fn configure(
    launch: &mut Command,
    profile: &Path,
    project: &Path,
    model: SocketAddr,
    hook_command: &str,
    tool_command: &str,
    stop_command: &str,
) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(profile)?;
    fs::write(
        profile.join(".claude.json"),
        json!({
            "hasCompletedOnboarding":true,
            "projects":{project.to_string_lossy():{"hasTrustDialogAccepted":true}}
        })
        .to_string(),
    )?;
    let mut hooks = ["SessionStart", "UserPromptSubmit", "SessionEnd", "Stop"]
        .into_iter()
        .map(|event| {
            (
                event.to_owned(),
                json!([{"hooks":[{"type":"command","command":hook_command}]}]),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    hooks.get_mut("Stop").expect("fixture Stop entry")[0]["hooks"]
        .as_array_mut()
        .expect("fixture Stop hooks")
        .push(json!({"type":"command", "command":stop_command}));
    fs::write(
        profile.join("settings.json"),
        json!({
        "permissions":{"defaultMode":"default","disableAutoMode":"disable","allow":[format!("Bash({tool_command})")]},
            "hooks":hooks,
            "disableAgentView":true,
        })
        .to_string(),
    )?;
    launch
        .current_dir(project)
        .env("CLAUDE_CONFIG_DIR", profile)
        .env("ANTHROPIC_AUTH_TOKEN", "local-fixture")
        .env("ANTHROPIC_BASE_URL", format!("http://{model}"))
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_AUTOUPDATER", "1")
        .args([
            "--setting-sources",
            "user",
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
        ])
        .arg("--messaging-socket-path")
        .arg(profile.join("message.sock"));
    Ok(())
}

pub fn inputs(profile: &Path) -> io::Result<Vec<ConversationInput>> {
    let mut inputs = Vec::new();
    for path in rollout_files(&profile.join("projects"))? {
        for entry in completed_lines(&fs::read_to_string(&path)?) {
            let entry = entry?;
            let attachment = &entry["attachment"];
            let (input, is_meta) = match entry["type"].as_str() {
                Some("user") => (
                    text(&entry["message"]["content"]).join("\n"),
                    entry["isMeta"] == true,
                ),
                // The attachment is the applied input. Queue operations also
                // log the body, including when it never enters the turn.
                Some("attachment")
                    if attachment["type"] == "queued_command"
                        && attachment["commandMode"] == "prompt"
                        && attachment["origin"]["kind"] == "peer" =>
                {
                    (text(&attachment["prompt"]).join("\n"), true)
                }
                _ => continue,
            };
            let body =
                super::cross_session_body(&input).or_else(|| (!is_meta).then_some(input.as_str()));
            if let Some(body) = body.filter(|text| !text.is_empty()) {
                inputs.push(ConversationInput {
                    conversation: path.clone(),
                    turn: None,
                    text: body.to_owned(),
                });
            }
        }
    }
    Ok(inputs)
}

pub(super) fn record_stop() -> io::Result<()> {
    use std::io::{Read as _, Write as _};

    let profile = crate::peer::variable("CLAUDE_CONFIG_DIR")?.canonicalize()?;
    let hook: Value = serde_json::from_reader(io::stdin().lock().take(64 * 1024))?;
    let path = hook["transcript_path"]
        .as_str()
        .ok_or_else(|| io::Error::other("Claude Stop has no transcript path"))?;
    let path = Path::new(path).canonicalize()?;
    if hook["hook_event_name"] != "Stop" || !path.starts_with(profile.join("projects")) {
        return Err(io::Error::other(
            "Claude Stop is outside the fixture conversation",
        ));
    }
    let session = hook["session_id"]
        .as_str()
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .ok_or_else(|| io::Error::other("Claude Stop has no session ID"))?;
    if path.file_stem().and_then(|name| name.to_str()) != Some(session.to_string().as_str()) {
        return Err(io::Error::other(
            "Claude Stop does not match its transcript",
        ));
    }
    let mut stop = tempfile::NamedTempFile::new_in(&profile)?;
    writeln!(stop, "{}", fs::metadata(&path)?.len())?;
    stop.persist(profile.join(format!("{session}.stop")))?;
    Ok(())
}

pub(super) fn turn_finished(profile: &Path, marker: &str) -> io::Result<bool> {
    for path in rollout_files(&profile.join("projects"))? {
        let Some(session) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let stop = match fs::read_to_string(profile.join(format!("{session}.stop"))) {
            Ok(stop) => stop.trim().parse::<usize>().map_err(io::Error::other)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let contents = fs::read_to_string(path)?;
        let Some((before, after)) = contents.split_at_checked(stop) else {
            continue;
        };
        let mut found = false;
        for entry in completed_lines(before) {
            let entry = entry?;
            if entry["type"] == "user" {
                found |= text(&entry["message"]["content"])
                    .iter()
                    .any(|text| text.contains(marker));
            }
        }
        if found {
            // Tool results are user-role records too. Only another prompt makes this turn stale.
            for entry in completed_lines(after) {
                let entry = entry?;
                if entry["type"] == "user" && !text(&entry["message"]["content"]).is_empty() {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn reply(state: &Arc<ModelState>, history: &[Value]) -> Value {
        let response = respond(
            State(state.clone()),
            Json(json!({"model": "fixture", "messages": history, "tools": [{"name": "Bash"}]})),
        )
        .await;
        let body = axum::body::to_bytes(response.into_body(), 16_384)
            .await
            .unwrap();
        std::str::from_utf8(&body)
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str::<Value>(data).unwrap())
            .find(|event| event["type"] == "content_block_start")
            .unwrap()["content_block"]
            .clone()
    }

    #[tokio::test]
    async fn repeats_pending_instruction_when_a_notice_follows_it() {
        let state = Arc::new(ModelState::default());
        let marker = "Run the fixture CLI tool";
        state.command(marker.into(), "fixture-command".into());
        let user = |text| json!({"role": "user", "content": text});
        let mut history = vec![user("Task"), user(marker)];
        let first = reply(&state, &history).await;
        assert_eq!(first["type"], "tool_use");
        history.push(json!({"role": "user", "content": [{"type": "text", "text": "Seat notice"}]}));

        let repeated = reply(&state, &history).await;
        assert_eq!(
            repeated, first,
            "the same tool call must survive the notice"
        );

        history.push(json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "toolu_unrelated", "content": marker}
        ]}));
        assert_eq!(reply(&state, &history).await, first);
        history.push(json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": first["id"], "content": "done"}
        ]}));
        assert_eq!(reply(&state, &history).await["type"], "text");
        history.pop();
        assert_eq!(reply(&state, &history).await["type"], "text");
    }

    #[test]
    fn applied_peer_attachment_counts_once_across_the_queue_records() -> io::Result<()> {
        let profile = tempfile::tempdir()?;
        let directory = profile.path().join("projects");
        fs::create_dir(&directory)?;
        let path = directory.join("conversation.jsonl");
        let body = "Team departing has closed.";
        let frame = format!(
            "<cross-session-message from-mode=\"default\">\n{body}\n</cross-session-message>"
        );
        let enqueue = json!({"type":"queue-operation","operation":"enqueue","content":frame});
        let removed = json!({
            "type":"queue-operation","operation":"remove","reason":"absorbed_mid_turn",
            "commandUuid":"source-1","deliveryId":"delivery-1","content":frame
        });
        let applied = json!({"type":"attachment","attachment":{
            "type":"queued_command","origin":{"kind":"peer"},"commandMode":"prompt",
            "source_uuid":"source-1","delivery_id":"delivery-1","prompt":frame
        }});

        let mut human = applied.clone();
        human["attachment"]["origin"]["kind"] = json!("user");
        let control = json!({"type":"user","message":{"content":"Ordinary user input."}});
        let queued = format!("{control}\n{enqueue}\n{removed}\n{human}\n");
        fs::write(&path, &queued)?;
        assert_eq!(inputs(profile.path())?.len(), 1);

        fs::write(&path, format!("{queued}{applied}\n"))?;
        let recorded = inputs(profile.path())?;
        assert_eq!(
            recorded
                .iter()
                .map(|input| input.text.as_str())
                .collect::<Vec<_>>(),
            ["Ordinary user input.", body]
        );
        let mut second = applied.clone();
        second["attachment"]["source_uuid"] = json!("source-2");
        second["attachment"]["delivery_id"] = json!("delivery-2");
        fs::write(&path, format!("{queued}{applied}\n{second}\n"))?;
        assert_eq!(inputs(profile.path())?.len(), 3);
        Ok(())
    }

    #[test]
    fn native_peer_input_survives_without_counting_tool_output_or_unrelated_metadata()
    -> io::Result<()> {
        let profile = tempfile::tempdir()?;
        let directory = profile.path().join("projects");
        fs::create_dir(&directory)?;
        let body = "A short note.\n\n[azami-delivery:v3 00000002]";
        let native = format!(
            "Another Claude session sent a message:\n<cross-session-message from-mode=\"default\">\n{body}\n</cross-session-message>\n\nThis came from another Claude session — fixture notice."
        );
        let lines = [
            json!({"type":"user","isMeta":true,"message":{"content":body}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result","content":body}]}}),
            json!({"type":"user","isMeta":true,"message":{"content":native}}),
        ];
        let transcript = lines.map(|line| line.to_string()).join("\n");
        // The last line is invisible until it is complete.
        let path = directory.join("conversation.jsonl");
        fs::write(&path, &transcript)?;
        assert!(inputs(profile.path())?.is_empty());
        fs::write(path, format!("{transcript}\n"))?;
        let recorded = inputs(profile.path())?;
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].text, body);

        let busy = transcript.replacen(
            "Another Claude session sent a message:",
            "Another Claude session sent a message while you were working:",
            1,
        );
        fs::write(directory.join("conversation.jsonl"), format!("{busy}\n"))?;
        let recorded = inputs(profile.path())?;
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].text, body);
        Ok(())
    }
}
