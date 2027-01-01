#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{
    fs, io,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    time::timeout,
};

struct WindowHarness {
    child: Child,
    control: BufReader<UnixStream>,
    input_events: UnixListener,
    transcript: PathBuf,
    receipts: PathBuf,
    turn_socket: PathBuf,
}

impl WindowHarness {
    async fn start(
        root: &Path,
        name: &str,
        args: &[&str],
        extra_env: &[(&str, &str)],
    ) -> azami_e2e::Result<Self> {
        let dir = root.join(name);
        fs::create_dir_all(&dir)?;
        let control_path = dir.join("control.sock");
        let input_path = dir.join("input.sock");
        let transcript = dir.join("conversation.jsonl");
        let receipts = dir.join("receipts.jsonl");
        let turn_socket = dir.join("turn.sock");
        let callback = dir.join("azami-callback");
        fs::write(
            &callback,
            "#!/bin/sh\nset -eu\n[ \"$1\" = \"hook-receipt\" ]\n{\n  /bin/cat\n  printf '\\n'\n} >> \"$RECEIPTS_LOG\"\nprintf '%s\\n' \"${CODEX_THREAD_ID:-}\" >> \"$RECEIPTS_THREADS\"\n",
        )?;
        fs::set_permissions(&callback, fs::Permissions::from_mode(0o700))?;

        let control_listener = UnixListener::bind(&control_path)?;
        let input_events = UnixListener::bind(&input_path)?;
        let codex = root.join("codex");
        if !codex.exists() {
            fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &codex)?;
        }

        let mut command = Command::new(&codex);
        command
            .arg("--no-daemon")
            .args(args)
            .env_clear()
            .env("HOME", root.join("home"))
            .env("AZAMI_E2E_BINARY", &callback)
            .env("AZAMI_E2E_CONTROL", &control_path)
            .env("AZAMI_E2E_INPUT_EVENT", &input_path)
            .env("AZAMI_E2E_TRANSCRIPT", &transcript)
            .env("RECEIPTS_LOG", &receipts)
            .env("RECEIPTS_THREADS", dir.join("receipts.threads"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for (key, value) in extra_env {
            command.env(key, value);
        }
        let mut child = command.spawn()?;
        let stream = timeout(Duration::from_secs(4), async {
            tokio::select! {
                accepted = control_listener.accept() => Ok::<_, io::Error>(accepted?.0),
                status = child.wait() => Err(io::Error::other(format!("window exited early: {}", status?))),
            }
        })
        .await??;
        Ok(Self {
            child,
            control: BufReader::new(stream),
            input_events,
            transcript,
            receipts,
            turn_socket,
        })
    }

    async fn provider_event(&mut self, name: &str) -> azami_e2e::Result<Value> {
        let frame = format!("{}\n", json!({"provider_event": name}));
        self.control.get_mut().write_all(frame.as_bytes()).await?;
        let mut reply = String::new();
        self.control.read_line(&mut reply).await?;
        Ok(serde_json::from_str(&reply)?)
    }

    async fn wait_for_inputs(&self, count: usize) -> azami_e2e::Result<Vec<String>> {
        timeout(Duration::from_secs(4), async {
            for _ in 0..count {
                let _ = self.input_events.accept().await?;
            }
            self.recorded_inputs()
        })
        .await?
    }

    fn recorded_inputs(&self) -> azami_e2e::Result<Vec<String>> {
        match fs::read_to_string(&self.transcript) {
            Ok(contents) => contents
                .lines()
                .map(|line| Ok(serde_json::from_str::<String>(line)?))
                .collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }

    fn recorded_receipts(&self) -> azami_e2e::Result<Vec<Value>> {
        match fs::read_to_string(&self.receipts) {
            Ok(contents) => contents
                .lines()
                .filter(|line| !line.is_empty())
                .map(|line| Ok(serde_json::from_str::<Value>(line)?))
                .collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }

    async fn release_pickup(&self) -> azami_e2e::Result<Vec<String>> {
        let mut stream = UnixStream::connect(&self.turn_socket).await?;
        stream.write_all(b"release\n").await?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).await?;
        let (state, inputs): (String, Vec<String>) = serde_json::from_str(&line)?;
        assert_eq!(state, "released");
        Ok(inputs)
    }

    async fn exit(mut self) -> azami_e2e::Result<()> {
        self.control
            .get_mut()
            .write_all(b"{\"exit\":true}\n")
            .await?;
        let output = timeout(Duration::from_secs(4), self.child.wait_with_output()).await??;
        assert!(
            output.status.success(),
            "window exited {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }
}

async fn run_stdio_requests(
    root: &Path,
    extra_env: &[(&str, &str)],
    requests: &[Value],
) -> azami_e2e::Result<Vec<Value>> {
    let codex = root.join("codex");
    if !codex.exists() {
        fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &codex)?;
    }
    let mut command = Command::new(&codex);
    command
        .args(["app-server", "--stdio"])
        .env_clear()
        .env("HOME", root.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (key, value) in extra_env {
        command.env(key, value);
    }
    let mut child = command.spawn()?;
    let mut stdin = child.stdin.take().expect("stdio request pipe");
    let initialize = json!({
        "id": 1,
        "method": "initialize",
        "params": {"clientInfo": {"name": "test", "version": "1"}},
    });
    stdin
        .write_all(format!("{initialize}\n{}\n", json!({"method": "initialized"})).as_bytes())
        .await?;
    for request in requests {
        stdin.write_all(format!("{request}\n").as_bytes()).await?;
    }
    drop(stdin);
    let output = timeout(Duration::from_secs(4), child.wait_with_output()).await??;
    assert!(
        output.status.success(),
        "stdio exited {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let mut replies: Vec<Value> = String::from_utf8(output.stdout)?
        .lines()
        .map(|line| Ok(serde_json::from_str(line)?))
        .collect::<azami_e2e::Result<_>>()?;
    assert_eq!(replies.remove(0), json!({"id": 1, "result": {}}));
    Ok(replies)
}

fn fixture_dir() -> io::Result<tempfile::TempDir> {
    tempfile::Builder::new().prefix("azc-").tempdir_in("/tmp")
}

#[tokio::test]
async fn fresh_ordinary_window_has_no_store_rollout_until_first_input() -> azami_e2e::Result<()> {
    let directory = fixture_dir()?;
    fs::create_dir_all(directory.path().join("home"))?;
    let thread = uuid::Uuid::new_v4().to_string();
    let hook = directory.path().join("first-input-hook.sh");
    let hook_log = directory.path().join("first-input.log");
    fs::write(
        &hook,
        format!(
            "printf '%s:%s\\n' \"$1\" \"${{CODEX_THREAD_ID:-}}\" > {}\n",
            serde_json::to_string(&hook_log)?
        ),
    )?;

    let mut window = WindowHarness::start(
        directory.path(),
        "fresh-window",
        &[],
        &[
            ("AZAMI_E2E_THREAD", thread.as_str()),
            ("AZAMI_E2E_FRESH_CODEX", "1"),
            (
                "AZAMI_E2E_CODEX_FIRST_INPUT_HOOK",
                hook.to_str().expect("UTF-8 hook path"),
            ),
        ],
    )
    .await?;

    let before = run_stdio_requests(
        directory.path(),
        &[],
        &[
            json!({"id": 2, "method": "thread/loaded/list", "params": {"cursor": null}}),
            json!({"id": 3, "method": "thread/read", "params": {"threadId": thread, "includeTurns": false}}),
            json!({
                "id": 4,
                "method": "thread/queue/add",
                "params": {
                    "threadId": thread,
                    "clientUserMessageId": "before-first-input",
                    "input": [{"type": "text", "text": "Refuse before first turn."}],
                },
            }),
        ],
    )
    .await?;
    assert_eq!(before[0]["result"]["data"], json!([]));
    assert!(
        before[1]["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("thread not found:")),
        "{before:?}"
    );
    assert!(
        before[2]["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("no rollout found")),
        "{before:?}"
    );
    assert!(!hook_log.exists());

    let accepted = window.provider_event("first-input").await?;
    assert_eq!(accepted, json!({"accepted": true}));
    assert_eq!(
        window.wait_for_inputs(1).await?,
        vec!["Begin the first conversation."]
    );
    assert_eq!(
        fs::read_to_string(&hook_log)?,
        format!("{thread}:{thread}\n")
    );

    let after = run_stdio_requests(
        directory.path(),
        &[],
        &[json!({
            "id": 5,
            "method": "thread/read",
            "params": {"threadId": thread, "includeTurns": true},
        })],
    )
    .await?;
    assert_eq!(
        after[0]["result"]["thread"]["status"],
        json!({"type": "notLoaded"})
    );
    assert_eq!(
        after[0]["result"]["thread"]["turns"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    window.exit().await
}

#[tokio::test]
async fn stdio_writes_to_shared_store_and_succeeds_before_window_picks_up() -> azami_e2e::Result<()>
{
    let directory = fixture_dir()?;
    fs::create_dir_all(directory.path().join("home"))?;
    let thread = uuid::Uuid::new_v4().to_string();
    let queued_path = directory.path().join("queued.sock");
    let queued_signal = UnixListener::bind(&queued_path)?;
    let queued_str = queued_path.to_str().expect("UTF-8 socket path");

    let window = WindowHarness::start(
        directory.path(),
        "held-window",
        &[],
        &[
            ("AZAMI_E2E_THREAD", thread.as_str()),
            ("AZAMI_E2E_HOLD_TURN_INPUT", "Hold:"),
            ("AZAMI_E2E_QUEUED_SIGNAL", queued_str),
        ],
    )
    .await?;

    let body = "Hold: written to the shared store before pickup.";
    let enqueue = async {
        run_stdio_requests(
            directory.path(),
            &[],
            &[json!({
                "id": 2,
                "method": "thread/queue/add",
                "params": {
                    "threadId": thread,
                    "clientUserMessageId": "delivery:message:1",
                    "input": [{"type": "text", "text": body}],
                },
            })],
        )
        .await
    };
    let observe_signal = async {
        let (socket, _) = timeout(Duration::from_secs(4), queued_signal.accept()).await??;
        let mut line = String::new();
        BufReader::new(socket).read_line(&mut line).await?;
        let (state, inputs): (String, Vec<String>) = serde_json::from_str(&line)?;
        assert_eq!(state, "queued");
        assert_eq!(inputs, vec![body]);
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    };
    let (replies, ()) = tokio::try_join!(enqueue, observe_signal)?;
    assert_eq!(replies, vec![json!({"id": 2, "result": {}})]);

    // The stdio writer has already returned {} and exited, while the window has not picked up.
    assert!(window.recorded_inputs()?.is_empty());
    assert!(window.recorded_receipts()?.is_empty());
    let pending = run_stdio_requests(
        directory.path(),
        &[],
        &[
            json!({"id": 3, "method": "thread/queue/list", "params": {"threadId": thread, "cursor": null}}),
            json!({"id": 4, "method": "thread/turns/list", "params": {"threadId": thread, "limit": 16, "cursor": null, "sortDirection": "desc", "itemsView": "summary"}}),
            json!({"id": 5, "method": "thread/read", "params": {"threadId": thread, "includeTurns": false}}),
        ],
    )
    .await?;
    assert_eq!(
        pending[0]["result"]["data"][0]["clientUserMessageId"],
        "delivery:message:1"
    );
    assert_eq!(pending[1]["result"]["data"], json!([]));
    assert_eq!(
        pending[2]["result"]["thread"]["status"],
        json!({"type": "notLoaded"})
    );

    let released = window.release_pickup().await?;
    assert_eq!(released, vec![body]);
    assert_eq!(window.wait_for_inputs(1).await?, vec![body]);
    assert_eq!(
        window.recorded_receipts()?,
        vec![json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": thread,
            "prompt": body,
        })]
    );

    let picked_up = run_stdio_requests(
        directory.path(),
        &[],
        &[
            json!({"id": 6, "method": "thread/queue/list", "params": {"threadId": thread, "cursor": null}}),
            json!({"id": 7, "method": "thread/turns/list", "params": {"threadId": thread, "limit": 16, "cursor": null, "sortDirection": "desc", "itemsView": "summary"}}),
        ],
    )
    .await?;
    assert_eq!(picked_up[0]["result"]["data"], json!([]));
    assert_eq!(picked_up[1]["result"]["data"][0]["itemsView"], "full");
    assert_eq!(
        picked_up[1]["result"]["data"][0]["items"][0]["clientId"],
        "delivery:message:1"
    );
    window.exit().await
}

#[tokio::test]
async fn closed_window_leaves_unpicked_store_items_intact_until_resumed() -> azami_e2e::Result<()> {
    let directory = fixture_dir()?;
    fs::create_dir_all(directory.path().join("home"))?;
    let thread = uuid::Uuid::new_v4().to_string();

    let first_window = WindowHarness::start(
        directory.path(),
        "closing-window",
        &[],
        &[
            ("AZAMI_E2E_THREAD", thread.as_str()),
            ("AZAMI_E2E_HOLD_TURN_INPUT", "Before close:"),
        ],
    )
    .await?;

    let first_body = "Before close: queued before the window exits.";
    let second_body = "While closed: queued into the persistent store.";
    let first_reply = run_stdio_requests(
        directory.path(),
        &[],
        &[json!({
            "id": 2,
            "method": "thread/queue/add",
            "params": {
                "threadId": thread,
                "clientUserMessageId": "delivery:message:before-close",
                "input": [{"type": "text", "text": first_body}],
            },
        })],
    )
    .await?;
    assert_eq!(first_reply, vec![json!({"id": 2, "result": {}})]);
    assert!(first_window.recorded_inputs()?.is_empty());
    assert!(first_window.recorded_receipts()?.is_empty());

    // Close the window before it picks up the queued item.
    first_window.exit().await?;

    let while_closed = run_stdio_requests(
        directory.path(),
        &[],
        &[
            json!({
                "id": 3,
                "method": "thread/queue/add",
                "params": {
                    "threadId": thread,
                    "clientUserMessageId": "delivery:message:while-closed",
                    "input": [{"type": "text", "text": second_body}],
                },
            }),
            json!({"id": 4, "method": "thread/queue/list", "params": {"threadId": thread, "cursor": null}}),
            json!({"id": 5, "method": "thread/turns/list", "params": {"threadId": thread, "limit": 16, "cursor": null, "sortDirection": "desc", "itemsView": "summary"}}),
        ],
    )
    .await?;
    assert_eq!(while_closed[0], json!({"id": 3, "result": {}}));
    assert_eq!(
        while_closed[1]["result"]["data"]
            .as_array()
            .map(|items| items
                .iter()
                .filter_map(|item| item["clientUserMessageId"].as_str())
                .collect::<Vec<_>>()),
        Some(vec![
            "delivery:message:before-close",
            "delivery:message:while-closed",
        ])
    );
    assert_eq!(while_closed[2]["result"]["data"], json!([]));

    // Reopen the conversation against the same shared store and verify FIFO pickup.
    let resumed = WindowHarness::start(
        directory.path(),
        "resumed-window",
        &["resume", &thread],
        &[],
    )
    .await?;
    assert_eq!(
        resumed.wait_for_inputs(2).await?,
        vec![first_body, second_body]
    );
    assert_eq!(resumed.recorded_receipts()?.len(), 2);

    let drained = run_stdio_requests(
        directory.path(),
        &[],
        &[
            json!({"id": 6, "method": "thread/queue/list", "params": {"threadId": thread, "cursor": null}}),
            json!({"id": 7, "method": "thread/turns/list", "params": {"threadId": thread, "limit": 16, "cursor": null, "sortDirection": "asc", "itemsView": "summary"}}),
        ],
    )
    .await?;
    assert_eq!(drained[0]["result"]["data"], json!([]));
    assert_eq!(
        drained[1]["result"]["data"].as_array().map(|turns| turns
            .iter()
            .filter_map(|turn| turn["items"][0]["clientId"].as_str())
            .collect::<Vec<_>>()),
        Some(vec![
            "delivery:message:before-close",
            "delivery:message:while-closed",
        ])
    );
    resumed.exit().await
}
