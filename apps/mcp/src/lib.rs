//! Launch-scoped stdio tools for an owned Member conversation.

use std::io;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, BufReader},
    sync::watch,
};

const MAX_FRAME: u64 = 1024 * 1024;
/// The registered name of the launch-scoped Member MCP server.
pub const MEMBER_SERVER_NAME: &str = "azami_member";

/// List the Tasks assigned to the bound Member.
pub const TASK_LIST: &str = "task_list";
/// Submit a Result for a Task assigned to the bound Member.
pub const TASK_RESULT: &str = "task_result";

/// The only operations accepted from the provider. The verified owner
/// channel supplies the Server, Team, Member and placement.
#[derive(Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Request {
    TaskList { cursor: Option<String> },
    TaskResult { task_id: String, body: String },
}

/// A Task assigned to the launch's pinned Member.
#[derive(Deserialize, Serialize)]
pub struct Task {
    pub task_id: String,
    pub summary: String,
    pub acceptance_criteria: Vec<String>,
    pub editable_paths: Vec<String>,
}

/// Success data safe to return to the conversation.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub enum Reply {
    Tasks {
        tasks: Vec<Task>,
        next_cursor: Option<String>,
    },
    Result {
        report_id: String,
    },
}

/// Failures sent by the verified owner channel. No raw downstream errors
/// or connection references cross the tool boundary.
#[derive(Debug, Deserialize, Serialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Rejection {
    #[error("The selected Member seat or Task is unavailable.")]
    Unavailable,
    #[error("The Result was refused.")]
    ResultRefused,
    #[error(
        "The Result outcome is unknown. Ask an authorized coordinator to run {next_command} and look for Report {report_id} (Command ID {command_id}). Follow the history pages if needed. Do not submit another Result to check the outcome."
    )]
    OutcomeUnknown {
        command_id: String,
        report_id: String,
        next_command: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArguments {
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultArguments {
    task_id: String,
    body: String,
}

#[derive(Deserialize)]
struct ToolCall {
    name: String,
    #[serde(default = "empty_object")]
    arguments: Value,
}

fn empty_object() -> Value {
    json!({})
}

fn tool_call(params: Value) -> Result<Request, (i32, &'static str)> {
    let invalid = (-32602, "Invalid tool arguments");
    let call: ToolCall = serde_json::from_value(params).map_err(|_| invalid)?;
    match call.name.as_str() {
        TASK_LIST => {
            let args: ListArguments =
                serde_json::from_value(call.arguments).map_err(|_| invalid)?;
            Ok(Request::TaskList {
                cursor: args.cursor,
            })
        }
        TASK_RESULT => {
            let args: ResultArguments =
                serde_json::from_value(call.arguments).map_err(|_| invalid)?;
            if args.task_id.trim().is_empty() || args.task_id.chars().any(char::is_control) {
                return Err(invalid);
            }
            Ok(Request::TaskResult {
                task_id: args.task_id,
                body: args.body,
            })
        }
        _ => Err((-32602, "Unknown tool")),
    }
}

fn tools() -> Value {
    json!({"tools": [
        {
            "name": TASK_LIST,
            "description": "List open Tasks assigned to this Member. Pass back the returned cursor to continue.",
            "inputSchema": {"type": "object", "properties": {"cursor": {"type": "string"}}, "additionalProperties": false}
        },
        {
            "name": TASK_RESULT,
            "description": "Write an explicit Result for a Task assigned to this Member.",
            "inputSchema": {
                "type": "object",
                "properties": {"task_id": {"type": "string"}, "body": {"type": "string"}},
                "required": ["task_id", "body"],
                "additionalProperties": false
            }
        }
    ]})
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

async fn response(
    message: Value,
    initialized: &mut bool,
    dispatch: &mut impl AsyncFnMut(Request) -> Result<Reply, Rejection>,
) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(rpc_error(Value::Null, -32600, "Invalid request"));
    };
    let id = object.get("id");
    let method = message["method"].as_str();
    if message["jsonrpc"] != "2.0"
        || method.is_none()
        || id.is_some_and(|id| !id.is_string() && !id.is_i64() && !id.is_u64())
    {
        return Some(rpc_error(Value::Null, -32600, "Invalid request"));
    }
    let id = id?.clone();
    let result = match method.unwrap_or_default() {
        "initialize" if !*initialized => {
            *initialized = true;
            let version = message["params"]["protocolVersion"]
                .as_str()
                .filter(|version| {
                    matches!(
                        *version,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "azami", "version": env!("CARGO_PKG_VERSION")}
            })
        }
        "ping" => json!({}),
        "tools/list" if *initialized => tools(),
        "tools/call" if *initialized => match tool_call(message["params"].clone()) {
            Ok(request) => match dispatch(request).await {
                Ok(reply) => {
                    let data = json!(reply);
                    json!({"content": [{"type": "text", "text": data.to_string()}]})
                }
                Err(error) => {
                    let data = json!({"error": error, "message": error.to_string()});
                    json!({"isError": true, "content": [{"type": "text", "text": data.to_string()}]})
                }
            },
            Err((code, message)) => return Some(rpc_error(id, code, message)),
        },
        _ => return Some(rpc_error(id, -32601, "Unsupported method")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Serve MCP over the provider child's stdio. The caller supplies the
/// already verified, pinned owner channel as `dispatch`. Dropping its
/// liveness sender or setting it to false closes the tools.
///
/// # Errors
/// Returns an I/O error if the provider stream fails or exceeds the frame limit.
pub async fn serve(
    input: impl AsyncRead + Unpin,
    mut output: impl AsyncWrite + Unpin,
    mut live: watch::Receiver<bool>,
    mut dispatch: impl AsyncFnMut(Request) -> Result<Reply, Rejection>,
) -> io::Result<()> {
    use tokio::io::AsyncBufReadExt as _;

    let mut input = BufReader::new(input);
    let mut initialized = false;
    let mut line = Vec::new();
    let session = async {
        loop {
            line.clear();
            if (&mut input)
                .take(MAX_FRAME)
                .read_until(b'\n', &mut line)
                .await?
                == 0
            {
                return Ok(());
            }
            if line.last() != Some(&b'\n') {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let response = match serde_json::from_slice(&line) {
                Ok(message) => response(message, &mut initialized, &mut dispatch).await,
                Err(_) => Some(rpc_error(Value::Null, -32700, "Invalid JSON")),
            };
            if let Some(response) = response {
                let mut frame = serde_json::to_vec(&response)?;
                frame.push(b'\n');
                output.write_all(&frame).await?;
                output.flush().await?;
            }
        }
    };
    tokio::select! {
        biased;
        _ = live.wait_for(|active| !*active) => Ok(()),
        result = session => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::AsyncBufReadExt as _, sync::Notify};

    #[tokio::test]
    async fn tools_reject_selectors_and_dispatch_only_fixed_operations() {
        let mut initialized = false;
        let mut calls = 0;
        {
            let mut dispatch = async |request| {
                calls += 1;
                match request {
                    Request::TaskList { cursor: None } => Ok(Reply::Tasks {
                        tasks: Vec::new(),
                        next_cursor: None,
                    }),
                    Request::TaskList { cursor: Some(_) } => panic!("unexpected cursor"),
                    Request::TaskResult { task_id, body } => {
                        assert_eq!(task_id, "task:assigned");
                        assert_eq!(body, "done");
                        Ok(Reply::Result {
                            report_id: "report:written".into(),
                        })
                    }
                }
            };
            let mut call = async |method, params| {
                response(
                    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
                    &mut initialized,
                    &mut dispatch,
                )
                .await
                .unwrap()
            };
            assert_eq!(
                call("tools/list", Value::Null).await["error"]["code"],
                -32601
            );
            call("initialize", json!({"protocolVersion": "2025-11-25"})).await;
            let listed = call("tools/list", Value::Null).await;
            let names: Vec<_> = listed["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tool| tool["name"].as_str().unwrap())
                .collect();
            assert_eq!(names, [TASK_LIST, TASK_RESULT]);
            for arguments in [
                json!({"team_id": "other"}),
                json!({"member_id": "other"}),
                json!({"origin": "other"}),
                json!({"placement": "other"}),
            ] {
                assert_eq!(
                    call(
                        "tools/call",
                        json!({"name": TASK_LIST, "arguments": arguments})
                    )
                    .await["error"]["code"],
                    -32602
                );
            }
            assert!(call("tools/call", json!({"name": TASK_LIST})).await["result"]["content"][0]["text"].as_str().unwrap().contains("tasks"));
            assert!(call("tools/call", json!({"name": TASK_RESULT, "arguments": {"task_id": "task:assigned", "body": "done"}})).await["result"]["content"][0]["text"].as_str().unwrap().contains("report:written"));
        }
        assert_eq!(calls, 2);
    }

    #[tokio::test]
    async fn a_revoked_launch_receives_no_buffered_response() {
        let (client, server) = tokio::io::duplex(4096);
        let (input, output) = tokio::io::split(server);
        let (live, receiver) = watch::channel(true);
        let started = Notify::new();
        let ready = Notify::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let request = async {
            let mut client = BufReader::new(client);
            client
                .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#)
                .await
                .unwrap();
            client.write_all(b"\n").await.unwrap();
            let mut line = String::new();
            client.read_line(&mut line).await.unwrap();
            assert!(line.contains("protocolVersion"));
            client.write_all(br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"task_list"}}"#).await.unwrap();
            client.write_all(b"\n").await.unwrap();
            tokio::time::timeout_at(deadline, started.notified())
                .await
                .expect("timed out waiting for the MCP request to start");
            ready.notify_one();
            live.send(false).unwrap();
            line.clear();
            assert_eq!(client.read_line(&mut line).await.unwrap(), 0);
        };
        let (server, ()) = tokio::join!(
            serve(input, output, receiver, async |_| {
                started.notify_one();
                tokio::time::timeout_at(deadline, ready.notified())
                    .await
                    .expect("timed out waiting to release the buffered MCP response");
                Ok(Reply::Tasks {
                    tasks: Vec::new(),
                    next_cursor: None,
                })
            }),
            request,
        );
        server.unwrap();
    }
}
