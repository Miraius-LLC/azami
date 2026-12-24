pub(super) mod confined;
pub mod ordinary;

pub mod real;

use std::{
    env,
    ffi::OsString,
    io,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::{
    io::AsyncWriteExt as _,
    net::{UnixListener, UnixStream},
    process::Command,
    sync::{Mutex, OnceCell},
    task::JoinSet,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

use crate::peer::{discards_input, invalid, record_input, record_provider_socket, variable};

use super::{InputGate, PeerResult, Provider, QueueReply, holds_input, write_turn_signal};

pub(super) const PROVIDER: Provider = Provider {
    id: "codex",
    name: "Codex",
    substitute: "codex",
    launch: |world, name, environment, terminal, session| {
        Box::pin(start(world, name, environment, terminal, session))
    },
    real: Some(ordinary::launch),
    real_executable_override: "AZAMI_TEST_CODEX",
    install: "Install Codex from https://developers.openai.com/codex/cli and put its CLI on PATH.",
    stage_real: Some(ordinary::stage_codex),
    host: |world, directory, direct| Box::pin(ordinary::prepare_host(world, directory, direct)),
    real_unprompted: ordinary::launch,
    reset_substitute: None,
    reset_real: None,
    peer,
    task_prompt: Some(crate::codex_task_prompt),
    held_launch: Some(|world, name, prefix, reply, launcher| {
        Box::pin(async move {
            let turn = InputGate::new(world, name, reply)?;
            let mut environment = turn.environment(prefix)?;
            environment.push(("AZAMI_E2E_ACTIVE_TURN", "1"));
            let member = match launcher {
                Some(launcher) => {
                    let launch = |command| launcher(command);
                    PROVIDER
                        .start_in_with(world, name, &launch, &environment)
                        .await?
                }
                None => PROVIDER.start_with(world, name, &environment).await?,
            };
            Ok((member, Box::new(turn) as Box<dyn super::HeldTurn>))
        })
    }),
    held_input_launch: None,
    receipt_gate: None,
    input_body: |input| input,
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

const ACTIVE_TURN: &str = "fixture-active-turn";

pub(crate) async fn serve(address: &str) -> io::Result<()> {
    let session = env::var("AZAMI_E2E_THREAD").map_err(io::Error::other)?;
    let busy = env::var_os("AZAMI_E2E_ACTIVE_TURN").is_some();
    let path = address.strip_prefix("unix://").ok_or_else(invalid)?;
    let listener = UnixListener::bind(path)?;
    record_provider_socket(std::path::Path::new(path))?;
    let first_input = Arc::new(OnceCell::new());
    let turns = Arc::new(Mutex::new(Vec::new()));
    let held = Arc::new(Mutex::new(Some(Vec::new())));
    let release =
        UnixListener::bind(variable("AZAMI_E2E_TRANSCRIPT")?.with_file_name("turn.sock"))?;
    if busy {
        turns.lock().await.push(json!({
            "id": ACTIVE_TURN, "status": "inProgress", "items": [],
        }));
    }
    let drop_queue_reply = Arc::new(AtomicBool::new(
        env::var_os("AZAMI_E2E_DROP_QUEUE_REPLY").is_some(),
    ));
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = result?;
                clients.spawn(respond(stream, session.clone(), turns.clone(), held.clone(), drop_queue_reply.clone(), first_input.clone()));
            },
            gate = release.accept() => {
                let (reply, _) = gate?;
                let mut gate = held.clone().lock_owned().await;
                let queue = gate.take().ok_or_else(invalid)?;
                if queue.is_empty() {
                    return Err(io::Error::other("No accepted Message held behind this turn"));
                }
                turns.lock().await[0]["status"] = json!("completed");
                let session = session.clone();
                let turns = turns.clone();
                let first_input = first_input.clone();
                // Receipt validation can connect back to the same app-server.
                clients.spawn(async move {
                    for params in &queue {
                        start_queued_input(&session, &turns, params, &first_input).await?;
                    }
                    let inputs: Vec<_> = queue
                        .iter()
                        .filter_map(|params| params["input"][0]["text"].as_str())
                        .collect();
                    drop(gate);
                    write_turn_signal(reply, "released", &inputs).await
                });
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
    held: Arc<Mutex<Option<Vec<Value>>>>,
    drop_queue_reply: Arc<AtomicBool>,
    first_input: Arc<OnceCell<()>>,
) -> io::Result<()> {
    let Ok(mut socket) = accept_async(stream).await else {
        return Ok(());
    };
    let mut queued = None;
    while let Some(Ok(Message::Text(text))) = socket.next().await {
        let request: Value = serde_json::from_str(&text)?;
        let params = &request["params"];
        if params.get("threadId").is_some_and(|id| id != &session) {
            socket.send(Message::Text(json!({
                "id": request["id"], "error": {"code": -32602, "message": "thread not found"}
            }).to_string().into())).await.map_err(io::Error::other)?;
            continue;
        }
        let accepted = queued.take();
        let busy = turns
            .lock()
            .await
            .iter()
            .any(|turn| turn["status"] == "inProgress");
        let result = match request["method"].as_str().ok_or_else(invalid)? {
            "initialized" => continue,
            "initialize" => json!({}),
            "thread/loaded/list" => json!({"data":[session]}),
            "thread/read" => {
                let turns = turns.lock().await;
                let status = if busy { "active" } else { "idle" };
                json!({"thread":{"id":session,"status":{"type":status},"turns": &*turns}})
            }
            "thread/turns/list" => {
                let turns = turns.lock().await;
                json!({"data": turns.iter().rev().collect::<Vec<_>>()})
            }
            "thread/queue/list" => {
                json!({"data": held.lock().await.as_deref().unwrap_or_default()})
            }
            // A queued item has not entered the conversation while this turn is held.
            "thread/queue/add" => {
                let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                let matches = holds_input(body);
                let mut gate = held.lock().await;
                if let Some(queue) = gate.as_mut()
                    && matches
                {
                    if !discards_input(body) {
                        queue.push(params.clone());
                        drop(gate);
                        let signal =
                            UnixStream::connect(variable("AZAMI_E2E_QUEUED_SIGNAL")?).await?;
                        if drop_queue_reply.swap(false, Ordering::Relaxed) {
                            drop(socket);
                            return write_turn_signal(signal, QueueReply::Drop.signal(), &[body])
                                .await;
                        }
                        write_turn_signal(signal, QueueReply::Send.signal(), &[body]).await?;
                    }
                } else if (!busy || (gate.is_none() && matches)) && !discards_input(body) {
                    queued = Some(params.clone());
                }
                json!({})
            }
            "turn/steer"
                if params["input"][0]["text"].as_str().is_some_and(holds_input)
                    && held.lock().await.is_some() =>
            {
                socket.send(Message::Text(json!({
                    "id": request["id"],
                    "error": {
                        "code": -32600,
                        "message": "active turn cannot be steered",
                        "data": {"codexErrorInfo": {"activeTurnNotSteerable": {"turnKind": "compact"}}}
                    }
                }).to_string().into())).await.map_err(io::Error::other)?;
                continue;
            }
            "turn/steer" if busy && params["expectedTurnId"] == ACTIVE_TURN => {
                let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                if !discards_input(body) {
                    run_first_input_hook(&first_input, &session).await?;
                    turns.lock().await[0]["items"]
                        .as_array_mut()
                        .ok_or_else(invalid)?
                        .push(json!({
                            "type": "userMessage",
                            "clientId": params["clientUserMessageId"],
                            "content": params["input"],
                        }));
                    record_input(body).await?;
                }
                json!({"turnId": ACTIVE_TURN})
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
        if let Some(params) = accepted {
            start_queued_input(&session, &turns, &params, &first_input).await?;
        }
    }
    if let Some(params) = queued {
        start_queued_input(&session, &turns, &params, &first_input).await?;
    }
    Ok(())
}

/// The real idle queue can acknowledge and answer the immediate history read
/// before starting the prompt. Let the client observe that order without a timer.
async fn start_queued_input(
    session: &str,
    turns: &Mutex<Vec<Value>>,
    params: &Value,
    first_input: &OnceCell<()>,
) -> io::Result<()> {
    let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
    run_first_input_hook(first_input, session).await?;
    let mut hook = Command::new(variable("AZAMI_E2E_BINARY")?)
        .arg("hook-receipt")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    hook.stdin
        .take()
        .ok_or_else(invalid)?
        .write_all(
            json!({"hook_event_name":"UserPromptSubmit","session_id":session,"prompt":body})
                .to_string()
                .as_bytes(),
        )
        .await?;
    if !hook.wait().await?.success() {
        return Err(io::Error::other("Codex receipt hook failed"));
    }
    add_turn(turns, params).await
}

async fn add_turn(turns: &Mutex<Vec<Value>>, params: &Value) -> io::Result<()> {
    let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
    {
        let mut turns = turns.lock().await;
        let id = turns.len().to_string();
        turns.push(json!({"id":id,"status":"completed","items":[{
            "type":"userMessage","clientId":params["clientUserMessageId"],"content":params["input"]
        }]}));
    }
    record_input(body).await
}

use crate::{Member, Result, World, world::LaunchTerminal};

pub(super) async fn start(
    world: &World,
    name: &str,
    environment: &[(&str, &str)],
    terminal: Option<LaunchTerminal<'_>>,
    requested_session: Option<&str>,
) -> Result<Member> {
    let session = requested_session
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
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

async fn run_first_input_hook(first_input: &OnceCell<()>, session: &str) -> io::Result<()> {
    first_input
        .get_or_try_init(|| async {
            let Some(hook) = env::var_os("AZAMI_E2E_CODEX_FIRST_INPUT_HOOK") else {
                return Ok(());
            };
            let status = Command::new("/bin/sh")
                .arg(hook)
                .arg(session)
                .kill_on_drop(true)
                .status()
                .await?;
            if !status.success() {
                return Err(io::Error::other(format!(
                    "Codex first-input hook exited {status}"
                )));
            }
            Ok(())
        })
        .await
        .map(|_| ())
}
