//! Launch and observe an Azami-owned Codex conversation.

#[path = "../../../../support/mock_model/codex.rs"]
mod responses;
pub use responses::trust_fixture_hook;

use crate::real::{ConversationInput, ModelState, completed_lines, rollout_files};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{fs, io, net::SocketAddr, path::Path, sync::Arc};
use tokio::process::Command;

pub const COMPACT_PROMPT: &str = "fixture-compact-summary";

pub fn router(state: Arc<ModelState>) -> Router {
    Router::new()
        .route("/v1/responses", post(respond))
        .route(
            "/v1/models",
            get(async || Json(json!({"data":[],"models":[]}))),
        )
        .with_state(state)
}

async fn respond(
    State(state): State<Arc<ModelState>>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let latest: Vec<_> = body["input"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|item| item["role"] == "user")
        .into_iter()
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter_map(|part| part["text"].as_str())
        .collect();
    let id = uuid::Uuid::new_v4().simple().to_string();
    let item = match state.next(&latest).await {
        Some((_, command)) => responses::tool(&id, &command, 1000),
        None => responses::text(&id, "Fixture complete."),
    };
    responses::response(&id, "fixture", item)
}

pub fn configure(
    launch: &mut Command,
    profile: &Path,
    project: &Path,
    model: SocketAddr,
) -> io::Result<()> {
    fs::create_dir_all(profile)?;
    fs::write(
        profile.join("auth.json"),
        r#"{"OPENAI_API_KEY":"local-fixture"}"#,
    )?;
    fs::write(
        profile.join("config.toml"),
        format!(
            r#"
model = "fixture"
model_provider = "fixture"
compact_prompt = "{COMPACT_PROMPT}"
cli_auth_credentials_store = "file"
approval_policy = "never"
sandbox_mode = "danger-full-access"
web_search = "disabled"
check_for_update_on_startup = false
[analytics]
enabled = false
[features]
daemon_updates = false
responses_websockets = false
[projects.{}]
trust_level = "trusted"
[model_providers.fixture]
name = "Local fixture"
base_url = "http://{model}/v1"
wire_api = "responses"
supports_websockets = false
"#,
            json!(project)
        ),
    )?;
    launch
        .env("CODEX_HOME", profile)
        .env("OPENAI_API_KEY", "local-fixture")
        .current_dir(project);
    Ok(())
}

pub fn inputs(profile: &Path) -> io::Result<Vec<ConversationInput>> {
    let mut inputs = Vec::new();
    for path in rollout_files(&profile.join("sessions"))? {
        let mut turn = None;
        for entry in completed_lines(&fs::read_to_string(&path)?) {
            let entry = entry?;
            let payload = &entry["payload"];
            if entry["type"] == "event_msg" && payload["type"] == "task_started" {
                turn = payload["turn_id"].as_str().map(str::to_owned);
            }
            if entry["type"] == "response_item"
                && payload["type"] == "message"
                && payload["role"] == "user"
            {
                let text = payload["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|item| item["type"] == "input_text")
                    .filter_map(|item| item["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() {
                    inputs.push(ConversationInput {
                        conversation: path.clone(),
                        turn: turn.clone(),
                        text,
                    });
                }
            }
        }
    }
    Ok(inputs)
}

pub fn turn_finished(profile: &Path, marker: &str) -> io::Result<bool> {
    for path in rollout_files(&profile.join("sessions"))? {
        let mut turn_contains_marker = false;
        let mut active_turn: Option<String> = None;
        for entry in completed_lines(&fs::read_to_string(path)?) {
            let entry = entry?;
            let payload = &entry["payload"];
            if entry["type"] == "event_msg" {
                match payload["type"].as_str() {
                    Some("task_started") => {
                        active_turn = payload["turn_id"].as_str().map(str::to_owned);
                    }
                    Some("task_complete")
                        if active_turn
                            .as_deref()
                            .is_some_and(|id| payload["turn_id"] == id) =>
                    {
                        active_turn = None;
                    }
                    _ => {}
                }
            }
            if entry["type"] == "response_item"
                && payload["type"] == "message"
                && payload["role"] == "user"
            {
                turn_contains_marker |= active_turn.is_some()
                    && payload["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|item| item["text"].as_str())
                        .any(|text| text.lines().any(|line| line == marker));
            }
        }
        if turn_contains_marker {
            return Ok(active_turn.is_none());
        }
    }
    Ok(false)
}
