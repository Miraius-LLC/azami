//! Launch and observe an Azami-owned Codex conversation.

#[path = "../../../../support/mock_model/codex.rs"]
mod responses;

use crate::real::{ConversationInput, ModelState, completed_lines, rollout_files};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs, io,
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::process::Command;

pub const COMPACT_PROMPT: &str = "fixture-compact-summary";
pub(crate) const CHILD_PROMPT: &str = "Fixture: start one Codex child.";
pub(crate) const CHILD_WORK: &str = "Return the child fixture result and finish.";
pub(crate) const WAIT_CHILD_PROMPT: &str = "Fixture: wait for the Codex child.";
pub(crate) const WAIT_CHILD: &str = "fixture-wait-child";
const SPAWN_CHILD: &str = "fixture-spawn-child";
const SIDE_PROMPT: &str = "Fixture side-chat prompt.";
const SIDE_REPLY: &str = "Fixture side-chat ready.";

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
    let input = body["input"].as_array().into_iter().flatten();
    let trace_tools = std::env::var_os("AZAMI_E2E_TRACE_CODEX_TOOLS").is_some();
    if trace_tools {
        for item in input.clone() {
            if item["type"] == "function_call_output" {
                trace_tool(item, None, None);
            }
        }
    }
    let tool_results: Vec<_> = input
        .clone()
        .filter(|item| item["type"] == "function_call_output")
        .filter_map(|item| item["call_id"].as_str())
        .collect();
    let user_text: Vec<_> = input
        .filter(|item| item["role"] == "user")
        .flat_map(|item| item["content"].as_array().into_iter().flatten())
        .filter_map(|part| part["text"].as_str())
        .collect();
    let id = uuid::Uuid::new_v4().simple().to_string();
    let item = match state.next(&user_text, &tool_results).await {
        Some((marker, command)) => {
            let item = responses::tool(&command.call_id, &command.command, 1000);
            if trace_tools {
                trace_tool(&item, Some(&marker), None);
            }
            item
        }
        None if user_text.last() == Some(&SIDE_PROMPT) => responses::text(&id, SIDE_REPLY),
        None => child_tool(&body, &user_text)
            .unwrap_or_else(|| responses::text(&id, "Fixture complete.")),
    };
    responses::response(&id, "fixture", item)
}

fn child_tool(body: &Value, user_text: &[&str]) -> Option<Value> {
    let output = |call| {
        body["input"].as_array()?.iter().find(|item| {
            item["type"] == "function_call_output" && item["call_id"] == call
        })
    };
    let (name, call_id, arguments) = match user_text.last().copied()? {
        CHILD_PROMPT if output(SPAWN_CHILD).is_none() => (
            "spawn_agent",
            SPAWN_CHILD,
            json!({"message": CHILD_WORK}),
        ),
        WAIT_CHILD_PROMPT if output(WAIT_CHILD).is_none() => {
            let result: Value =
                serde_json::from_str(output(SPAWN_CHILD)?["output"].as_str()?).ok()?;
            (
                "wait_agent",
                WAIT_CHILD,
                json!({"targets": [result["agent_id"].as_str()?]}),
            )
        }
        _ => return None,
    };
    Some(json!({
        "type": "function_call", "namespace": "multi_agent_v1", "name": name,
        "call_id": call_id, "arguments": arguments.to_string(),
    }))
}

fn trace_tool(item: &Value, marker: Option<&str>, rollout_timestamp: Option<&Value>) {
    static RECORDED: OnceLock<Mutex<HashSet<(String, &'static str)>>> = OnceLock::new();
    let source = match (marker, rollout_timestamp) {
        (Some(_), _) => "model_response",
        (_, Some(_)) => "codex_rollout",
        _ => "model_request",
    };
    let Some(call_id) = item["call_id"].as_str() else {
        return;
    };
    if !RECORDED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap()
        .insert((call_id.to_owned(), source))
    {
        return;
    }
    let utc_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    println!(
        "CODEX_FIXTURE_TOOL {}",
        json!({ "utc_ms": utc_ms, "source": source, "marker": marker, "rollout_timestamp": rollout_timestamp, "item": item })
    );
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
    configure_launch(launch, profile, project);
    Ok(())
}

pub(super) fn configure_launch(launch: &mut Command, profile: &Path, project: &Path) {
    launch
        .env("CODEX_HOME", profile)
        .env("OPENAI_API_KEY", "local-fixture")
        .current_dir(project);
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
                let source = serde_json::to_value(profile.join("hooks.json").canonicalize()?)?;
                let hooks = reply["result"]["data"][0]["hooks"]
                    .as_array()
                    .filter(|hooks| !hooks.is_empty())
                    .ok_or_else(|| io::Error::other("missing hooks in the disposable profile"))?;
                if hooks.iter().any(|hook| hook["sourcePath"] != source) {
                    return Err(io::Error::other(
                        "unexpected hook outside the disposable profile",
                    ));
                }
                let mut config = fs::OpenOptions::new()
                    .append(true)
                    .open(profile.join("config.toml"))?;
                for hook in hooks {
                    writeln!(
                        config,
                        "\n[hooks.state.{}]\ntrusted_hash = {}",
                        hook["key"], hook["currentHash"]
                    )?;
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(io::Error::other)??;
    server.kill().await?;
    Ok(())
}

pub fn inputs(profile: &Path) -> io::Result<Vec<ConversationInput>> {
    let trace_tools = std::env::var_os("AZAMI_E2E_TRACE_CODEX_TOOLS").is_some();
    let mut inputs = Vec::new();
    for path in rollout_files(&profile.join("sessions"))? {
        let mut turn = None;
        for entry in completed_lines(&fs::read_to_string(&path)?) {
            let entry = entry?;
            let payload = &entry["payload"];
            if trace_tools
                && entry["type"] == "response_item"
                && payload["type"] == "function_call_output"
            {
                trace_tool(payload, None, entry.get("timestamp"));
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    async fn reply(state: &Arc<ModelState>, input: &[Value]) -> Value {
        let response = respond(State(state.clone()), Json(json!({"input": input}))).await;
        let body = axum::body::to_bytes(response.into_body(), 16_384)
            .await
            .unwrap();
        std::str::from_utf8(&body)
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str::<Value>(data).unwrap())
            .find(|event| event["type"] == "response.output_item.done")
            .unwrap()["item"]
            .clone()
    }

    #[tokio::test]
    async fn repeats_pending_instruction_when_a_notice_follows_it() {
        let state = Arc::new(ModelState::default());
        let marker = "Run the fixture CLI tool";
        state.command(marker.into(), "fixture-command".into());
        let user = |text| json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]});
        let mut input = vec![user("Task"), user(marker)];
        let first = reply(&state, &input).await;
        assert_eq!(first["type"], "function_call");
        input.push(user("Seat notice"));

        let repeated = reply(&state, &input).await;
        assert_eq!(
            repeated, first,
            "the same tool call must survive the notice"
        );

        input.push(json!({"type":"function_call_output", "call_id":"unrelated", "output":marker}));
        assert_eq!(reply(&state, &input).await, first);
        input.push(
            json!({"type":"function_call_output", "call_id":first["call_id"], "output":"done"}),
        );
        assert_eq!(reply(&state, &input).await["type"], "message");
        input.pop();
        assert_eq!(reply(&state, &input).await["type"], "message");
    }
}
