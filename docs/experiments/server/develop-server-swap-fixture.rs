// Opt-in experiment. Load this module from apps/azami/tests/worker_receipts.rs.
use super::*;
use azami_client::{BindDeliverySessionRequest, DeliveryAction};
use azami_worker::{
    WorkerLifecycle,
    hook_receipts::{
        Listener, ReceiptIntake, ReceiptStore, run_connection_with_persistent_receipts_observed,
    },
};
use serde_json::{Value, json};
use std::{process::Stdio, sync::Mutex};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::mpsc,
    time::{sleep, timeout},
};

const NATIVE: &str = "swap-session";
const SESSION_ID: &str = r#"["fixture","claude","swap-session"]"#;
const RUN: &str = "run:swap";
const MARKER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct SwapHost;

impl azami_plugin::WorkerHost for SwapHost {
    fn observe(
        &self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
    > {
        Box::pin(async {
            Ok(azami_plugin::ObservationSubscription {
                initial: azami_plugin::ObservationSnapshot {
                    panes: vec![azami_plugin::PaneObservation {
                        target: azami_plugin::TargetId("pane".into()),
                        label: Some("lead".into()),
                        session: Some(azami_plugin::SessionObservation {
                            window_rebind_verified: false,
                            id: azami_plugin::SessionId(SESSION_ID.into()),
                            agent_label: Some("claude".into()),
                            activity: None,
                        }),
                    }],
                },
                updates: Box::new(ReplacementFixtureUpdates),
            })
        })
    }

    fn submit<'a>(
        &'a self,
        _: azami_plugin::Submission<'a>,
    ) -> azami_plugin::HostFuture<'a, azami_plugin::SubmissionOutcome> {
        panic!("the experiment uses synthetic hook evidence")
    }
}

#[derive(Clone)]
struct Fixture {
    root: PathBuf,
    cli: PathBuf,
    clock: Instant,
    records: Arc<Mutex<std::fs::File>>,
}

impl Fixture {
    fn record(&self, event: &str, data: Value) {
        use std::io::Write as _;
        writeln!(
            self.records.lock().unwrap(),
            "{}",
            json!({"us": self.clock.elapsed().as_micros(), "event": event, "data": data})
        )
        .unwrap();
    }

    async fn command(
        &self,
        family: &str,
        id: &str,
        args: &[&str],
        input: Option<String>,
        operator: bool,
    ) -> bool {
        let mut cmd = Command::new(&self.cli);
        cmd.env_clear()
            .current_dir(&self.root)
            .env("HOME", self.root.join("home"))
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_DATA_HOME", self.root.join("data"))
            .env("XDG_RUNTIME_DIR", self.root.join("runtime"))
            .env("HERDR_PANE_ID", "pane")
            .env(
                azami_config::WORKER_PROVIDER_SOCKET_ENV,
                self.root.join("herdr.sock"),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if family != "hook" {
            cmd.args(["--lang", "en", "--json"]);
        }
        cmd.args(args);
        if operator {
            cmd.env(azami_config::CLIENT_TOKEN_ENV, "test-operator");
        }
        self.record("start", json!({"family": family, "id": id}));
        let output = timeout(Duration::from_secs(8), async {
            let mut child = cmd.spawn().unwrap();
            if let Some(input) = input {
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(input.as_bytes())
                    .await
                    .unwrap();
            }
            child.wait_with_output().await.unwrap()
        })
        .await;
        let (exit, code, success) = match output {
            Ok(output) => {
                let diagnostic: Value =
                    serde_json::from_slice(&output.stderr).unwrap_or(Value::Null);
                let code = diagnostic["code"]
                    .as_str()
                    .unwrap_or(if output.status.success() {
                        "ok"
                    } else {
                        "non_json_failure"
                    });
                (
                    output.status.code(),
                    code.to_owned(),
                    output.status.success(),
                )
            }
            Err(_) => (None, "fixture_deadline".into(), false),
        };
        self.record(
            "end",
            json!({"family": family, "id": id, "exit": exit, "code": code}),
        );
        success
    }

    async fn create(&self, id: &str) -> bool {
        self.command(
            "create",
            id,
            &[
                "task",
                "create",
                "--team",
                RUN,
                "--member",
                "leader",
                "--summary",
                "Synthetic Task",
                "--acceptance",
                "Return the synthetic result.",
                "--command-id",
                id,
            ],
            None,
            false,
        )
        .await
    }

    async fn write(&self, task: &str, kind: &str, id: &str) -> bool {
        self.command(
            "write",
            id,
            &[
                "task",
                "write",
                "--team",
                RUN,
                "--task",
                task,
                "--kind",
                kind,
                "--command-id",
                id,
            ],
            Some(format!("Fixture report {id}")),
            false,
        )
        .await
    }

    async fn hook(&self, id: &str) {
        let prompt = format!("synthetic prompt\n\n[azami-delivery:v1 {id} {MARKER}]");
        self.command(
            "hook",
            id,
            &["hook-receipt"],
            Some(
                json!({
                    "hook_event_name": "UserPromptSubmit", "session_id": NATIVE, "prompt": prompt,
                })
                .to_string(),
            ),
            false,
        )
        .await;
    }
}

async fn scripted_panes(path: &Path) -> JoinHandle<()> {
    let listener = tokio::net::UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                let result = match request["method"].as_str() {
                    Some("events.subscribe") => json!({"type": "subscription_started"}),
                    Some("session.snapshot") => {
                        json!({"type": "session_snapshot", "snapshot": {"panes": [{
                            "pane_id": "pane", "label": "lead", "agent_status": "idle",
                            "agent_session": {"kind": "id", "source": "fixture", "agent": "claude", "value": NATIVE}
                        }]}})
                    }
                    _ => panic!("unexpected synthetic provider request"),
                };
                let reply = format!("{}\n", json!({"id":request["id"], "result":result}));
                if stream.get_mut().write_all(reply.as_bytes()).await.is_ok() {
                    line.clear();
                    let _ = stream.read_line(&mut line).await;
                }
            });
        }
    })
}

#[tokio::test]
async fn measure_develop_server_swap() {
    tokio::task::LocalSet::new()
        .run_until(timeout(Duration::from_secs(45), sample()))
        .await
        .expect("sample time cap");
}

async fn sample() {
    let root = PathBuf::from(std::env::var_os("AZAMI_SWAP_ROOT").unwrap());
    let old = PathBuf::from(std::env::var_os("AZAMI_SWAP_BASELINE").unwrap());
    let replacement = PathBuf::from(std::env::var_os("AZAMI_SWAP_REPLACEMENT").unwrap());
    let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let f = Fixture {
        root: root.clone(),
        cli: PathBuf::from(std::env::var_os("AZAMI_SWAP_CLI").unwrap()),
        clock: Instant::now(),
        records: Arc::new(Mutex::new(
            std::fs::File::create(root.join("trace.jsonl")).unwrap(),
        )),
    };
    for path in ["home", "config/azami", "data", "runtime"] {
        std::fs::create_dir_all(root.join(path)).unwrap();
    }
    let panes = scripted_panes(&root.join("herdr.sock")).await;
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    std::fs::write(
        root.join("config/azami/config.toml"),
        format!("version = 1\nserver_url = '{origin}'\n"),
    )
    .unwrap();
    std::fs::write(
        root.join("formation.toml"),
        "version = 1\nid = 'swap'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
    )
    .unwrap();
    let baseline = server_config(root.join("baseline.toml"), &url, &listeners);
    let candidate = server_config(root.join("candidate.toml"), &url, &listeners);
    let rollback = server_config(root.join("rollback.toml"), &url, &listeners);
    drop(listeners);
    let server = ReceiptServerProcess::start(&old, &baseline).await;
    f.record("baseline_ready", Value::Null);

    let operator = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Client("test-operator".into()),
    )
    .unwrap();
    let pairing = operator.grant_worker_pairing().await.unwrap();
    let enrollment = Client::enroll_worker(&origin, RPC_DEADLINE_MS, pairing.pairing_input)
        .await
        .unwrap();
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    CredentialStore::new(Some(root.join("data/azami/credentials")), OsKeyring)
        .save_enrollment(&target, Ok(enrollment.credential.clone()))
        .unwrap();
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers();
    let listener = Listener::bind(&root.join("runtime/azami-hooks/receipt.sock")).unwrap();
    let mut store = ReceiptStore::open(&root, &origin).unwrap();
    store.select_node(&enrollment.node_id).unwrap();
    let (stop, shutdown) = oneshot::channel();
    let (lifecycle, mut lifecycle_rx) = mpsc::unbounded_channel();
    let (hooks, mut hook_rx) = mpsc::unbounded_channel();
    let observer = f.clone();
    let intake = f.clone();
    let dispatcher = f.clone();
    let worker = tokio::task::spawn_local(async move {
        run_connection_with_persistent_receipts_observed(
            &client,
            store,
            azami_config::WorkerDeployment::default().resolve().unwrap(),
            Some(Box::new(SwapHost)),
            (
                async {
                    let _ = shutdown.await;
                },
                move |state| {
                    observer.record("worker", json!(format!("{state:?}")));
                    let _ = lifecycle.send(state);
                },
            ),
            async |worker, _, offer| {
                if offer.action.as_known() != Some(DeliveryAction::HandOff) {
                    return Ok(());
                }
                let binding = worker
                    .bind_delivery_session(BindDeliverySessionRequest {
                        command_id: format!("swap-bind:{}", offer.delivery_id),
                        delivery_id: offer.delivery_id.clone(),
                        session_id: offer.expected_session_id.clone(),
                        native_session_id: Some(NATIVE.into()),
                        token_digest: <sha2::Sha256 as sha2::Digest>::digest(MARKER.as_bytes())
                            .to_vec(),
                        ..Default::default()
                    })
                    .await?;
                let _permit = worker
                    .begin_delivery_input(&offer.delivery_id, &offer.expected_session_id, &binding)
                    .await?;
                dispatcher.record(
                    "admitted",
                    json!({"id":offer.delivery_id, "task":offer.assignment_id}),
                );
                let _ = hooks.send((offer.delivery_id, offer.assignment_id));
                Ok(())
            },
            async || {
                let (request, peer) = listener
                    .receive_for_ack(Duration::from_secs(1))
                    .await
                    .map_err(|_| ClientError::Unavailable)?;
                intake.record(
                    "hook_intake",
                    json!({"id":request.receipt.as_option().unwrap().delivery_id}),
                );
                Ok(ReceiptIntake::from_peer(request, peer))
            },
        )
        .await
    });
    while let Some(state) = lifecycle_rx.recv().await {
        if matches!(state, WorkerLifecycle::Connected) {
            break;
        }
    }
    // Connection notice can precede the first published observation.
    let found = timeout(Duration::from_secs(5), async {
        loop {
            if operator
                .read_picker_view(Default::default())
                .await
                .is_ok_and(|view| !view.panes.is_empty())
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(found.is_ok(), "synthetic observations unavailable");
    assert!(
        f.command(
            "setup",
            "team",
            &[
                "team",
                "create",
                "--operator",
                "--formation",
                "formation.toml",
                "--command-id",
                "swap",
                "--seat",
                "lead=leader@lead"
            ],
            None,
            true
        )
        .await
    );
    assert!(f.create("completed").await);
    assert!(f.write("task:completed", "result", "seed-result").await);
    assert!(f.create("boundary-hook").await);

    let phase = Arc::new(tokio::sync::Notify::new());
    let boundary_received = Arc::new(tokio::sync::Notify::new());
    let hook_runner = {
        let f = f.clone();
        let phase = Arc::clone(&phase);
        let boundary_received = Arc::clone(&boundary_received);
        tokio::spawn(async move {
            let mut jobs = tokio::task::JoinSet::new();
            while let Some((id, task)) = hook_rx.recv().await {
                let f = f.clone();
                let phase = Arc::clone(&phase);
                if task == "task:boundary-hook" {
                    boundary_received.notify_one();
                }
                jobs.spawn(async move {
                    if task == "task:boundary-hook" {
                        phase.notified().await;
                    }
                    f.hook(&id).await;
                });
                while jobs.try_join_next().is_some() {}
            }
            while jobs.join_next().await.is_some() {}
        })
    };
    boundary_received.notified().await;
    let stop_probes = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut probes = tokio::task::JoinSet::new();
    for family in ["create", "write", "read", "wait"] {
        let f = f.clone();
        let stop = Arc::clone(&stop_probes);
        probes.spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut index = 0;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                tick.tick().await;
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                index += 1;
                let id = format!("probe-{family}-{index}");
                match family {
                    "create" => {
                        f.create(&id).await;
                    }
                    "write" => {
                        f.write("task:completed", "progress", &id).await;
                    }
                    "read" => {
                        f.command(
                            family,
                            &id,
                            &["task", "read", "--team", RUN, "--task", "task:completed"],
                            None,
                            false,
                        )
                        .await;
                    }
                    "wait" => {
                        f.command(
                            family,
                            &id,
                            &[
                                "task",
                                "wait",
                                "--team",
                                RUN,
                                "task:completed",
                                "--timeout",
                                "3",
                            ],
                            None,
                            false,
                        )
                        .await;
                    }
                    _ => unreachable!(),
                }
            }
        });
    }
    sleep(Duration::from_secs(1)).await;
    f.record("signal_old", Value::Null);
    let switching = async {
        let _ = server.stop().await;
        f.record("old_exit", Value::Null);
        let server = ReceiptServerProcess::start(&replacement, &candidate).await;
        f.record("new_ready", Value::Null);
        server
    };
    let restore = async {
        while let Some(state) = lifecycle_rx.recv().await {
            if matches!(state, WorkerLifecycle::Interrupted) {
                phase.notify_one();
            }
            if matches!(state, WorkerLifecycle::Restored) {
                return;
            }
        }
        panic!("Worker stopped before recovery");
    };
    let (server, ()) = tokio::join!(switching, restore);
    sleep(Duration::from_secs(2)).await;
    stop_probes.store(true, std::sync::atomic::Ordering::Relaxed);
    while let Some(result) = probes.join_next().await {
        result.unwrap();
    }
    sleep(Duration::from_secs(1)).await;

    let ledger = Storage::connect(&url).await.unwrap();
    let run = RunId(RUN.into());
    let summarize = |events: Vec<azami_storage::LedgerEvent>| {
        events
            .iter()
            .filter_map(|row| {
                let id = row.entry.command_id.as_deref().unwrap_or_default();
                let transition = &row.entry.event.transition;
                match transition {
                    RunTransition::RecordDeliveryReceipt { delivery, .. } => {
                        Some(json!({"kind":"receipt","id":delivery.0,"command":id}))
                    }
                    RunTransition::IssueTask { .. } if id.starts_with("probe-create-") => {
                        Some(json!({"kind":"create","id":id}))
                    }
                    RunTransition::RecordReport { .. } if id.starts_with("probe-write-") => {
                        Some(json!({"kind":"write","id":id}))
                    }
                    _ => None,
                }
            })
            .collect::<Vec<_>>()
    };
    let before = ledger.read_run_events(&run).await.unwrap();
    f.record("ledger", json!(summarize(before)));
    if old != replacement {
        let _ = server.stop().await;
        f.record("rollback_start", Value::Null);
        let rollback_result =
            tokio::spawn(async move { ReceiptServerProcess::start(&old, &rollback).await }).await;
        match rollback_result {
            Ok(server) => {
                f.record("rollback_ready", Value::Null);
                f.command(
                    "rollback",
                    "read",
                    &["team", "show", "--operator", "--team", RUN],
                    None,
                    true,
                )
                .await;
                let _ = server.stop().await;
            }
            Err(_) => f.record("rollback_refused", Value::Null),
        }
    } else {
        let _ = server.stop().await;
    }
    let _ = stop.send(());
    worker.abort();
    hook_runner.abort();
    panes.abort();
}
