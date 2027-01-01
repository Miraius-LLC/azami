//! Shared-store substitute for ordinary `codex --no-daemon` and `codex app-server --stdio`.

use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::PathBuf,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    sync::{OnceCell, watch},
};

use crate::{
    peer::{discards_input, invalid, record_input, variable},
    providers::{QueueReply, write_turn_signal},
};

use super::{FRESH, configure_child_process, run_first_input_hook, submit_receipt};

#[derive(Clone, Default, Deserialize, Serialize)]
struct HoldGate {
    prefix: Option<String>,
    turn_active: bool,
    queued_signal: Option<PathBuf>,
    drop_reply_once: bool,
}

impl HoldGate {
    fn from_environment() -> Self {
        Self {
            prefix: env::var("AZAMI_E2E_HOLD_TURN_INPUT")
                .ok()
                .filter(|prefix| !prefix.is_empty()),
            turn_active: env::var_os("AZAMI_E2E_ACTIVE_TURN").is_some(),
            queued_signal: env::var_os("AZAMI_E2E_QUEUED_SIGNAL").map(PathBuf::from),
            drop_reply_once: env::var_os("AZAMI_E2E_DROP_QUEUE_REPLY").is_some(),
        }
    }

    fn is_armed(&self) -> bool {
        self.turn_active || self.prefix.is_some()
    }

    fn matches(&self, body: &str) -> bool {
        match &self.prefix {
            Some(prefix) => body.lines().any(|line| line.starts_with(prefix)),
            None => self.turn_active,
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
struct StoredThread {
    queue: Vec<Value>,
    turns: Vec<Value>,
    #[serde(default)]
    hold: Option<HoldGate>,
}

struct StoreLock {
    directory: PathBuf,
    file: fs::File,
}

impl StoreLock {
    fn acquire() -> io::Result<Self> {
        let directory = store_directory()?;
        let file = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(directory.join("store.lock"))?;
        rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive)
            .map_err(io::Error::from)?;
        Ok(Self { directory, file })
    }

    fn thread_path(&self, thread: &str) -> PathBuf {
        self.directory.join(format!("{thread}.json"))
    }

    fn load(&self, thread: &str) -> io::Result<Option<StoredThread>> {
        if !valid_thread_id(thread) {
            return Ok(None);
        }
        match fs::read(self.thread_path(thread)) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn save(&self, thread: &str, state: &StoredThread) -> io::Result<()> {
        if !valid_thread_id(thread) {
            return Err(invalid());
        }
        let mut staged = tempfile::NamedTempFile::new_in(&self.directory)?;
        staged.write_all(&serde_json::to_vec(state)?)?;
        staged.flush()?;
        staged
            .persist(self.thread_path(thread))
            .map_err(|error| error.error)?;
        Ok(())
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        let _ = rustix::fs::flock(&self.file, rustix::fs::FlockOperation::Unlock);
    }
}

struct WindowCleanup(String);

impl Drop for WindowCleanup {
    fn drop(&mut self) {
        if let Ok(lock) = StoreLock::acquire()
            && let Ok(Some(mut stored)) = lock.load(&self.0)
            && stored.hold.take().is_some()
        {
            let _ = lock.save(&self.0, &stored);
        }
    }
}

fn store_directory() -> io::Result<PathBuf> {
    let home = match env::var_os("CODEX_HOME").filter(|path| !path.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => variable("HOME")?.join(".codex"),
    };
    let directory = home.join("e2e-store");
    fs::create_dir_all(&directory)?;
    Ok(directory)
}

fn valid_thread_id(thread: &str) -> bool {
    !thread.is_empty()
        && thread
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn completed_turn(id: usize, params: &Value) -> Value {
    json!({
        "id": id.to_string(),
        "status": "completed",
        "itemsView": "full",
        "items": [{
            "type": "userMessage",
            "clientId": params["clientUserMessageId"],
            "content": params["input"],
        }],
    })
}

fn missing_thread_reply(id: &Value, thread: &str) -> Value {
    json!({
        "id": id,
        "error": {"code": -32600, "message": format!("thread not found: {thread}")},
    })
}

fn missing_rollout_reply(id: &Value, thread: &str) -> Value {
    json!({
        "id": id,
        "error": {"code": -32600, "message": format!("no rollout found for thread {thread}")},
    })
}

async fn write_json_line(output: &mut tokio::io::Stdout, reply: &Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(reply)?;
    line.push(b'\n');
    output.write_all(&line).await?;
    output.flush().await
}

enum EnqueueAction {
    Stored,
    Held {
        signal: Option<PathBuf>,
        drop_reply: bool,
    },
}

/// Separate `codex app-server --stdio` process spawned by the Worker.
///
/// Reads and writes only the shared Codex store on disk, without connecting to
/// a window socket, so queue writes return before the window picks them up and
/// remain available when the window is closed.
pub(super) async fn serve_stdio() -> io::Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        let request: Value = serde_json::from_str(&line)?;
        let method = request["method"].as_str().ok_or_else(invalid)?;
        let id = &request["id"];
        let params = &request["params"];
        match method {
            "initialized" => continue,
            "initialize" => {
                write_json_line(&mut output, &json!({"id": id, "result": {}})).await?;
            }
            "thread/loaded/list" => {
                write_json_line(
                    &mut output,
                    &json!({"id": id, "result": {"data": [], "nextCursor": null}}),
                )
                .await?;
            }
            "turn/steer" => {
                write_json_line(
                    &mut output,
                    &json!({
                        "id": id,
                        "error": {"code": -32600, "message": "no active turn to steer"},
                    }),
                )
                .await?;
            }
            "thread/read" => {
                let thread = params["threadId"].as_str().ok_or_else(invalid)?;
                let include_turns = params["includeTurns"].as_bool().unwrap_or(false);
                let reply = {
                    let lock = StoreLock::acquire()?;
                    match lock.load(thread)? {
                        None => missing_thread_reply(id, thread),
                        Some(stored) if include_turns => json!({
                            "id": id,
                            "result": {
                                "thread": {
                                    "id": thread,
                                    "status": {"type": "notLoaded"},
                                    "turns": stored.turns,
                                }
                            },
                        }),
                        Some(_) => json!({
                            "id": id,
                            "result": {
                                "thread": {
                                    "id": thread,
                                    "status": {"type": "notLoaded"},
                                }
                            },
                        }),
                    }
                };
                write_json_line(&mut output, &reply).await?;
            }
            "thread/turns/list" => {
                let thread = params["threadId"].as_str().ok_or_else(invalid)?;
                let reply = {
                    let lock = StoreLock::acquire()?;
                    match lock.load(thread)? {
                        None => missing_thread_reply(id, thread),
                        Some(stored) => {
                            let ordered: Vec<Value> =
                                if params["sortDirection"].as_str() == Some("asc") {
                                    stored.turns
                                } else {
                                    stored.turns.into_iter().rev().collect()
                                };
                            let offset = match &params["cursor"] {
                                Value::Null => 0,
                                Value::String(cursor) if !cursor.is_empty() => {
                                    cursor.parse::<usize>().map_err(|_| invalid())?
                                }
                                _ => 0,
                            };
                            let limit = params["limit"]
                                .as_u64()
                                .and_then(|value| usize::try_from(value).ok())
                                .filter(|&value| value > 0)
                                .unwrap_or_else(|| ordered.len().max(1));
                            let start = offset.min(ordered.len());
                            let page: Vec<Value> =
                                ordered[start..].iter().take(limit).cloned().collect();
                            let next = if start + page.len() < ordered.len() {
                                json!((start + page.len()).to_string())
                            } else {
                                Value::Null
                            };
                            json!({
                                "id": id,
                                "result": {"data": page, "nextCursor": next},
                            })
                        }
                    }
                };
                write_json_line(&mut output, &reply).await?;
            }
            "thread/queue/list" => {
                let thread = params["threadId"].as_str().ok_or_else(invalid)?;
                let reply = {
                    let lock = StoreLock::acquire()?;
                    match lock.load(thread)? {
                        None => missing_thread_reply(id, thread),
                        Some(stored) => json!({
                            "id": id,
                            "result": {"data": stored.queue, "nextCursor": null},
                        }),
                    }
                };
                write_json_line(&mut output, &reply).await?;
            }
            "thread/queue/add" => {
                let thread = params["threadId"].as_str().ok_or_else(invalid)?;
                let body = params["input"][0]["text"].as_str().ok_or_else(invalid)?;
                let outcome = {
                    let lock = StoreLock::acquire()?;
                    match lock.load(thread)? {
                        None => Err(missing_rollout_reply(id, thread)),
                        Some(mut stored) => {
                            let discarded = discards_input(body);
                            let mut action = EnqueueAction::Stored;
                            if !discarded {
                                stored.queue.push(params.clone());
                                if let Some(hold) = stored.hold.as_mut()
                                    && hold.matches(body)
                                {
                                    let drop_reply =
                                        std::mem::replace(&mut hold.drop_reply_once, false);
                                    action = EnqueueAction::Held {
                                        signal: hold.queued_signal.clone(),
                                        drop_reply,
                                    };
                                }
                                lock.save(thread, &stored)?;
                            }
                            Ok(action)
                        }
                    }
                };
                let action = match outcome {
                    Ok(action) => action,
                    Err(reply) => {
                        write_json_line(&mut output, &reply).await?;
                        continue;
                    }
                };
                match action {
                    EnqueueAction::Held {
                        signal,
                        drop_reply: true,
                    } => {
                        if let Some(signal_path) = signal {
                            let stream = UnixStream::connect(signal_path).await?;
                            write_turn_signal(stream, QueueReply::Drop.signal(), &[body]).await?;
                        }
                        return Ok(());
                    }
                    EnqueueAction::Held {
                        signal,
                        drop_reply: false,
                    } => {
                        // Signal before flushing stdout because the Worker drops
                        // `codex app-server --stdio` with `kill_on_drop(true)` as
                        // soon as it reads the JSON-RPC response.
                        if let Some(signal_path) = signal {
                            let stream = UnixStream::connect(signal_path).await?;
                            write_turn_signal(stream, QueueReply::Send.signal(), &[body]).await?;
                        }
                        write_json_line(&mut output, &json!({"id": id, "result": {}})).await?;
                    }
                    EnqueueAction::Stored => {
                        write_json_line(&mut output, &json!({"id": id, "result": {}})).await?;
                    }
                }
            }
            other => {
                return Err(io::Error::other(format!(
                    "unexpected Codex stdio method {other}"
                )));
            }
        }
    }
    Ok(())
}

/// Ordinary `codex --no-daemon` window.
///
/// A fresh window waits for `"first-input"` before persisting its thread in the
/// shared store. Once a conversation exists, the window picks up queued store
/// items on its own loop unless pickup is held through `turn.sock`.
pub(super) async fn ordinary_window(args: &[OsString]) -> io::Result<()> {
    let (thread, resumed_arg) = match args {
        [] => (env::var("AZAMI_E2E_THREAD").map_err(io::Error::other)?, false),
        [subcommand, target] if subcommand == "resume" => {
            (target.to_str().ok_or_else(invalid)?.to_owned(), true)
        }
        _ => return Err(invalid()),
    };
    if !valid_thread_id(&thread) {
        return Err(invalid());
    }
    let fresh = !resumed_arg && env::var_os(FRESH).is_some();
    let initial_hold = HoldGate::from_environment();
    if !fresh {
        let lock = StoreLock::acquire()?;
        let mut stored = lock.load(&thread)?.unwrap_or_default();
        stored.hold = initial_hold.is_armed().then(|| initial_hold.clone());
        lock.save(&thread, &stored)?;
    }
    let _window_cleanup = WindowCleanup(thread.clone());
    let turn_listener = match variable("AZAMI_E2E_TRANSCRIPT") {
        Ok(transcript) => Some(UnixListener::bind(transcript.with_file_name("turn.sock"))?),
        Err(_) => None,
    };

    let first_input = OnceCell::new();
    let (started_tx, mut started_rx) = watch::channel(!fresh);

    let control = crate::peer::cli_control_with(configure_child_process, async |event| {
        if event != "first-input" || !fresh || *started_tx.borrow() {
            return Err(invalid());
        }
        run_first_input_hook(&first_input, &thread).await?;
        let prompt = "Begin the first conversation.";
        {
            let lock = StoreLock::acquire()?;
            let mut stored = lock.load(&thread)?.unwrap_or_default();
            stored.hold = initial_hold.is_armed().then(|| initial_hold.clone());
            let turn = completed_turn(
                stored.turns.len(),
                &json!({
                    "clientUserMessageId": "picker-first-input",
                    "input": [{"type": "text", "text": prompt}],
                }),
            );
            stored.turns.push(turn);
            lock.save(&thread, &stored)?;
        }
        record_input(prompt).await?;
        started_tx.send_replace(true);
        Ok(json!({"accepted": true}))
    });

    let pickup = async {
        let mut poll = tokio::time::interval(Duration::from_millis(10));
        drain_available(&thread, *started_rx.borrow(), &first_input).await?;
        loop {
            tokio::select! {
                _ = poll.tick() => {}
                changed = started_rx.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                }
                gate = accept_turn_gate(turn_listener.as_ref()) => {
                    let (mut reply, _) = gate?;
                    let mut request = String::new();
                    BufReader::new(&mut reply).read_line(&mut request).await?;
                    if request == "begin\n" {
                        if !*started_rx.borrow() {
                            return Err(invalid());
                        }
                        {
                            let lock = StoreLock::acquire()?;
                            let mut stored = lock.load(&thread)?.ok_or_else(invalid)?;
                            if stored.hold.as_ref().is_some_and(|hold| hold.turn_active) {
                                return Err(invalid());
                            }
                            let mut armed = HoldGate::from_environment();
                            armed.turn_active = true;
                            stored.hold = Some(armed);
                            lock.save(&thread, &stored)?;
                        }
                        write_turn_signal(reply, "begun", &[]).await?;
                        continue;
                    }
                    if request != "release\n" || !*started_rx.borrow() {
                        return Err(invalid());
                    }
                    let drained = {
                        let lock = StoreLock::acquire()?;
                        let mut stored = lock.load(&thread)?.ok_or_else(invalid)?;
                        if stored.queue.is_empty() {
                            return Err(io::Error::other(
                                "No queued input waiting in the shared Codex store",
                            ));
                        }
                        stored.hold = None;
                        let drained = std::mem::take(&mut stored.queue);
                        for item in &drained {
                            let turn = completed_turn(stored.turns.len(), item);
                            stored.turns.push(turn);
                        }
                        lock.save(&thread, &stored)?;
                        drained
                    };
                    let mut inputs = Vec::with_capacity(drained.len());
                    for item in &drained {
                        let body = item["input"][0]["text"].as_str().ok_or_else(invalid)?;
                        submit_receipt(&thread, body, &first_input).await?;
                        record_input(body).await?;
                        inputs.push(body);
                    }
                    write_turn_signal(reply, "released", &inputs).await?;
                    continue;
                }
            }
            drain_available(&thread, *started_rx.borrow(), &first_input).await?;
        }
    };

    tokio::select! {
        biased;
        result = control => result,
        result = pickup => result,
    }
}

async fn accept_turn_gate(
    listener: Option<&UnixListener>,
) -> io::Result<(UnixStream, tokio::net::unix::SocketAddr)> {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}

async fn drain_available(
    thread: &str,
    started: bool,
    first_input: &OnceCell<()>,
) -> io::Result<()> {
    if !started {
        return Ok(());
    }
    loop {
        let next = {
            let lock = StoreLock::acquire()?;
            let Some(mut stored) = lock.load(thread)? else {
                return Ok(());
            };
            if stored.hold.as_ref().is_some_and(|hold| hold.turn_active) {
                return Ok(());
            }
            let Some(front) = stored.queue.first() else {
                return Ok(());
            };
            let body = front["input"][0]["text"].as_str().ok_or_else(invalid)?;
            if stored.hold.as_ref().is_some_and(|hold| hold.matches(body)) {
                return Ok(());
            }
            let item = stored.queue.remove(0);
            let turn = completed_turn(stored.turns.len(), &item);
            stored.turns.push(turn);
            lock.save(thread, &stored)?;
            item
        };
        let body = next["input"][0]["text"].as_str().ok_or_else(invalid)?;
        submit_receipt(thread, body, first_input).await?;
        record_input(body).await?;
    }
}
