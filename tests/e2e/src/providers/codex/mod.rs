pub mod ordinary;

pub mod real;

use std::{env, ffi::OsString, io, sync::Arc};

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::{
    net::{UnixListener, UnixStream},
    sync::Mutex,
    task::JoinSet,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

use crate::peer::{discards_input, invalid, record_input, record_provider_socket};

use super::{PeerResult, Provider};

pub(super) const PROVIDER: Provider = Provider {
    id: "codex",
    name: "Codex",
    substitute: "codex",
    launch: |world, name, environment, terminal| {
        Box::pin(start(world, name, environment, terminal))
    },
    real: None,
    peer,
    task_prompt: Some(|task| format!("Read your assigned Task {task} with ")),
};

fn peer(args: &[OsString]) -> Option<PeerResult<'_>> {
    match args.first()?.to_str()? {
        "app-server" => Some(Box::pin(async {
            let address = args
                .get(2)
                .and_then(|value| value.to_str())
                .ok_or_else(invalid)?;
            serve(address).await
        })),
        "--remote" => Some(Box::pin(crate::peer::cli_control())),
        "queue" => Some(Box::pin(async {
            println!("Add an item to the Codex queue");
            Ok(())
        })),
        _ => None,
    }
}

pub(crate) async fn serve(address: &str) -> io::Result<()> {
    let session = env::var("AZAMI_E2E_THREAD").map_err(io::Error::other)?;
    let path = address.strip_prefix("unix://").ok_or_else(invalid)?;
    let listener = UnixListener::bind(path)?;
    record_provider_socket(std::path::Path::new(path))?;
    let turns = Arc::new(Mutex::new(Vec::new()));
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = result?;
                clients.spawn(respond(stream, session.clone(), turns.clone()));
            },
            Some(result) = clients.join_next() => {
                result.map_err(io::Error::other)??;
            },
        }
    }
}

async fn respond(
    stream: UnixStream,
    session: String,
    turns: Arc<Mutex<Vec<Value>>>,
) -> io::Result<()> {
    let Ok(mut socket) = accept_async(stream).await else {
        return Ok(());
    };
    while let Some(Ok(Message::Text(text))) = socket.next().await {
        let request: Value = serde_json::from_str(&text)?;
        let params = &request["params"];
        if params.get("threadId").is_some_and(|id| id != &session) {
            socket.send(Message::Text(json!({
                "id": request["id"], "error": {"code": -32602, "message": "thread not found"}
            }).to_string().into())).await.map_err(io::Error::other)?;
            continue;
        }
        let result = match request["method"].as_str().ok_or_else(invalid)? {
            "initialized" => continue,
            "initialize" => json!({}),
            "thread/loaded/list" => json!({"data":[session]}),
            "thread/read" => {
                let turns = turns.lock().await;
                json!({"thread":{"id":session,"status":{"type":"idle"},"turns": &*turns}})
            }
            "thread/turns/list" => {
                let turns = turns.lock().await;
                json!({"data": turns.iter().rev().collect::<Vec<_>>()})
            }
            "thread/queue/list" => json!({"data":[]}),
            "thread/queue/add" => {
                if !discards_input() {
                    let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                    let mut turns = turns.lock().await;
                    let id = turns.len().to_string();
                    turns.push(json!({"id":id,"status":"completed","items":[{
                        "type":"userMessage","clientId":params["clientUserMessageId"],"content":params["input"]
                    }]}));
                    record_input(body).await?;
                }
                json!({})
            }
            method => {
                return Err(io::Error::other(format!(
                    "unexpected Codex method {method}"
                )));
            }
        };
        socket
            .send(Message::Text(
                json!({"id":request["id"],"result":result})
                    .to_string()
                    .into(),
            ))
            .await
            .map_err(io::Error::other)?;
    }
    Ok(())
}

use crate::{Member, Result, World, world::LaunchTerminal};

pub(super) async fn start(
    world: &World,
    name: &str,
    environment: &[(&str, &str)],
    terminal: Option<LaunchTerminal<'_>>,
) -> Result<Member> {
    let session = uuid::Uuid::new_v4().to_string();
    let mut environment = environment.to_vec();
    environment.push(("AZAMI_E2E_THREAD", session.as_str()));
    world
        .member_in_terminal(
            name,
            &world.root().join("bin/azami"),
            &["agent", "create", "codex", "--", "resume", &session],
            &environment,
            terminal,
        )
        .await
        .map(|member| member.with_identity("codex", session))
}
