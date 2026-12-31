pub(super) mod confined;
pub mod ordinary;

pub mod real;

use std::{
    env,
    ffi::OsString,
    io,
    path::PathBuf,
    process::Stdio,
    sync::Arc,
};

use futures_util::{SinkExt as _, StreamExt as _};
use process_wrap::tokio::{CommandWrap, ProcessSession};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    process::Command,
    sync::{Mutex, OnceCell, watch},
    task::JoinSet,
};
use tokio_tungstenite::{
    accept_async, client_async,
    tungstenite::{Error as WebSocketError, Message},
};

use crate::peer::{discards_input, invalid, record_input, record_provider_socket, variable};

use super::{InputGate, PeerResult, Provider, QueueReply, holds_input, write_turn_signal};

pub(super) const PROVIDER: Provider = Provider {
    id: "codex",
    name: "Codex",
    first_task_route: Some(|event, delivery| {
        event["event"] == "codex_dedicated_input" && event["delivery_id"] == delivery
    }),
    substitute: "codex",
    fixture_only: false,
    tool_approval: false,
    reads_notices: false,
    hosted_substitute_resumes: true,
    launch: |world, name, environment, terminal, session| {
        Box::pin(start(world, name, environment, terminal, session))
    },
    real: Some(ordinary::launch),
    real_executable_override: "AZAMI_TEST_CODEX",
    install: "Install Codex from https://developers.openai.com/codex/cli and put its CLI on PATH.",
    stage_real: Some(ordinary::stage_codex),
    host: |world, directory, direct, setup| {
        Box::pin(ordinary::prepare_host(world, directory, direct, setup))
    },
    real_unprompted: ordinary::launch,
    reset_substitute: None,
    reset_real: None,
    reset_real_while_held: |member| Box::pin(ordinary::reset_conversation(member)),
    queue_hold_prompt: Some(("/compact", real::COMPACT_PROMPT)),
    peer,
    held_launch: Some(|world, name, prefix, reply, launcher| {
        Box::pin(async move {
            let turn = InputGate::new(world, name, reply)?;
            let mut environment = turn.environment(prefix)?;
            if matches!(reply, QueueReply::Send | QueueReply::Drop) {
                environment.push(("AZAMI_E2E_ACTIVE_TURN", "1"));
            }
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
    held_message_stage: Some("awaiting_confirmation"),
    input_body: |input| input,
};

fn peer(args: &[OsString]) -> Option<PeerResult<'_>> {
    match args.first()?.to_str()? {
        "app-server" if args.get(1).is_some_and(|arg| arg == "--stdio") => {
            Some(Box::pin(relay_ordinary_input()))
        }
        "--no-daemon" => Some(Box::pin(ordinary_window())),
        "app-server" => Some(Box::pin(async {
            let address = args
                .get(2)
                .and_then(|value| value.to_str())
                .ok_or_else(invalid)?;
            eprintln!("{SERVER_DIAGNOSTIC}");
            serve(address).await
        })),
        "--remote" => Some(Box::pin(async {
            if env::var_os(FRESH).is_some() {
                let path = args.get(1).and_then(|value| value.to_str())
                    .and_then(|address| address.strip_prefix("unix://")).ok_or_else(invalid)?;
                let mut socket = connect_client(path).await?;
                peer_request(&mut socket, json!({"id":1,"method":"initialize"})).await?;
                peer_request(&mut socket, json!({"id":2,"method":"thread/start"})).await?;
                return crate::peer::cli_control_with(configure_child_process, async |_| Err(invalid())).await;
            }
            crate::peer::cli_control_with(configure_child_process, async |_| Err(invalid())).await
        })),
        "queue" => Some(Box::pin(async {
            println!("Usage: codex queue [OPTIONS] --thread <THREAD> --message <TEXT>");
            Ok(())
        })),
        _ => None,
    }
}

/// Codex opened without a dedicated App Server. Its conversation starts with
/// the first input, and later input arrives through `codex app-server --stdio`.
async fn ordinary_window() -> io::Result<()> {
    let thread = env::var("AZAMI_E2E_THREAD").map_err(io::Error::other)?;
    let path = ordinary_socket(&thread)?;
    let path = path.to_str().ok_or_else(invalid)?;
    let address = format!("unix://{path}");
    let window = async {
        let mut socket = connect_client(path).await?;
        peer_request(&mut socket, json!({"id":1,"method":"initialize"})).await?;
        crate::peer::cli_control_with(configure_child_process, async |event| {
            if event != "first-input" {
                return Err(invalid());
            }
            peer_request(&mut socket, json!({"id":2,"method":"thread/start"})).await?;
            peer_request(&mut socket, json!({
                "id":3, "method":"turn/start",
                "params":{
                    "threadId":thread, "clientUserMessageId":"picker-first-input",
                    "input":[{"type":"text","text":"Begin the first conversation."}]
                }
            })).await?;
            Ok(json!({"accepted":true}))
        }).await
    };
    tokio::select! {
        // The first poll binds the socket before the window connects to it.
        biased;
        result = serve(&address) => result,
        result = window => result,
    }
}

/// Carry the Worker's requests to the window that owns the thread. The real
/// command reaches that window through the shared Codex store.
async fn relay_ordinary_input() -> io::Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    let mut window = None;
    while let Some(line) = lines.next_line().await? {
        let request: Value = serde_json::from_str(&line)?;
        let reply = match request["method"].as_str().ok_or_else(invalid)? {
            "initialized" => continue,
            "initialize" => json!({"id":request["id"],"result":{}}).to_string(),
            _ => {
                if window.is_none() {
                    let thread = request["params"]["threadId"].as_str().ok_or_else(invalid)?;
                    let path = ordinary_socket(thread)?;
                    window = Some(connect_client(path.to_str().ok_or_else(invalid)?).await?);
                }
                let socket = window.as_mut().expect("connected Codex window");
                socket.send(Message::Text(line.into())).await.map_err(io::Error::other)?;
                let reply = socket.next().await.ok_or_else(invalid)?.map_err(io::Error::other)?;
                reply.into_text().map_err(io::Error::other)?.to_string()
            }
        };
        output.write_all(format!("{reply}\n").as_bytes()).await?;
        output.flush().await?;
    }
    Ok(())
}

fn ordinary_socket(thread: &str) -> io::Result<PathBuf> {
    Ok(variable("HOME")?.join(format!("{thread}.sock")))
}

async fn connect_client(
    path: &str,
) -> io::Result<tokio_tungstenite::WebSocketStream<UnixStream>> {
    let stream = UnixStream::connect(path).await?;
    let (socket, _) = client_async("ws://localhost", stream).await.map_err(io::Error::other)?;
    Ok(socket)
}

async fn peer_request(
    socket: &mut tokio_tungstenite::WebSocketStream<UnixStream>,
    request: Value,
) -> io::Result<()> {
    socket.send(Message::Text(request.to_string().into())).await.map_err(io::Error::other)?;
    loop {
        let reply = socket.next().await.ok_or_else(invalid)?.map_err(io::Error::other)?;
        let reply: Value = serde_json::from_str(reply.to_text().map_err(io::Error::other)?)?;
        if reply["method"] == "thread/started" {
            continue;
        }
        if reply["id"] == request["id"] && reply.get("result").is_some() {
            return Ok(());
        }
        return Err(io::Error::other(format!("Codex fixture request {} received {reply}", request["method"])));
    }
}

fn configure_child_process(command: &mut Command) {
    // Codex starts tools and hooks in their own process groups.
    command.process_group(0);
    if let Some(thread) = env::var_os("AZAMI_E2E_THREAD") {
        command.env("CODEX_THREAD_ID", thread);
    }
}

fn begin_turn(turns: &mut Vec<Value>) {
    let id = turns.len().to_string();
    turns.push(json!({"id": id, "status": "inProgress", "items": []}));
}

fn active_turn_index(turns: &[Value]) -> Option<usize> {
    turns.iter().rposition(|turn| turn["status"] == "inProgress")
}

pub(crate) const QUEUED_REASON: &str = "codex_queued";

const FRESH: &str = "AZAMI_E2E_FRESH_CODEX";
const ORDINARY: &str = "AZAMI_E2E_ORDINARY_CODEX";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HostedCodexStart {
    New,
    /// Open Codex without Azami's launcher and wait for its first input.
    FirstInput,
    #[default]
    Resume,
}

impl HostedCodexStart {
    pub(super) fn environment(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::New => &[(FRESH, "1")],
            Self::FirstInput => &[(FRESH, "1"), (ORDINARY, "1")],
            Self::Resume => &[],
        }
    }
}
pub(crate) const STARTUP_THREADS: &str = "AZAMI_E2E_CODEX_STARTUP_THREADS";
const SERVER_DIAGNOSTIC: &str = "Azami E2E Codex App Server stderr";
const HELD_STEER: &str = "AZAMI_E2E_HELD_STEER";

pub(crate) async fn start_with_held_steer(
    world: &World,
    name: &str,
    body: &str,
) -> Result<(Member, impl super::HeldTurn)> {
    let gate = InputGate::new(world, name, QueueReply::Send)?;
    let mut environment = gate.environment(body)?;
    environment.extend([("AZAMI_E2E_ACTIVE_TURN", "1"), (HELD_STEER, "1")]);
    let member = PROVIDER.start_with(world, name, &environment).await?;
    Ok((member, gate))
}

#[derive(Clone, Copy)]
enum QueueReplies {
    Normal,
    DropOnce,
    HideAcknowledged,
    HideAndDrop,
    HideAfterDrop,
}

struct ThreadInventory {
    path: PathBuf,
    loaded: watch::Sender<bool>,
}

pub(crate) async fn serve(address: &str) -> io::Result<()> {
    let session = env::var("AZAMI_E2E_THREAD").map_err(io::Error::other)?;
    let busy = env::var_os("AZAMI_E2E_ACTIVE_TURN").is_some();
    let held_steer = env::var_os(HELD_STEER).is_some();
    let path = address.strip_prefix("unix://").ok_or_else(invalid)?;
    // The launcher starts the TUI as soon as the socket path exists.
    record_provider_socket(std::path::Path::new(path))?;
    let listener = UnixListener::bind(path)?;
    let inventory = variable("AZAMI_E2E_TRANSCRIPT")?.with_file_name("loaded-threads.json");
    if let Ok(count) = env::var(STARTUP_THREADS) {
        let threads = match count.as_str() {
            "0" => Vec::new(),
            "2" => vec![session.clone(), uuid::Uuid::new_v4().to_string()],
            _ => return Err(invalid()),
        };
        std::fs::write(&inventory, serde_json::to_vec(&threads)?)?;
    }
    let inventory = Arc::new(ThreadInventory {
        path: inventory,
        loaded: watch::Sender::new(env::var_os(FRESH).is_none()),
    });
    let first_input = Arc::new(OnceCell::new());
    let turns = Arc::new(Mutex::new(Vec::new()));
    let held = Arc::new(Mutex::new(Some(Vec::new())));
    let transcript = variable("AZAMI_E2E_TRANSCRIPT")?;
    let release = UnixListener::bind(transcript.with_file_name("turn.sock"))?;
    if busy {
        let mut turns = turns.lock().await;
        begin_turn(&mut turns);
    }
    let replies = Arc::new(Mutex::new(if env::var_os("AZAMI_E2E_HIDDEN_PICKUP").is_some() {
        QueueReplies::HideAcknowledged
    } else if env::var_os("AZAMI_E2E_DROP_QUEUE_REPLY").is_some() {
        QueueReplies::DropOnce
    } else {
        QueueReplies::Normal
    }));
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = result?;
                clients.spawn(respond(stream, session.clone(), inventory.clone(), turns.clone(), held.clone(), replies.clone(), first_input.clone()));
            },
            gate = release.accept() => {
                let (mut reply, _) = gate?;
                let mut request = String::new();
                BufReader::new(&mut reply).read_line(&mut request).await?;
                if request == "begin\n" {
                    let mut turns = turns.lock().await;
                    if active_turn_index(&turns).is_some() {
                        return Err(invalid());
                    }
                    begin_turn(&mut turns);
                    drop(turns);
                    *held.lock().await = Some(Vec::new());
                    write_turn_signal(reply, "begun", &[]).await?;
                    continue;
                }
                if request != "release\n" {
                    return Err(invalid());
                }
                let queue = held.lock().await.take().ok_or_else(invalid)?;
                if queue.is_empty() {
                    return Err(io::Error::other("No accepted Message held behind this turn"));
                }
                let mut mode = replies.lock().await;
                if matches!(*mode, QueueReplies::HideAcknowledged) {
                    *mode = QueueReplies::HideAndDrop;
                }
                drop(mode);
                let session = session.clone();
                let turns = turns.clone();
                let first_input = first_input.clone();
                // Receipt validation can connect back to the same app-server.
                clients.spawn(async move {
                    let (steered, queued): (Vec<_>, Vec<_>) = queue.iter()
                        .partition(|input| !held_steer && input.get("expectedTurnId").is_some());
                    for params in steered {
                        let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                        {
                            let mut turns = turns.lock().await;
                            let index = active_turn_index(&turns)
                                .filter(|&index| turns[index]["id"] == params["expectedTurnId"])
                                .ok_or_else(invalid)?;
                            turns[index]["items"].as_array_mut().ok_or_else(invalid)?.push(json!({
                                "type":"userMessage", "clientId":params["clientUserMessageId"], "content":params["input"],
                            }));
                        }
                        record_input(body).await?;
                        submit_receipt(&session, body, &first_input).await?;
                    }
                    {
                        let mut turns = turns.lock().await;
                        if let Some(index) = active_turn_index(&turns) {
                            turns[index]["status"] = json!("completed");
                        }
                    }
                    for params in queued {
                        let thread = params["threadId"].as_str().unwrap_or(&session);
                        if held_steer {
                            let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                            submit_receipt(thread, body, &first_input).await?;
                        } else {
                            start_queued_input(thread, &turns, params, &first_input).await?;
                        }
                    }
                    let inputs: Vec<_> = queue
                        .iter()
                        .filter_map(|params| params["input"][0]["text"].as_str())
                        .collect();
                    write_turn_signal(reply, "released", &inputs).await
                });
            },
            Some(result) = clients.join_next() => {
                client_result(result.map_err(io::Error::other)?)?;
            },
        }
    }
}

fn client_result(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| {
        match error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<WebSocketError>())
        {
            Some(WebSocketError::ConnectionClosed) => Ok(()),
            Some(WebSocketError::Io(cause))
                if matches!(
                    cause.kind(),
                    io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                ) =>
            {
                Ok(())
            }
            _ => Err(error),
        }
    })
}

#[cfg(test)]
#[tokio::test]
async fn a_closed_observer_does_not_fail_the_app_server() {
    let (client, server) = UnixStream::pair().unwrap();
    let (client, server) =
        tokio::join!(client_async("ws://localhost", client), accept_async(server));
    let (client, _) = client.unwrap();
    let mut server = server.unwrap();
    drop(client);

    let result = server
        .send(Message::Text(
            json!({"id":1,"result":{}}).to_string().into(),
        ))
        .await
        .map_err(io::Error::other);
    assert!(result.is_err(), "the observer closed before its response");
    client_result(result).expect("an observer disconnect must leave other connections open");
    assert!(client_result(Err(io::Error::other("unexpected method"))).is_err());
}

async fn respond(
    stream: UnixStream,
    session: String,
    inventory: Arc<ThreadInventory>,
    turns: Arc<Mutex<Vec<Value>>>,
    held: Arc<Mutex<Option<Vec<Value>>>>,
    replies: Arc<Mutex<QueueReplies>>,
    first_input: Arc<OnceCell<()>>,
) -> io::Result<()> {
    let Ok(mut socket) = accept_async(stream).await else {
        return Ok(());
    };
    let mut queued = None;
    let mut loaded = inventory.loaded.subscribe();
    let mut initialized = false;
    let held_steer = env::var_os(HELD_STEER).is_some();
    loop {
        let text = tokio::select! {
            incoming = socket.next() => {
                let Some(Ok(Message::Text(text))) = incoming else { break };
                text
            }
            Ok(()) = loaded.changed(), if initialized => {
                if *loaded.borrow_and_update() {
                    socket.send(Message::Text(json!({
                        "method": "thread/started",
                        "params": {"thread": {"id": session}},
                    }).to_string().into())).await.map_err(io::Error::other)?;
                }
                continue;
            }
        };
        let request: Value = serde_json::from_str(&text)?;
        let params = &request["params"];
        let threads: Vec<String> = match std::fs::read(&inventory.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if *inventory.loaded.borrow() { vec![session.clone()] } else { Vec::new() }
            }
            Err(error) => return Err(error),
        };
        if params.get("threadId").is_some_and(|id| !threads.iter().any(|thread| id == thread)) {
            socket.send(Message::Text(json!({
                "id": request["id"], "error": {"code": -32602, "message": "thread not found"}
            }).to_string().into())).await.map_err(io::Error::other)?;
            continue;
        }
        let accepted = queued.take();
        let active_turn = {
            let turns = turns.lock().await;
            active_turn_index(&turns).map(|index| turns[index]["id"].clone())
        };
        let busy = active_turn.is_some();
        let method = request["method"].as_str().ok_or_else(invalid)?;
        let mode = *replies.lock().await;
        let hiding_input = matches!(mode, QueueReplies::HideAcknowledged | QueueReplies::HideAndDrop | QueueReplies::HideAfterDrop)
            && matches!(method, "thread/read" | "thread/turns/list" | "thread/queue/list")
            && held.lock().await.as_ref().is_some_and(|queue| queue.iter().any(|input| input.get("expectedTurnId").is_none()));
        let mut record_after_reply = None;
        let result = match method {
            "initialized" => continue,
            "initialize" => {
                initialized = true;
                json!({})
            }
            "thread/start" => {
                inventory.loaded.send_if_modified(|loaded| !std::mem::replace(loaded, true));
                json!({"thread":{"id":session}})
            }
            "turn/start" if env::var_os(ORDINARY).is_some() => {
                let thread = params["threadId"].as_str().ok_or_else(invalid)?;
                run_first_input_hook(&first_input, thread).await?;
                add_turn(&turns, params).await?;
                json!({})
            }
            "thread/loaded/list" => json!({"data":threads}),
            "thread/read" => {
                let turns = turns.lock().await;
                // During pickup the status can already be idle while only the
                // compacted summary is readable. Let the lost-reply case be
                // observed active until the harness ends the compaction.
                let observed_idle = hiding_input
                    && (matches!(mode, QueueReplies::HideAcknowledged)
                        || variable("AZAMI_E2E_TRANSCRIPT")?.with_file_name("compaction-finished").try_exists()?);
                let status = if busy && !observed_idle { "active" } else { "idle" };
                json!({"thread":{"id":params["threadId"],"status":{"type":status},"turns": &*turns}})
            }
            "thread/turns/list" if hiding_input => {
                json!({"data":[{"id":active_turn.as_ref().ok_or_else(invalid)?,"status":"inProgress","itemsView":"summary","items":[]}]})
            }
            "thread/turns/list" if held_steer => {
                let mut turns = turns.lock().await;
                if turns[0]["status"] == "inProgress"
                    && variable("AZAMI_E2E_TRANSCRIPT")?.with_file_name("compaction-finished").try_exists()?
                {
                    turns[0]["status"] = json!("completed");
                }
                // The first history reply is empty. Only the next read can see
                // the input, and the original Receipt is still held separately.
                if params["itemsView"] == "summary" && turns.len() == 1 && turns[0]["status"] == "completed" {
                    record_after_reply = held.lock().await.as_ref().and_then(|queue| queue.first().cloned());
                }
                json!({"data": turns.iter().rev().collect::<Vec<_>>()})
            }
            "thread/queue/list" if held_steer => json!({"data":[]}),
            "thread/turns/list" => {
                let turns = turns.lock().await;
                json!({"data": turns.iter().rev().collect::<Vec<_>>()})
            }
            "thread/queue/list" if hiding_input => json!({"data":[]}),
            "thread/queue/list" => {
                json!({"data": held.lock().await.as_deref().unwrap_or_default().iter()
                    .filter(|input| input.get("expectedTurnId").is_none()).collect::<Vec<_>>()})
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
                        let mut next = replies.lock().await;
                        let drop_reply = matches!(*next, QueueReplies::DropOnce | QueueReplies::HideAndDrop);
                        if drop_reply {
                            *next = if matches!(*next, QueueReplies::DropOnce) {
                                QueueReplies::Normal
                            } else {
                                QueueReplies::HideAfterDrop
                            };
                        }
                        drop(next);
                        if drop_reply {
                            drop(socket);
                            return write_turn_signal(signal, QueueReply::Drop.signal(), &[body]).await;
                        }
                        socket.send(Message::Text(json!({"id":request["id"],"result":{}}).to_string().into()))
                            .await.map_err(io::Error::other)?;
                        write_turn_signal(signal, QueueReply::Send.signal(), &[body]).await?;
                        continue;
                    }
                } else if (!busy || (gate.is_none() && matches)) && !discards_input(body) {
                    queued = Some(params.clone());
                }
                json!({})
            }
            "turn/steer" if held_steer && busy && params["input"][0]["text"].as_str().is_some_and(holds_input) => {
                let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                held.lock().await.as_mut().ok_or_else(invalid)?.push(params.clone());
                let signal = UnixStream::connect(variable("AZAMI_E2E_QUEUED_SIGNAL")?).await?;
                write_turn_signal(signal, QueueReply::Send.signal(), &[body]).await?;
                json!({"turnId": active_turn})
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
            "turn/steer" if active_turn.as_ref() == Some(&params["expectedTurnId"]) => {
                let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                if !discards_input(body) {
                    held.lock().await.as_mut().ok_or_else(invalid)?.push(params.clone());
                    let signal = UnixStream::connect(variable("AZAMI_E2E_QUEUED_SIGNAL")?).await?;
                    write_turn_signal(signal, QueueReply::Send.signal(), &[body]).await?;
                }
                json!({"turnId": active_turn})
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
        if let Some(params) = record_after_reply {
            add_turn(&turns, &params).await?;
        }
        if let Some(params) = accepted {
            start_queued_input(params["threadId"].as_str().unwrap_or(&session), &turns, &params, &first_input).await?;
        }
    }
    if let Some(params) = queued {
        start_queued_input(params["threadId"].as_str().unwrap_or(&session), &turns, &params, &first_input).await?;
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
    submit_receipt(session, body, first_input).await?;
    add_turn(turns, params).await
}

async fn submit_receipt(session: &str, body: &str, first_input: &OnceCell<()>) -> io::Result<()> {
    run_first_input_hook(first_input, session).await?;
    // Codex starts a shell in a new session before running the prompt hook.
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", r#""$1" hook-receipt; exit $?"#, "codex-receipt"])
        .arg(variable("AZAMI_E2E_BINARY")?)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true);
    let mut hook = CommandWrap::from(command).wrap(ProcessSession).spawn()?;
    hook.stdin()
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
    Ok(())
}

async fn add_turn(turns: &Mutex<Vec<Value>>, params: &Value) -> io::Result<()> {
    let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
    {
        let mut turns = turns.lock().await;
        record_completed_turn(&mut turns, params);
    }
    record_input(body).await
}

fn record_completed_turn(turns: &mut Vec<Value>, params: &Value) {
    let id = turns.len().to_string();
    // The earlier idle pickup can finish its receipt after a newer turn begins.
    let index = active_turn_index(turns).unwrap_or(turns.len());
    turns.insert(index, json!({"id":id,"status":"completed","items":[{
        "type":"userMessage","clientId":params["clientUserMessageId"],"content":params["input"]
    }]}));
}

#[cfg(test)]
#[test]
fn delayed_idle_input_keeps_the_active_turn_latest() {
    let mut turns = Vec::new();
    begin_turn(&mut turns);
    let params = json!({"clientUserMessageId":"older","input":[{"text":"Earlier input"}]});
    record_completed_turn(&mut turns, &params);

    assert_eq!(turns.len(), 2);
    assert_eq!(turns.last().unwrap()["id"], "0");
    assert_eq!(turns.last().unwrap()["status"], "inProgress");
    assert_eq!(turns[0]["items"][0]["clientId"], "older");
}

use crate::{Member, Result, World, world::LaunchTerminal};

pub(super) async fn start(
    world: &World,
    name: &str,
    environment: &[(&str, &str)],
    terminal: Option<LaunchTerminal<'_>>,
    requested_session: Option<&str>,
) -> Result<Member> {
    start_with_selection(world, name, environment, terminal, requested_session, None).await
}

pub(super) async fn start_selected(
    world: &World,
    name: &str,
    team: &str,
    member: Option<&str>,
) -> Result<Member> {
    start_with_selection(world, name, &[], None, None, Some((team, member))).await
}

async fn start_with_selection(
    world: &World,
    name: &str,
    environment: &[(&str, &str)],
    terminal: Option<LaunchTerminal<'_>>,
    requested_session: Option<&str>,
    selection: Option<(&str, Option<&str>)>,
) -> Result<Member> {
    let session = requested_session
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut environment = environment.to_vec();
    environment.push(("AZAMI_E2E_THREAD", session.as_str()));
    let mut managed = vec!["agent", "create", "codex"];
    if let Some((team, member)) = selection {
        managed.extend(["--team", team]);
        if let Some(member) = member {
            managed.extend(["--member", member]);
        }
    }
    let resume = ["agent", "create", "codex", "--", "resume", &session];
    let hosted = matches!(terminal, Some(LaunchTerminal::External(_)));
    let new_conversation = environment.contains(&(FRESH, "1"));
    let fresh = requested_session.is_none() && (terminal.is_none() || new_conversation);
    let arguments = if fresh {
        if !new_conversation {
            environment.push((FRESH, "1"));
        }
        managed.as_slice()
    } else {
        resume.as_slice()
    };
    world.codex_root()?;
    let (program, arguments) = if environment.contains(&(ORDINARY, "1")) {
        ("bin/codex", ["--no-daemon"].as_slice())
    } else {
        ("bin/azami", arguments)
    };
    let member = world
        .member_in_terminal(
            name,
            &world.root().join(program),
            arguments,
            &environment,
            terminal,
        )
        .await?;
    if fresh && !hosted {
        let window = world.root().join(name);
        let marker: (u32, std::path::PathBuf) =
            serde_json::from_slice(&std::fs::read(window.join("provider-socket"))?)?;
        if !environment.iter().any(|(key, _)| *key == STARTUP_THREADS) {
        let registration = marker.1.with_file_name("launch.json");
        tokio::time::timeout_at(world.deadline.at().min(tokio::time::Instant::now() + std::time::Duration::from_secs(8)), async {
            loop {
                match std::fs::read(&registration) {
                    Ok(record) if serde_json::from_slice::<Value>(&record)
                        .is_ok_and(|launch| launch["server"].as_u64() == Some(u64::from(marker.0))) => return Ok(()),
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await.map_err(|_| io::Error::other("fresh Codex conversation was not registered"))??;
        }
        let diagnostics = std::fs::read_to_string(marker.1.with_file_name("app-server.stderr.log"))?;
        if !diagnostics.contains(SERVER_DIAGNOSTIC)
            || std::fs::read_to_string(window.join("stderr.log"))?.contains(SERVER_DIAGNOSTIC)
            || std::fs::read_to_string(window.join("stdout.log"))?.contains(SERVER_DIAGNOSTIC)
        {
            return Err(io::Error::other("App Server diagnostics were not kept out of the terminal").into());
        }
        println!("App Server stderr stayed in the private log");
    }
    Ok(member.with_identity("codex", session))
}

async fn run_first_input_hook(first_input: &OnceCell<()>, session: &str) -> io::Result<()> {
    first_input
        .get_or_try_init(|| async {
            let Some(hook) = env::var_os("AZAMI_E2E_CODEX_FIRST_INPUT_HOOK") else {
                return Ok(());
            };
            let mut command = Command::new("/bin/sh");
            configure_child_process(&mut command);
            let status = command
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
