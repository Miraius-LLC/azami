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
    let latest: Vec<_> = body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|item| item["role"] == "user")
        .into_iter()
        .flat_map(|item| text(&item["content"]))
        .collect();
    let reply = if body["tools"]
        .as_array()
        .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == "Bash"))
    {
        state.next(&latest).await
    } else {
        None
    };
    messages::response(
        &body["model"],
        reply
            .as_ref()
            .map(|(name, command)| (name.as_str(), command.as_str())),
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
) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(profile)?;
    fs::write(
        profile.join(".claude.json"),
        json!({
            "hasCompletedOnboarding":true,
            "autoModeOptInDismissed":true,
            "projects":{project.to_string_lossy():{"hasTrustDialogAccepted":true}}
        })
        .to_string(),
    )?;
    let hooks = ["SessionStart", "UserPromptSubmit", "SessionEnd", "Stop"]
        .into_iter()
        .map(|event| {
            (
                event.to_owned(),
                json!([{"hooks":[{"type":"command","command":hook_command}]}]),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    fs::write(
        profile.join("settings.json"),
        json!({
        "permissions":{"defaultMode":"default","allow":[format!("Bash({tool_command})")]},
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
            if entry["type"] == "user" && entry["isMeta"] != true {
                let text = text(&entry["message"]["content"]).join("\n");
                if !text.is_empty() {
                    inputs.push(ConversationInput {
                        conversation: path.clone(),
                        turn: None,
                        text,
                    });
                }
            }
        }
    }
    Ok(inputs)
}
