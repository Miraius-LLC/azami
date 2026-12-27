#[cfg(all(unix, feature = "bundled-herdr"))]
#[path = "support/herdr_registration.rs"]
mod herdr_registration;

#[path = "support/fixture_operator.rs"]
mod fixture_operator;

mod support;

use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use azami_application::{InitialSeating, RunCommand, RunLifecycle, RunPrincipal, SeatingCommand};
#[cfg(unix)]
use azami_client::MemberBindingFailure;
use azami_client::{Client, ClientError, ConnectedWorker, Credential, WorkerHandshake};
#[cfg(unix)]
use azami_config::{CredentialScope, CredentialStore, CredentialTarget, OsKeyring};
use azami_formation::{
    DeliveryId, FormationDefinition, MemberId, ReportId, ReportKind, RoleId, RunEvent, RunId,
    RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
};
use azami_storage::{LedgerActor, NewLedgerEvent, Storage};
use tokio::{sync::oneshot, task::JoinHandle};

use support::ServerListeners;

#[cfg(unix)]
#[tokio::test]
async fn claude_session_start_only_attributes_a_hint_with_a_target() {
    use azami_worker::hook_receipts::{Listener, LocalHookReport, acknowledge_use};
    use tokio::io::AsyncWriteExt as _;

    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let listener = Listener::bind(&runtime.path().join("azami-hooks/receipt.sock")).unwrap();
    let config = runtime.path().join("config");
    #[cfg(feature = "bundled-herdr")]
    {
        azami_config::save_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
            .unwrap();
        herdr_registration::register(&config);
    }
    let session = "10000000-0000-4000-8000-000000000000";
    let input = serde_json::json!({
        "hook_event_name": "SessionStart", "source": "startup", "session_id": session
    })
    .to_string();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    tokio::time::timeout_at(deadline, async {
        for (has_terminal, target) in [
            (false, Some("stale-pane")),
            (true, Some("fixture-pane")),
            (true, None),
        ] {
            if has_terminal {
                listener
                    .publish_provider_socket(&runtime.path().join("terminal.sock"))
                    .unwrap();
            }
            let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_azami"));
            command
                .arg("hook-receipt")
                .env_clear()
                .env("HOME", runtime.path())
                .env("XDG_CONFIG_HOME", &config)
                .env("XDG_RUNTIME_DIR", runtime.path())
                .stdin(std::process::Stdio::piped())
                .kill_on_drop(true);
            if let Some(target) = target {
                command.env("HERDR_PANE_ID", target);
            }
            let mut hook = command.spawn().unwrap();
            hook.stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .await
                .unwrap();
            let (report, mut peer) = listener.receive_hook(Duration::from_secs(3)).await.unwrap();
            let LocalHookReport::Use(report) = report else {
                panic!("expected a Claude startup observation");
            };
            assert_eq!(
                report.session_start_hint(&peer),
                target
                    .filter(|_| has_terminal && cfg!(feature = "bundled-herdr"))
                    .map(|target| (target, session))
            );
            acknowledge_use(&mut peer).await;
            assert!(hook.wait().await.unwrap().success());
        }
    })
    .await
    .expect("startup hook accept, acknowledgement and child exit exceeded the fixture deadline");
}

#[cfg(unix)]
#[test]
fn receipt_hook_accepts_unframed_input_without_a_runtime_directory() {
    use std::{io::Write as _, process::Stdio};

    let home = tempfile::tempdir().unwrap();
    let mut hook = std::process::Command::new(env!("CARGO_BIN_EXE_azami"))
        .arg("hook-receipt")
        .env_clear()
        .env("HOME", home.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    hook.stdin.take().unwrap().write_all(
        br#"{"hook_event_name":"UserPromptSubmit","session_id":"fixture","prompt":"ordinary prompt"}"#,
    ).unwrap();
    let output = hook.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn mixed_claude_host_confirms_only_the_closed_windows() {
    use azami_client::{
        ObservationSnapshot as WireSnapshot, ObservedPane, ObservedSession, OwnedLaunchObservation,
        OwnedLaunchProvider, OwnedSessionProvider, WorkerObservationOutcome,
        WorkerObservationReport,
    };
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
        ObservationSubscription, ObservationUpdates, PaneObservation, SessionId,
        SessionObservation, Submission, SubmissionOutcome, TargetId, WorkerHost,
    };
    use azami_worker::{ActiveHost, ObservationPayload, WorkerObservations, claude::ClaudeHost};
    use tokio::sync::mpsc;

    const CASE: &str = "mixed_claude_host_confirms_only_the_closed_windows";
    const ISOLATED: &str = "AZAMI_TEST_MIXED_CLAUDE_HOME";
    let root = tempfile::tempdir().unwrap();
    if std::env::var_os(ISOLATED).is_none() {
        let output = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CASE])
            .env(ISOLATED, "1")
            .env("HOME", root.path())
            .env_remove("CLAUDE_CONFIG_DIR")
            .kill_on_drop(true)
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    struct Terminal(std::sync::Mutex<Option<ObservationSubscription>>);
    impl WorkerHost for Terminal {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(std::future::ready(
                self.0.lock().unwrap().take().ok_or(HostUnavailable),
            ))
        }
        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("the observation fixture must never send input");
        }
    }
    struct Layout {
        changes: mpsc::Receiver<(ObservationChange, bool)>,
        pending: bool,
    }
    impl ObservationUpdates for Layout {
        fn window_layout_changed(&self) -> bool {
            !self.pending
        }
        fn refresh_has_pending_changes(&self) -> bool {
            self.pending
        }
        fn next(
            &mut self,
        ) -> HostFuture<'_, Result<ObservationChange, azami_plugin::ContinuityLost>> {
            Box::pin(async {
                let (change, pending) = self
                    .changes
                    .recv()
                    .await
                    .ok_or(azami_plugin::ContinuityLost::Disconnected)?;
                self.pending = pending;
                Ok(change)
            })
        }
    }

    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database = receipt_database_url(root.path(), None).await;
    let config = server_config(root.path().join("server.toml"), &database, &listeners);
    let server = listeners
        .start_configured(
            azami_server::Config::load(
                Some(&config),
                Some(listeners.api_address().to_string()),
                None,
            )
            .unwrap()
            .with_window_task_notice_renderer(|_, _, member, _, _| {
                Some(format!("Closed {}", member.0))
            }),
        )
        .await;

    let enrollment = seed_receipt_worker(&database, &origin).await;
    let node = enrollment.node_id;
    let worker = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_direct_delivery()
    .with_owned_observations(true)
    .connect_observing_worker(handshake())
    .await
    .unwrap();

    let run = RunId("run:mixed-window-loss".into());
    let storage = Arc::new(Storage::connect(&database).await.unwrap());
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let seats: Vec<_> = [
        ("lead", "lead", "lead-window"),
        ("moving", "old-pane", "moving-window"),
        ("closing", "closing", "closing-window"),
        ("native", "tty:mixed-fixture", "tty:mixed-fixture"),
    ]
    .into_iter()
    .map(|(role, pane, window)| SeatingChange::Add {
        role: RoleId(role.into()),
        member: MemberId(role.into()),
        binding: SeatBinding {
            node_id: node.clone(),
            pane_id: pane.into(),
            window_id: Some(window.into()),
            session_id: format!("{role}-session"),
        },
    })
    .collect();
    let (_, member, binding) = seats[0].placement().unwrap();
    let owner = "operator";
    let principal = RunPrincipal::Member {
        run: run.clone(),
        role: RoleId("lead".into()),
        member: member.clone(),
        binding: binding.clone(),
        placement_event: None,
    };
    let summary = "Remember the work";
    lifecycle.start_with_seating(
        &SeatingCommand { run: &run, command_id: "mixed-start", occurred_at: 1,
            actor: &SeatingActor::Operator { operator_id: owner.into() } },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'moving'\n[[roles]]\nid = 'closing'\n[[roles]]\nid = 'native'\n"
                ).unwrap(),
                definition_digest: "fixture".into(), azami_version: "test".into(),
                policy_version: "1".into(), enrolled_create: None,
            },
            operator_id: owner.into(), communication_tag: None, source_run: None, seats,
        },
        |_| true,
    ).await.unwrap();
    for role in ["moving", "closing", "native"] {
        lifecycle
            .create_task(
                &RunCommand {
                    run: &run,
                    command_id: role,
                    occurred_at: 2,
                },
                &principal,
                Task {
                    id: TaskId(format!("task:{role}")),
                    member: MemberId(role.into()),
                    summary: summary.into(),
                    touching: Vec::new(),
                    acceptance: vec!["Report the result".into()],
                },
            )
            .await
            .unwrap();
    }

    let pane = |target: &str, role: &str| PaneObservation {
        alternate_target_id: None,
        kind: azami_plugin::worker::TargetKind::Adapter,
        workspace_id: None,
        target: TargetId(target.into()),
        window_id: Some(format!("{role}-window")),
        label: None,
        session: Some(SessionObservation {
            ended_predecessor: None,
            window_rebind_verified: false,
            id: SessionId(format!("{role}-session")),
            agent_label: Some("codex".into()),
            activity: None,
        }),
    };
    let (plugin, changes) = mpsc::channel(4);
    let terminal = Arc::new(Terminal(std::sync::Mutex::new(None)));
    let initial = ObservationSubscription {
        initial: ObservationSnapshot {
            panes: vec![
                pane("lead", "lead"),
                pane("old-pane", "moving"),
                pane("closing", "closing"),
            ],
        },
        updates: Box::new(Layout {
            changes,
            pending: false,
        }),
    };
    let host = Box::new(ClaudeHost::new(Some(terminal.clone())));
    let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
    let (_, mut reports) = ActiveHost { host, observations }.into_observation_reports(
        worker.generation().into(),
        Arc::new(azami_agent_runtime::AgentCatalog::bundled().unwrap()),
    );
    let mut subscription = worker.subscribe_deliveries().await.unwrap();
    let independent_id = "a3".repeat(16);
    let independent = ObservedPane {
        target_kind: azami_client::ObservedTargetKind::IndependentLaunch.into(),
        pane_id: format!(
            "{}{independent_id}",
            azami_client::NATIVE_LAUNCH_TARGET_PREFIX
        ),
        session: ObservedSession {
            session_id: OwnedSessionProvider::Codex.session_id(&independent_id),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id: independent_id,
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let send = async |sequence, mut report, native| {
        if let WorkerObservationReport::Snapshot(snapshot) = &mut report {
            snapshot.panes.push(independent.clone());
        }
        assert_eq!(
            worker
                .report_terminal_observation(sequence, report, native)
                .await
                .unwrap(),
            WorkerObservationOutcome::Accepted
        );
    };
    let receive_notice = async |subscription: &mut azami_client::DeliverySubscription| {
        let offer = tokio::time::timeout(Duration::from_secs(3), subscription.receive())
            .await
            .expect("the closed window must notify the coordinator")
            .unwrap()
            .unwrap();
        offer.message.body.clone()
    };
    let ObservationPayload::Snapshot(mut panes) = next_mixed_report(&mut reports).await else {
        panic!("first report must be a Snapshot");
    };
    assert!(panes.is_empty(), "Herdr has not connected yet");
    let native_pane = ObservedPane {
        target_kind: azami_client::ObservedTargetKind::NativeTerminal.into(),
        pane_id: "tty:mixed-fixture".into(),
        window_id: Some("tty:mixed-fixture".into()),
        session: ObservedSession {
            session_id: "native-session".into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    panes.push(native_pane.clone());
    send(
        1,
        WorkerObservationReport::Snapshot(Box::new(WireSnapshot {
            panes,
            ..Default::default()
        })),
        false,
    )
    .await;

    *terminal.0.lock().unwrap() = Some(initial);
    let mut reported = Vec::new();
    for sequence in 2..=4 {
        let ObservationPayload::PaneUpdated(pane) = next_mixed_report(&mut reports).await else {
            panic!("the late Herdr snapshot must first publish its panes");
        };
        reported.push(pane.pane_id.clone());
        send(sequence, WorkerObservationReport::PaneUpdated(pane), false).await;
    }
    reported.sort_unstable();
    assert_eq!(reported, ["closing", "lead", "old-pane"]);
    let ObservationPayload::Snapshot(mut panes) = next_mixed_report(&mut reports).await else {
        panic!("late Herdr must publish a complete layout");
    };
    assert!(
        panes
            .iter()
            .any(|pane| pane.window_id.as_deref() == Some("closing-window"))
    );
    panes.push(native_pane);
    send(
        5,
        WorkerObservationReport::Snapshot(Box::new(WireSnapshot {
            panes,
            ..Default::default()
        })),
        false,
    )
    .await;

    plugin
        .send((
            ObservationChange::PaneRemoved(TargetId("old-pane".into())),
            true,
        ))
        .await
        .unwrap();
    plugin
        .send((
            ObservationChange::PaneUpdated(pane("new-pane", "moving")),
            false,
        ))
        .await
        .unwrap();
    let ObservationPayload::PaneRemoved(removed) = next_mixed_report(&mut reports).await else {
        panic!("the old pane must be removed first");
    };
    send(6, WorkerObservationReport::PaneRemovedId(removed), false).await;
    send(
        7,
        WorkerObservationReport::PaneRemovedId("tty:mixed-fixture".into()),
        true,
    )
    .await;
    assert_eq!(receive_notice(&mut subscription).await, "Closed native");
    let ObservationPayload::PaneUpdated(moved) = next_mixed_report(&mut reports).await else {
        panic!("the move must be applied before the full Snapshot");
    };
    assert_eq!(moved.pane_id, "new-pane");
    send(8, WorkerObservationReport::PaneUpdated(moved), false).await;
    let ObservationPayload::Snapshot(panes) = next_mixed_report(&mut reports).await else {
        panic!("the completed move must have a full Snapshot");
    };
    assert!(
        panes
            .iter()
            .any(|pane| pane.window_id.as_deref() == Some("moving-window"))
    );
    send(
        9,
        WorkerObservationReport::Snapshot(Box::new(WireSnapshot {
            panes,
            ..Default::default()
        })),
        false,
    )
    .await;

    plugin
        .send((
            ObservationChange::PaneRemoved(TargetId("closing".into())),
            false,
        ))
        .await
        .unwrap();
    let ObservationPayload::PaneRemoved(removed) = next_mixed_report(&mut reports).await else {
        panic!("the closed Herdr pane must be removed");
    };
    send(10, WorkerObservationReport::PaneRemovedId(removed), false).await;
    let ObservationPayload::Snapshot(panes) = next_mixed_report(&mut reports).await else {
        panic!("the closed Herdr window must be reported in a full Snapshot");
    };
    let snapshot = Box::new(WireSnapshot {
        panes,
        ..Default::default()
    });
    send(
        11,
        WorkerObservationReport::Snapshot(snapshot.clone()),
        false,
    )
    .await;
    assert_eq!(receive_notice(&mut subscription).await, "Closed closing");
    send(12, WorkerObservationReport::Snapshot(snapshot), false).await;
    let status = lifecycle
        .read_status(
            &RunPrincipal::Operator {
                operator_id: owner.into(),
            },
            &run,
        )
        .await
        .unwrap();
    assert_eq!(status.window_notices.len(), 2);
    drop(plugin);
    let mut withdrawn = Vec::new();
    for sequence in 13..=14 {
        let ObservationPayload::PaneRemoved(target) = next_mixed_report(&mut reports).await else {
            panic!("disconnecting Herdr must withdraw only its pane observations");
        };
        withdrawn.push(target.clone());
        send(
            sequence,
            WorkerObservationReport::PaneRemovedId(target),
            false,
        )
        .await;
    }
    withdrawn.sort_unstable();
    assert_eq!(withdrawn, ["lead", "new-pane"]);
    let status = lifecycle
        .read_status(
            &RunPrincipal::Operator {
                operator_id: owner.into(),
            },
            &run,
        )
        .await
        .unwrap();
    assert_eq!(status.window_notices.len(), 2);
    stop_server(server).await;
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn next_mixed_report(
    reports: &mut azami_worker::ObservationReports,
) -> azami_worker::ObservationPayload {
    tokio::time::timeout(Duration::from_secs(3), reports.next_report())
        .await
        .expect("the mixed host must publish the next observation")
        .unwrap()
        .payload
}

const DELIVERY: &str = "receipt-recovery-delivery";
const RECEIPT_COMMAND: &str = "receipt-recovery-command";
const SESSION: &str = "receipt-recovery-session";
const RPC_DEADLINE_MS: u64 = 10_000;

#[cfg(target_os = "linux")]
#[tokio::test]
async fn foreground_owned_caller_cannot_write_after_relay_loss() {
    use std::{fs, io::Write as _, os::unix::fs::symlink, process::Stdio};
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixStream,
        process::Command,
        time::{sleep, timeout},
    };

    let directory = tempfile::tempdir_in("/tmp").unwrap();
    let root = directory.path();
    let ledger = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(ledger.path(), None).await;
    let config = server_config(root.join("server.toml"), &database_url, &listeners);
    let server = listeners.start(&config).await;
    fixture_operator::FixtureOperator::register(&database_url, &origin, "test-operator").await;
    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    CredentialStore::new(Some(root.join(".local/share/azami/credentials")), OsKeyring)
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
    // Start the enrolled Worker directly. This fixture exercises a foreground
    // relay and has no managed user service.
    let origin_path = azami_config::worker_origin_path(None, Some(root)).unwrap();
    azami_config::save_worker_origin(&origin_path, &origin).unwrap();
    let cli = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .env_clear()
            .env("HOME", root)
            .env("XDG_RUNTIME_DIR", root)
            .env("AZAMI_SERVER_URL", &origin)
            .kill_on_drop(true);
        command
    };
    let log = std::fs::File::create(root.join("worker.log")).unwrap();
    let mut worker = cli()
        .args(["worker", "start"])
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    let relay = root.join("azami-hooks/owned.sock");
    let probe = || async {
        timeout(Duration::from_millis(500), async {
            let mut socket = UnixStream::connect(&relay).await.ok()?;
            let request = br#"{"kind":"probe"}"#;
            socket
                .write_u16(request.len().try_into().unwrap())
                .await
                .ok()?;
            socket.write_all(request).await.ok()?;
            (socket.read_u8().await.ok()? == 1).then_some(())?;
            let length = socket.read_u16().await.ok()?;
            let mut generation = vec![0; usize::from(length)];
            socket.read_exact(&mut generation).await.ok()?;
            (!generation.is_empty() && socket.read_u8().await.ok()? == 1).then_some(())
        })
        .await
        .ok()
        .flatten()
    };
    let ready = timeout(Duration::from_secs(10), async {
        while probe().await.is_none() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        ready.is_ok(),
        "{}",
        std::fs::read_to_string(root.join("worker.log")).unwrap()
    );

    // The native image is the shell itself. Its app-server script starts the
    // real MCP peer and invokes the CLI as descendants of the same provider.
    symlink("/bin/sh", root.join("codex")).unwrap();
    fs::write(root.join("app-server"), r#"
cd "$FIXTURE_ROOT" || exit 1
exec 3<>operations 4<>mcp-input
"$FIXTURE_AZAMI" --azami-owned-mcp <&4 >mcp-output 2>mcp-error &
tool=$!
(
    while IFS= read -r operation <&3; do
        case "$operation" in
            targets) set -- pane list ;;
            create)
                IFS= read -r target < target
                set -- team create relay-fixture --command-id relay-fixture --formation formation.toml --seat "lead=leader@$target"
                ;;
            before-loss|after-loss)
                IFS= read -r team < team
                set -- team rename "$team" --name "$operation" --command-id "$operation"
                ;;
            *) exit 1 ;;
        esac
        "$FIXTURE_AZAMI" --lang en --json "$@" >"$operation.out" 2>"$operation.err"
        printf '%s\n' "$?" >"$operation.done"
    done
) &
commands=$!
trap 'kill "$tool" "$commands" 2>/dev/null || :' EXIT
while IFS= read -r request; do
    case "$request" in
        *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
        *'"method":"initialized"'*) ;;
        *'"method":"thread/start"'*) printf '%s\n' '{"id":2,"result":{"thread":{"id":"relay-fixture-thread"}}}' ;;
        *'"method":"mcpServerStatus/list"'*)
            printf '%s\n' '{"id":3,"result":{"data":[{"name":"azami_member","tools":{"task_list":{},"task_result":{}}}]}}'
            ;;
        *'"method":"turn/start"'*)
            # The coordinator receives the notice that its Team is ready.
            id=${request#*\"id\":}
            id=${id%%,*}
            printf '{"id":%s,"result":{"turn":{"id":"relay-fixture-turn"}}}\n' "$id"
            printf '%s\n' '{"method":"turn/completed","params":{"threadId":"relay-fixture-thread","turn":{"id":"relay-fixture-turn"}}}'
            ;;
        *) exit 1 ;;
    esac
done
"#).unwrap();
    fs::write(
        root.join("formation.toml"),
        "version=1\nid='relay-fixture'\ncoordinator='lead'\n[[roles]]\nid='lead'\n",
    )
    .unwrap();
    assert!(
        Command::new("/usr/bin/mkfifo")
            .current_dir(root)
            .args(["operations", "mcp-input"])
            .status()
            .await
            .unwrap()
            .success()
    );
    let mut operations = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("operations"))
        .unwrap();
    let log = fs::File::create(root.join("owner.log")).unwrap();
    // Select the Team this fixture will create to use the interactive owned launcher.
    let mut owner = Command::new("/usr/bin/script")
        .args([
            "-q",
            "-e",
            "-c",
            r#"exec "$FIXTURE_AZAMI" --lang en agent create codex --team run:relay-fixture"#,
            "/dev/null",
        ])
        .current_dir(root)
        .env_clear()
        .env("HOME", root)
        .env("XDG_RUNTIME_DIR", root)
        .env(
            "PATH",
            std::env::join_paths([root, Path::new("/usr/bin"), Path::new("/bin")]).unwrap(),
        )
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm")
        .env("FIXTURE_ROOT", root)
        .env("FIXTURE_AZAMI", env!("CARGO_BIN_EXE_azami"))
        .stdin(Stdio::piped())
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let log = || fs::read_to_string(root.join("owner.log")).unwrap_or_default();
    timeout(Duration::from_secs(15), async {
        while !log().contains("Codex conversation ready.") {
            assert!(owner.try_wait().unwrap().is_none(), "{}", log());
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{}", log()));
    let mut invoke = async |operation: &str| {
        writeln!(operations, "{operation}").unwrap();
        let exit = timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(done) = fs::read_to_string(root.join(format!("{operation}.done")))
                    && let Ok(exit) = done.trim().parse::<u8>()
                {
                    break exit;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{operation}: {}", log()));
        let suffix = if exit == 0 { "out" } else { "err" };
        let bytes = fs::read(root.join(format!("{operation}.{suffix}"))).unwrap();
        let response: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!("{operation}: {error}: {}", String::from_utf8_lossy(&bytes))
        });
        (exit, response)
    };
    let (exit, targets) = invoke("targets").await;
    assert_eq!(exit, 0, "{targets}");
    let [target] = targets["result"]["targets"].as_array().unwrap().as_slice() else {
        panic!("Expected one owned target: {targets}");
    };
    assert_eq!(target["is_self"], true);
    fs::write(
        root.join("target"),
        format!("{}\n", target["target_id"].as_str().unwrap()),
    )
    .unwrap();
    let (exit, team) = invoke("create").await;
    assert_eq!(exit, 0, "{team}");
    fs::write(
        root.join("team"),
        format!("{}\n", team["result"]["team_id"].as_str().unwrap()),
    )
    .unwrap();
    let (exit, renamed) = invoke("before-loss").await;
    assert_eq!(exit, 0, "{renamed}");
    let storage = Storage::connect(&database_url).await.unwrap();
    let before = azami_storage::test_fixtures::fixture_ledger_write_counts(&storage)
        .await
        .unwrap();

    fs::remove_file(&relay).unwrap();
    let (exit, refusal) = invoke("after-loss").await;
    assert_ne!(exit, 0, "{refusal}");
    assert!(refusal.get("code").is_some(), "{refusal}");
    assert_eq!(
        azami_storage::test_fixtures::fixture_ledger_write_counts(&storage)
            .await
            .unwrap(),
        before
    );
    assert!(worker.try_wait().unwrap().is_none());
    assert!(owner.try_wait().unwrap().is_none());
    owner
        .stdin
        .take()
        .unwrap()
        .write_all(b"/exit\r")
        .await
        .unwrap();
    assert!(
        timeout(Duration::from_secs(10), owner.wait())
            .await
            .unwrap()
            .unwrap()
            .success(),
        "{}",
        log()
    );
    worker.kill().await.unwrap();
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[derive(Clone, Copy)]
enum Recovery {
    Disconnect,
    ServerRestart,
    WorkerRestart,
    CompatibleReplacement,
}

#[tokio::test]
async fn receipt_replay_survives_disconnect() {
    verify_receipt_recovery(Recovery::Disconnect).await;
}

#[tokio::test]
async fn receipt_replay_survives_server_restart() {
    verify_receipt_recovery(Recovery::ServerRestart).await;
}

#[tokio::test]
async fn receipt_replay_survives_worker_restart() {
    verify_receipt_recovery(Recovery::WorkerRestart).await;
}

#[tokio::test]
async fn receipt_replay_survives_compatible_replacement() {
    verify_receipt_recovery(Recovery::CompatibleReplacement).await;
}

#[tokio::test]
async fn worker_cutover_proceeds_with_only_closed_task_reservations() {
    use azami_client::{WorkerRetirementAction, WorkerRetirementRefusal};

    let root = tempfile::tempdir().unwrap();
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(root.path(), None).await;
    let config = server_config(root.path().join("server.toml"), &database_url, &listeners);
    let server = listeners.start(&config).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let node = enrollment.node_id;
    let run = RunId("closed-reservation-cutover".into());
    seed_delivery(&database_url, &run, &node).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers();
    let worker = client
        .connect_input_worker(handshake(), false)
        .await
        .unwrap();
    let subscription = worker.subscribe_deliveries().await.unwrap();
    let storage = Arc::new(Storage::connect(&database_url).await.unwrap());
    let delivery = DeliveryId(DELIVERY.into());
    let task = TaskId(format!("assignment:{DELIVERY}"));
    let reservation = storage
        .append_run_command(&[NewLedgerEvent {
            event_id: "cutover-reserve".into(),
            occurred_at: 4,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(node.clone()),
            command_id: Some("cutover-reserve".into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::ReserveDeliveryOffer {
                    delivery: delivery.clone(),
                    generation: worker.generation().into(),
                },
            },
        }])
        .await
        .unwrap();
    assert!(reservation.projection.delivery_is_pending(&delivery));
    assert!(
        reservation
            .projection
            .delivery_reoffer_target(&delivery)
            .is_none()
    );

    #[cfg(unix)]
    {
        worker
            .retire_delivery_generation("activation", WorkerRetirementAction::Pause)
            .await
            .unwrap();
        assert_eq!(
            worker
                .retire_delivery_generation("activation", WorkerRetirementAction::Seal)
                .await,
            Err(ClientError::WorkerRetirement(
                WorkerRetirementRefusal::PendingEvidence
            )),
            "the open Task's pending reservation must still block retirement"
        );
    }
    #[cfg(not(unix))]
    assert_eq!(
        worker
            .retire_delivery_generation("activation", WorkerRetirementAction::Pause)
            .await,
        Err(ClientError::WorkerRetirement(
            WorkerRetirementRefusal::Unsupported
        ))
    );
    let retirement_ready =
        || storage.delivery_retirement_ready(&node, worker.generation(), || Ok(()));
    assert!(!retirement_ready().await.unwrap());

    let principal = RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        member: MemberId("member".into()),
        role: RoleId("coordinator".into()),
        binding: SeatBinding {
            window_id: None,
            node_id: node.clone(),
            pane_id: "pane".into(),
            session_id: SESSION.into(),
        },
    };
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    lifecycle
        .report_with_body(
            &RunCommand {
                run: &run,
                command_id: "cutover-result",
                occurred_at: 5,
            },
            &principal,
            &task,
            ReportId("cutover-result".into()),
            ReportKind::Result,
            "Completed before the cutover.",
        )
        .await
        .unwrap();
    let closed = lifecycle
        .close_task(
            &RunCommand {
                run: &run,
                command_id: "cutover-close",
                occurred_at: 6,
            },
            &principal,
            &task,
            |_, _, _, _| panic!("an unused reservation must not require input lease confirmation"),
        )
        .await
        .unwrap();
    assert!(closed.projection.task(&task).unwrap().is_closed());
    assert!(closed.projection.delivery_is_pending(&delivery));
    let before_cutover = storage.read_run_events(&run).await.unwrap();
    assert!(retirement_ready().await.unwrap());

    #[cfg(unix)]
    worker
        .retire_delivery_generation("activation", WorkerRetirementAction::Seal)
        .await
        .unwrap();
    drop(subscription);
    wait_for_disconnect(&worker).await;
    let replacement = client.connect_worker(handshake()).await.unwrap();
    assert_eq!(replacement.node_id(), node);
    assert_ne!(replacement.generation(), worker.generation());
    let replacement_subscription = replacement.subscribe_deliveries().await.unwrap();
    assert_eq!(storage.read_run_events(&run).await.unwrap(), before_cutover);

    drop(replacement_subscription);
    stop_server(server).await;
}

#[cfg(unix)]
#[tokio::test]
async fn accepted_hook_receipt_recovers_after_server_and_worker_replacement() {
    Box::pin(verify_accepted_hook_receipt_recovery(None)).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_accepted_hook_receipt_recovers_after_server_and_worker_replacement() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    Box::pin(verify_accepted_hook_receipt_recovery(Some(url))).await;
}

#[cfg(unix)]
async fn verify_accepted_hook_receipt_recovery(database_url: Option<&str>) {
    use azami_client::BindDeliverySessionRequest;
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt as _;

    let root = tempfile::tempdir().unwrap();
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let home = root.path().join("home");
    let codex_home = root.path().join("codex");
    let installation = tokio::process::Command::new(receipt_server_binary())
        .args(["hooks", "install"])
        .env_clear()
        .env("HOME", &home)
        .env("CLAUDE_CONFIG_DIR", root.path().join("claude"))
        .env("CODEX_HOME", &codex_home)
        .env("XDG_RUNTIME_DIR", runtime.path())
        .output()
        .await
        .unwrap();
    assert!(installation.status.success(), "{installation:?}");
    let hooks = std::fs::read_to_string(codex_home.join("hooks.json")).unwrap();
    let command = hooks
        .split_once(r#""command": ""#)
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("the isolated Codex configuration must contain its installed hook");
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(root.path(), database_url).await;
    let initial = server_config(root.path().join("initial.toml"), &database_url, &listeners);
    let replacement = server_config(
        root.path().join("replacement.toml"),
        &database_url,
        &listeners,
    );
    drop(listeners);
    let server = ReceiptServerProcess::start(receipt_server_binary(), &initial).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let runs = [
        (RunId("accepted-hook-replacement-run".into()), DELIVERY),
        (
            RunId("other-accepted-hook-replacement-run".into()),
            "other-receipt-recovery-delivery",
        ),
    ];
    for (run, delivery) in &runs {
        seed_delivery_with_id(&database_url, run, &enrollment.node_id, delivery).await;
    }
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    let credentials = root.path().join("credentials");
    CredentialStore::new(Some(credentials.clone()), OsKeyring)
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
    let client = load_worker(&target, &credentials);
    let worker = client.connect_worker(handshake()).await.unwrap();
    let stream = worker.subscribe_deliveries().await.unwrap();
    let storage = Storage::connect(&database_url).await.unwrap();
    let native_session = "fixture-hook-session";
    let correlation_token = "a".repeat(64);
    // SHA-256 of the fixture's 64-byte correlation token.
    let token_digest = vec![
        0xff, 0xe0, 0x54, 0xfe, 0x7a, 0xe0, 0xcb, 0x6d, 0xc6, 0x5c, 0x3a, 0xf9, 0xb6, 0x1d, 0x52,
        0x09, 0xf4, 0x39, 0x85, 0x1d, 0xb4, 0x3d, 0x0b, 0xa5, 0x99, 0x73, 0x37, 0xdf, 0x15, 0x46,
        0x68, 0xeb,
    ];
    for (run, delivery) in &runs {
        admit_fixture_hook_input(
            &storage,
            run,
            &worker,
            BindDeliverySessionRequest {
                command_id: format!("replacement-test-bind:{delivery}"),
                delivery_id: (*delivery).into(),
                session_id: fixture_session(delivery),
                native_session_id: Some(native_session.into()),
                token_digest: token_digest.clone(),
                ..Default::default()
            },
        )
        .await;
    }
    use azami_worker::hook_receipts::{
        Listener, ReceiptIntake, ReceiptStore, run_connection_with_persistent_receipts,
    };
    let listener = Listener::bind(&runtime.path().join("azami-hooks/receipt.sock")).unwrap();
    let mut store = ReceiptStore::open(root.path(), &origin).unwrap();
    store.select_node(worker.node_id()).unwrap();
    let _ = server.stop().await;
    drop(stream);
    drop(worker);

    // The isolated App Server lacks the Worker's XDG_RUNTIME_DIR. Both
    // installed hook invocations must reach the listening Worker anyway.
    let (received, mut observed) = tokio::sync::mpsc::unbounded_channel();
    let wait_for_intake = async {
        for (_, delivery) in &runs {
            let mut hook = tokio::process::Command::new("/bin/sh")
                .args(["-c", command])
                .env_clear()
                .env("HOME", &home)
                .env("CODEX_HOME", &codex_home)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            let prompt = format!(
                r#"{{"hook_event_name":"UserPromptSubmit","session_id":"{native_session}","prompt":"fixture body\n\n[azami-delivery:v1 {delivery} {correlation_token}]"}}"#
            );
            hook.stdin
                .take()
                .unwrap()
                .write_all(prompt.as_bytes())
                .await
                .unwrap();
            let output = hook.wait_with_output().await.unwrap();
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                observed.try_recv().as_deref(),
                Ok(*delivery),
                "the installed hook must reach the Worker without inheriting XDG_RUNTIME_DIR"
            );
            assert!(!codex_home.join("azami-hook-receipt-error.log").exists());
        }
    };
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    {
        let first_worker = run_connection_with_persistent_receipts(
            &client,
            store,
            timing,
            None,
            std::future::pending(),
            async |_, _, offer| {
                assert_ne!(
                    offer.action.as_known(),
                    Some(azami_client::DeliveryAction::HandOff)
                );
                Ok(())
            },
            async || {
                let (request, peer) = listener
                    .receive_for_ack(Duration::from_secs(2))
                    .await
                    .unwrap();
                let receipt = request.receipt.as_option().unwrap();
                assert_eq!(
                    request.command_id,
                    format!("hook-turn-started:{}", receipt.delivery_id)
                );
                let evidence = request.hook_evidence.as_option().unwrap();
                assert_eq!(evidence.session_id, native_session);
                assert_eq!(evidence.token_digest, token_digest);
                received.send(receipt.delivery_id.clone()).unwrap();
                Ok(ReceiptIntake::from_peer(request, peer))
            },
        );
        tokio::select! {
            result = first_worker => panic!("original Worker stopped: {result:?}"),
            result = tokio::time::timeout(Duration::from_secs(5), wait_for_intake) => {
                result.expect("Worker must durably acknowledge both Receipts during the outage");
            }
        }
    }
    for (run, delivery) in &runs {
        assert!(
            receipt_events_for(&database_url, run, delivery)
                .await
                .is_empty()
        );
    }

    let server = ReceiptServerProcess::start(receipt_server_binary(), &replacement).await;
    let client = load_worker(&target, &credentials);
    let (shutdown, shutdown_signal) = oneshot::channel();
    let store = ReceiptStore::open(root.path(), &origin).unwrap();
    let second_worker = run_connection_with_persistent_receipts(
        &client,
        store,
        timing,
        None,
        async {
            let _ = shutdown_signal.await;
        },
        async |_, _, offer| {
            assert_ne!(
                offer.action.as_known(),
                Some(azami_client::DeliveryAction::HandOff)
            );
            Ok(())
        },
        async || std::future::pending().await,
    );
    tokio::pin!(second_worker);
    let recovered = tokio::time::timeout(Duration::from_secs(5), async {
        for (run, delivery) in &runs {
            while receipt_events_for(&database_url, run, delivery)
                .await
                .is_empty()
            {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    });
    tokio::select! {
        result = &mut second_worker => panic!("replacement Worker stopped: {result:?}"),
        result = recovered => result.expect("replacement Worker must replay both accepted Receipts"),
    }
    shutdown.send(()).unwrap();
    second_worker.await.unwrap();
    for (run, delivery) in &runs {
        assert_eq!(
            receipt_events_for(&database_url, run, delivery).await.len(),
            1
        );
    }
    let _ = server.stop().await;
}

#[cfg(unix)]
#[tokio::test]
async fn running_worker_resubscribes_after_server_replacement() {
    verify_running_worker_replacement(None, false).await;
}

#[cfg(unix)]
#[tokio::test]
async fn running_worker_resubscribes_after_an_interrupted_subscription() {
    verify_running_worker_replacement(None, true).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_running_worker_resubscribes_after_server_replacement() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    verify_running_worker_replacement(Some(url), false).await;
}

#[cfg(unix)]
#[tokio::test]
async fn oversized_codex_payload_is_deferred_before_input() {
    verify_oversized_codex_payload(None).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_oversized_codex_payload_is_deferred_before_input() {
    if std::env::var_os("AZAMI_TEST_PAYLOAD_QUEUE_MARKER").is_some() {
        let url = azami_storage::test_postgres_url("AZAMI_TEST_PAYLOAD_DATABASE_URL").unwrap();
        verify_oversized_codex_payload(Some(&url)).await;
        return;
    }
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    verify_oversized_codex_payload(Some(url)).await;
}

#[cfg(unix)]
async fn verify_oversized_codex_payload(database_url: Option<&str>) {
    use azami_client::{CreateAssignmentRequest, MemberCredentialBinding, ReadInboxRequest};
    use azami_worker::{WorkerLifecycle, run_connection_with_worker_and_receipts_observed};
    // Keep both the Codex executable and daemon discovery inside the fixture.
    const QUEUE_MARKER: &str = "AZAMI_TEST_PAYLOAD_QUEUE_MARKER";
    let root = tempfile::tempdir().unwrap();
    let Some(marker) = std::env::var_os(QUEUE_MARKER) else {
        let case = if database_url.is_some() {
            "postgres_oversized_codex_payload_is_deferred_before_input"
        } else {
            "oversized_codex_payload_is_deferred_before_input"
        };
        let codex = root.path().join("codex");
        executable_fixture::write_executable(
            &codex,
            "#!/bin/sh\nif [ \"$2\" = --help ]; then printf '%s\\n' '--thread --message'; else : > \"$AZAMI_TEST_PAYLOAD_QUEUE_MARKER\"; fi\n",
            0o700,
        );
        let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", case, "--include-ignored", "--nocapture"])
            .env_clear()
            .env("HOME", root.path())
            .env("CODEX_HOME", root.path().join("codex-home"))
            .env("XDG_RUNTIME_DIR", root.path())
            .env("PATH", root.path())
            .env(QUEUE_MARKER, root.path().join("submitted"))
            .kill_on_drop(true);
        if let Some(url) = database_url {
            command
                .env("AZAMI_TEST_PAYLOAD_DATABASE_URL", url)
                .env("AZAMI_TEST_POSTGRES_DISPOSABLE", "1");
            if let Some(hostaddr) = std::env::var_os("PGHOSTADDR") {
                command.env("PGHOSTADDR", hostaddr);
            }
        }
        let output = command.output().await.unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    };

    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(root.path(), database_url).await;
    let config = server_config(root.path().join("server.toml"), &database_url, &listeners);
    let server = listeners.start(&config).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let run = RunId(format!("run:oversized-payload:{}", enrollment.node_id));
    let storage = Arc::new(Storage::connect(&database_url).await.unwrap());
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    seed_receipt_run(&lifecycle, &run, &enrollment.node_id, DELIVERY).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers();
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    let catalog =
        azami_worker::native_input::runtime_catalog(azami_cli::Language::English).unwrap();
    let (stop, stopped) = oneshot::channel();
    let snapshot_accepted = tokio::sync::Notify::new();
    let (handled, mut handled_offers) = tokio::sync::mpsc::unbounded_channel();
    // Keep the reconnect state out of the shared test future's stack.
    let worker = Box::pin(run_connection_with_worker_and_receipts_observed(
        &client,
        timing,
        Some(Box::new(ReplacementFixtureHost)),
        (
            async {
                let _ = stopped.await;
            },
            |event| {
                if event == WorkerLifecycle::SnapshotAccepted {
                    snapshot_accepted.notify_one();
                }
            },
        ),
        async |worker, gate, offer| {
            let action = offer.action.as_known();
            azami_worker::native_input::handle_offer(
                &CodexPayloadFixtureHost,
                &catalog,
                worker,
                gate,
                offer,
                Duration::from_secs(5),
            )
            .await?;
            handled.send(action).unwrap();
            Ok(())
        },
        async || std::future::pending().await,
    ));
    let exercise = async {
        // Task creation during the initial observation gap uses recovery.
        // This fixture exercises the initial fenced offer and its deferral Event.
        snapshot_accepted.notified().await;
        let binding = MemberCredentialBinding {
            run_id: run.0.clone(),
            member_id: "member".into(),
            pane_id: "pane".into(),
            session_id: SESSION.into(),
            ..Default::default()
        };
        let request = CreateAssignmentRequest {
            command_id: format!("{}:assign", run.0),
            run_id: run.0.clone(),
            member_id: "member".into(),
            summary: "x".repeat(131_000),
            acceptance_criteria: vec!["Read the Assignment from inbox".into()],
            ..Default::default()
        };
        use azami_client::formation_entry::execute_formation_entry_response::Result as Reply;
        let prepared = client
            .clone()
            .prepare_formation_entry(replacement_fixture_task_prepare(&binding, &request))
            .await
            .unwrap()
            .expect("shared Formation entry is required");
        let Reply::CreatedTask(assigned) = prepared.execute(request.into()).await.unwrap() else {
            panic!("expected the Task creation reply");
        };
        assert_eq!(
            handled_offers
                .recv()
                .await
                .expect("the Worker handles the offer"),
            Some(azami_client::DeliveryAction::FencedHandOff)
        );
        let events = storage.read_run_events(&run).await.unwrap();
        assert!(
            !events.iter().any(|event| matches!(
                event.entry.event.transition,
                RunTransition::BindDeliverySession { .. }
                    | RunTransition::AdmitDeliveryInput { .. }
            )),
            "the oversized Delivery must be rejected before binding or input admission"
        );
        assert!(
            events.iter().any(|event| {
                event.schema_version == 2
                    && matches!(
                        event.entry.event.transition,
                        RunTransition::DeferDelivery {
                            reason: azami_formation::DeliveryDeferralReason::PayloadTooLarge,
                            ..
                        }
                    )
            }),
            "the Ledger must record the payload-size reason in its versioned event. Recorded deferrals: {:?}",
            events
                .iter()
                .filter_map(|event| match &event.entry.event.transition {
                    RunTransition::DeferDelivery { reason, .. } => {
                        Some((event.schema_version, reason))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        );
        assert!(!Path::new(&marker).exists(), "queue input must not start");

        let exchange = client.member_credential_exchange().await.unwrap();
        let prepared = exchange
            .prepare_member_credential(binding.clone())
            .await
            .unwrap();
        let credential = exchange
            .exchange_member_credential(binding.clone(), prepared)
            .await
            .unwrap();
        let member = Client::new(&origin, RPC_DEADLINE_MS, credential).unwrap();
        let inbox = member
            .read_inbox(ReadInboxRequest {
                run_id: run.0.clone(),
                member_id: "member".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(inbox.entries.iter().any(|entry| {
            entry.assignment_id == assigned.assignment_id && entry.summary == "x".repeat(131_000)
        }));
        assert!(inbox.entries.iter().any(|entry| {
            entry.delivery_deferral.as_option().is_some_and(|notice| {
                notice.reason.as_known()
                    == Some(azami_client::DeliveryDeferralReason::PayloadTooLarge)
            })
        }));

        use azami_client::formation_entry::{
            Intent, PrepareFormationEntryRequest, execute_formation_entry_response::Result,
        };

        let intent = Intent::TeamShow;
        let prepared = client
            .clone()
            .prepare_formation_entry(PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: run.0.clone(),
                pane_id: binding.pane_id,
                session_id: binding.session_id,
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .await
            .unwrap()
            .unwrap();
        let response = prepared
            .execute(
                azami_client::ReadRunStatusRequest {
                    run_id: run.0.clone(),
                    ..Default::default()
                }
                .into(),
            )
            .await
            .unwrap();
        let Result::Statuses(statuses) = response else {
            panic!("expected the verified coordinator's Team status: {response:?}");
        };
        let [status] = statuses.contexts.try_into().unwrap();
        let actor = azami_cli::MemberArgs {
            run: run.0.clone(),
            as_member: "member".into(),
        };

        for (language, json, expected) in [
            (azami_cli::Language::English, false, "Shorten the body"),
            (
                azami_cli::Language::Japanese,
                false,
                "本文を短くしてください",
            ),
            (
                azami_cli::Language::English,
                true,
                r#""reason_code":"payload_too_large""#,
            ),
        ] {
            let mut output = Vec::new();
            azami_cli::write_prepared_member_status(
                &origin,
                &actor,
                status.clone(),
                &mut output,
                json,
                language,
            )
            .unwrap();
            let text = String::from_utf8(output).unwrap();
            assert!(text.contains(expected), "{text}");
            assert!(text.contains("azami task list --help"), "{text}");
            // The deferral recommends Task list. The independent Member
            // overview may offer pane inventory inspection.
            let deferral = if json {
                let output: serde_json::Value = serde_json::from_str(&text).unwrap();
                output["result"]["latest_delivery_deferral"].to_string()
            } else {
                text.split("Below: all seated Members in this Team")
                    .next()
                    .unwrap()
                    .split("以下はこのTeamのMember全員")
                    .next()
                    .unwrap()
                    .to_owned()
            };
            assert!(!deferral.contains("azami pane list"), "{deferral}");
            assert!(deferral.contains("azami task list"), "{deferral}");
            assert!(!deferral.contains("inbox"), "{deferral}");
        }
        stop.send(()).unwrap();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(worker, exercise)
    })
    .await
    .expect("the payload fixture must complete");
    result.unwrap();
    server.abort();
}

#[cfg(unix)]
#[tokio::test]
async fn observation_loss_at_begin_input_recovers_on_the_same_worker() {
    verify_begin_input_recovery(None, BeginInputCase::ObservationLoss).await;
}

#[cfg(unix)]
#[tokio::test]
async fn retirement_pause_at_begin_input_recovers_on_the_same_worker() {
    verify_begin_input_recovery(None, BeginInputCase::Retirement).await;
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_retirement_pause_at_begin_input_recovers_on_the_same_worker() {
    if std::env::var_os("AZAMI_TEST_RECOVERED_QUEUE_INPUT").is_some() {
        let url = azami_storage::test_postgres_url("AZAMI_TEST_RECOVERY_DATABASE_URL").unwrap();
        verify_begin_input_recovery(Some(&url), BeginInputCase::Retirement).await;
        return;
    }
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    verify_begin_input_recovery(Some(url), BeginInputCase::Retirement).await;
}

#[cfg(unix)]
#[tokio::test]
async fn codex_queue_ack_remains_unconfirmed_when_its_hook_receipt_is_rejected() {
    verify_begin_input_recovery(None, BeginInputCase::RejectedHook).await;
}

#[cfg(unix)]
enum BeginInputCase {
    ObservationLoss,
    Retirement,
    RejectedHook,
}

#[cfg(unix)]
async fn verify_begin_input_recovery(database_url: Option<&str>, case: BeginInputCase) {
    use azami_client::{
        CreateAssignmentRequest, DeliveryAction, DeliveryHookEvidence, DeliveryReceipt,
        MemberCredentialBinding, ObservedPane, ObservedSession, ReceiptSource, ReceiptStage,
        RecordDeliveryReceiptRequest, WorkerObservationOutcome, WorkerObservationReport,
        WorkerRetirementAction,
    };
    use azami_formation::DeliveryDeferralReason;
    use sha2::{Digest as _, Sha256};
    const MARKER: &str = "AZAMI_TEST_RECOVERED_QUEUE_INPUT";
    const SUMMARY: &str = "Check recovery after input refusal";
    let retirement = matches!(case, BeginInputCase::Retirement);
    let reject_hook = matches!(case, BeginInputCase::RejectedHook);
    let root = tempfile::tempdir().unwrap();
    let Some(marker) = std::env::var_os(MARKER) else {
        let codex = root.path().join("codex");
        executable_fixture::write_executable(
            &codex,
            r#"#!/bin/sh
if [ "$2" = --help ]; then printf '%s\n' '--thread --message'; exit; fi
case "$#:$1:$2:$3" in
  2:app-server:--stdio:|4:app-server:proxy:--sock) ;;
  *) exit 1 ;;
esac
IFS= read -r initialize || exit 1
printf '%s\n' '{"id":1,"result":{}}'
IFS= read -r initialized || exit 1
IFS= read -r request || exit 1
printf '%s\n' "$request" >> "$AZAMI_TEST_RECOVERED_QUEUE_INPUT"
printf '%s\n' '{"id":2,"result":{}}'
"#,
            0o700,
        );
        let test = match (database_url.is_some(), case) {
            (true, _) => "postgres_retirement_pause_at_begin_input_recovers_on_the_same_worker",
            (false, BeginInputCase::Retirement) => {
                "retirement_pause_at_begin_input_recovers_on_the_same_worker"
            }
            (false, BeginInputCase::ObservationLoss) => {
                "observation_loss_at_begin_input_recovers_on_the_same_worker"
            }
            (false, BeginInputCase::RejectedHook) => {
                "codex_queue_ack_remains_unconfirmed_when_its_hook_receipt_is_rejected"
            }
        };
        let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", test, "--include-ignored", "--nocapture"])
            .env("PATH", root.path())
            .env("CODEX_HOME", root.path())
            .env(MARKER, root.path().join("submitted"))
            .kill_on_drop(true);
        if let Some(url) = database_url {
            command.env("AZAMI_TEST_RECOVERY_DATABASE_URL", url);
        }
        let output = command.output().await.unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    };
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(root.path(), database_url).await;
    let config = server_config(root.path().join("server.toml"), &database_url, &listeners);
    let server = listeners.start(&config).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let run = RunId(format!("run:begin-input-recovery:{}", enrollment.node_id));
    let storage = Arc::new(Storage::connect(&database_url).await.unwrap());
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    seed_receipt_run(&lifecycle, &run, &enrollment.node_id, DELIVERY).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers();
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    let catalog =
        azami_worker::native_input::runtime_catalog(azami_cli::Language::English).unwrap();
    let (stop, stopped) = oneshot::channel();
    let (completed, received) = oneshot::channel();
    let completed = std::sync::Mutex::new(Some(completed));
    let original = std::sync::Mutex::new(None);
    let mut worker = Box::pin(azami_worker::run_connection_with_worker_and_receipts(
        &client,
        timing,
        Some(Box::new(ReplacementFixtureHost)),
        async {
            let _ = stopped.await;
        },
        async |worker, gate, offer| {
            let action = offer.action.as_known().unwrap();
            let id = offer.delivery_id.clone();
            let first = action == DeliveryAction::FencedHandOff && {
                let mut original = original.lock().unwrap();
                if original.is_none() {
                    *original = Some((id.clone(), worker.generation().to_owned()));
                    true
                } else {
                    false
                }
            };
            let publish = async |sequence, session: Option<ObservedSession>| {
                assert_eq!(
                    worker
                        .report_observations(
                            sequence,
                            WorkerObservationReport::PaneUpdated(Box::new(ObservedPane {
                                pane_id: "pane".into(),
                                session: session.into(),
                                ..Default::default()
                            }))
                        )
                        .await
                        .unwrap(),
                    WorkerObservationOutcome::Accepted
                );
            };
            if first {
                if retirement {
                    worker
                        .retire_delivery_generation(
                            "test-retirement",
                            WorkerRetirementAction::Pause,
                        )
                        .await
                        .unwrap();
                } else {
                    publish(2, None).await;
                }
            }
            azami_worker::native_input::handle_offer(
                &CodexPayloadFixtureHost,
                &catalog,
                worker,
                gate,
                offer,
                Duration::from_secs(5),
            )
            .await?;
            if first {
                assert!(!Path::new(&marker).exists());
                let events = storage.read_run_events(&run).await.unwrap();
                let expected = if retirement {
                    DeliveryDeferralReason::WorkerMaintenance
                } else {
                    DeliveryDeferralReason::ObservationUnavailable
                };
                assert!(
                    events
                        .iter()
                        .any(|row| matches!(&row.entry.event.transition,
                    RunTransition::DeferDelivery { delivery, reason, .. }
                    if delivery.0 == id && *reason == expected))
                );
                assert!(!events.iter().any(|row| matches!(
                    row.entry.event.transition,
                    RunTransition::AdmitDeliveryInput { .. }
                )));
                if retirement {
                    worker
                        .retire_delivery_generation(
                            "test-retirement",
                            WorkerRetirementAction::Release,
                        )
                        .await
                        .unwrap();
                } else {
                    publish(
                        3,
                        Some(ObservedSession {
                            session_id: SESSION.into(),
                            ..Default::default()
                        }),
                    )
                    .await;
                }
            } else if action == DeliveryAction::FencedHandOff {
                let (original, generation) = original.lock().unwrap().clone().unwrap();
                assert_ne!(id, original);
                assert_eq!(worker.generation(), generation);
                let line = std::fs::read_to_string(&marker).unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let text = request["params"]["input"][0]["text"].as_str().unwrap();
                assert_eq!(text.matches(SUMMARY).count(), 1);
                let frame = azami_message::DeliveryFrame::parse(text).unwrap();
                assert_eq!(frame.delivery_id().len(), 8);
                assert_eq!(frame.delivery_id(), frame.correlation_token());
                assert_eq!(request["method"], "thread/queue/add");
                let hook_session = if reject_hook {
                    "00000000-0000-4000-8000-000000000002"
                } else {
                    "00000000-0000-4000-8000-000000000001"
                };
                let receipt = worker
                    .record_delivery_receipt(RecordDeliveryReceiptRequest {
                        command_id: "recovered-observation-receipt".into(),
                        receipt: DeliveryReceipt {
                            delivery_id: frame.delivery_id().to_owned(),
                            stage: ReceiptStage::TurnStarted.into(),
                            source: ReceiptSource::AgentHook.into(),
                            ..Default::default()
                        }
                        .into(),
                        hook_evidence: DeliveryHookEvidence {
                            session_id: hook_session.into(),
                            token_digest: Sha256::digest(frame.correlation_token().as_bytes())
                                .to_vec(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    })
                    .await;
                let receipt_event = if reject_hook {
                    assert_eq!(
                        receipt.unwrap_err().code(),
                        "delivery_receipt_evidence_invalid"
                    );
                    None
                } else {
                    Some(receipt.unwrap())
                };
                completed
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .send((id, receipt_event))
                    .unwrap();
            }
            Ok(())
        },
        async || std::future::pending().await,
    ));
    let exercise = async {
        let binding = MemberCredentialBinding {
            run_id: run.0.clone(),
            member_id: "member".into(),
            pane_id: "pane".into(),
            session_id: SESSION.into(),
            ..Default::default()
        };
        replacement_fixture_create(
            &client,
            &binding,
            CreateAssignmentRequest {
                command_id: format!("{}:assign", run.0),
                run_id: run.0.clone(),
                member_id: "member".into(),
                summary: SUMMARY.into(),
                acceptance_criteria: vec!["The recovered offer yields one Receipt".into()],
                ..Default::default()
            },
        )
        .await;
        let (delivery, receipt_event) = received.await.unwrap();
        let events = storage.read_run_events(&run).await.unwrap();
        let receipts: Vec<_> = events
            .iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::RecordDeliveryReceipt { .. }
                )
            })
            .map(|row| row.entry.event_id.as_str())
            .collect();
        if let Some(event) = receipt_event.as_deref() {
            assert_eq!(receipts, [event]);
        }
        assert_eq!(
            events
                .iter()
                .filter(|row| matches!(
                    row.entry.event.transition,
                    RunTransition::AdmitDeliveryInput { .. }
                ))
                .count(),
            1
        );
        if reject_hook {
            assert!(receipts.is_empty(), "queue insertion is not a Receipt");
            let status = lifecycle
                .read_status(&RunPrincipal::deployment_operator(), &run)
                .await
                .unwrap();
            let current = status
                .delivery_recovery
                .iter()
                .find(|summary| summary.current_delivery_id == delivery)
                .expect("the sender can inspect the submitted delivery");
            assert_eq!(current.state, "confirming_input");
            assert_eq!(current.reason_code, "awaiting_input_confirmation");
        }
    };
    tokio::select! {
        result = &mut worker => panic!("Worker stopped before recovery: {result:?}"),
        result = tokio::time::timeout(Duration::from_secs(30), exercise) => result.unwrap(),
    }
    stop.send(()).unwrap();
    worker.await.unwrap();
    stop_server(server).await;
}

#[cfg(unix)]
struct CodexPayloadFixtureHost;

#[cfg(unix)]
impl azami_plugin::WorkerHost for CodexPayloadFixtureHost {
    fn observe(
        &self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
    > {
        ReplacementFixtureHost.observe()
    }

    fn native_sessions(
        &self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<Vec<azami_plugin::worker::NativeSessionIdentity>, azami_plugin::HostUnavailable>,
    > {
        Box::pin(std::future::ready(Ok(vec![
            azami_plugin::worker::NativeSessionIdentity {
                target: azami_plugin::TargetId("pane".into()),
                binding: azami_plugin::SessionId(SESSION.into()),
                agent_label: "codex".into(),
                id: "00000000-0000-4000-8000-000000000001".into(),
            },
        ])))
    }

    fn submit<'a>(
        &'a self,
        _: azami_plugin::Submission<'a>,
    ) -> azami_plugin::HostFuture<'a, azami_plugin::SubmissionOutcome> {
        panic!("the fixture only supplies Codex session identity")
    }
}

#[cfg(unix)]
async fn verify_running_worker_replacement(database_url: Option<&str>, interrupted: bool) {
    use azami_client::{
        CloseAssignmentRequest, CreateAssignmentRequest, DeliveryAction, DeliveryPurpose,
        EndRunRequest, MemberCredentialBinding, ReportKind, SubmitReportRequest,
        formation_entry::{
            Intent, PrepareFormationEntryRequest,
            execute_formation_entry_request::Command as EntryCommand,
            execute_formation_entry_response::Result as EntryResult,
        },
        team_messages::{PrepareTeamMessage, SubmitTeamMessage},
    };
    use sha2::{Digest, Sha256};

    // Run the same fixture in a test child to capture its real stderr
    // without changing the process-wide stderr of other tests.
    const LOG_CHILD: &str = "AZAMI_TEST_WORKER_RECONNECT_LOG_CHILD";
    let case = match (database_url.is_some(), interrupted) {
        (true, _) => "postgres_running_worker_resubscribes_after_server_replacement",
        (false, true) => "running_worker_resubscribes_after_an_interrupted_subscription",
        (false, false) => "running_worker_resubscribes_after_server_replacement",
    };
    if std::env::var_os(LOG_CHILD).as_deref() != Some(std::ffi::OsStr::new(case)) {
        let output = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", case, "--include-ignored", "--nocapture"])
            .env(LOG_CHILD, case)
            .kill_on_drop(true)
            .output()
            .await
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            output.status.success(),
            "Worker replacement fixture failed: {}\n{stderr}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_worker_reconnect_log(&stderr);
        if std::env::var_os("AZAMI_TEST_SAMPLE_RECONNECT").is_some() {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if line.starts_with("reconnect_sample,") {
                    println!("{line}");
                }
            }
            for line in stderr.lines() {
                if !line.starts_with('{') || !line.contains("worker_reconnect_attempt") {
                    continue;
                }
                let record: serde_json::Value = serde_json::from_str(line).unwrap();
                println!(
                    "reconnect_probe,{},{}",
                    record["attempt"], record["backoff_ms"]
                );
            }
        }
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(root.path(), database_url).await;
    let initial = server_config(root.path().join("initial.toml"), &database_url, &listeners);
    let replacement = server_config(
        root.path().join("replacement.toml"),
        &database_url,
        &listeners,
    );
    drop(listeners);
    let pre_direct_binary = std::env::var_os("AZAMI_TEST_PRE_DIRECT_SERVER_BIN").map(PathBuf::from);
    let sample_server = std::env::var_os("AZAMI_TEST_SAMPLE_RECONNECT_SERVER").map(PathBuf::from);
    let server_binary = pre_direct_binary
        .as_deref()
        .or(sample_server.as_deref())
        .unwrap_or(receipt_server_binary());
    let server = ReceiptServerProcess::start(server_binary, &initial).await;
    fixture_operator::FixtureOperator::register(&database_url, &origin, "test-operator").await;
    let operator = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Client("test-operator".into()),
    )
    .unwrap();
    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let node = enrollment.node_id;
    // PostgreSQL integration tests can share one Ledger.
    let run = RunId(format!("run:running-worker-replacement:{node}"));
    let command_id = |action| format!("{}:{action}", run.0);
    let storage = Arc::new(Storage::connect(&database_url).await.unwrap());
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(storage);
    seed_receipt_run(&lifecycle, &run, &node, DELIVERY).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers();
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    let (stop, shutdown) = oneshot::channel();
    let (connected, mut connections) = tokio::sync::mpsc::unbounded_channel();
    let (offered, mut offers) = tokio::sync::mpsc::unbounded_channel();
    let worker = azami_worker::run_connection_with_input_gate(
        &client,
        timing,
        Some(Box::new(ReplacementFixtureHost)),
        async {
            let _ = shutdown.await;
        },
        move |worker| {
            connected
                .send((
                    worker.node_id().to_owned(),
                    worker.generation().to_owned(),
                    worker.supports_direct_delivery(),
                ))
                .unwrap();
        },
        async |_, offer| {
            offered.send(offer).unwrap();
            Ok(())
        },
    );
    tokio::pin!(worker);
    let replacement = async {
        let first = tokio::time::timeout(Duration::from_secs(10), connections.recv())
            .await
            .expect("Worker must subscribe")
            .expect("initial subscription");
        assert_eq!(first.0, node);
        if pre_direct_binary.is_some() {
            assert!(
                !first.2,
                "the previous Server cannot negotiate direct delivery"
            );
        }
        let binding = MemberCredentialBinding {
            run_id: run.0.clone(),
            member_id: "member".into(),
            pane_id: "pane".into(),
            session_id: SESSION.into(),
            ..Default::default()
        };
        let assignment = replacement_fixture_create(
            &client,
            &binding,
            CreateAssignmentRequest {
                command_id: command_id("assignment"),
                run_id: run.0.clone(),
                member_id: "member".into(),
                summary: "Check recovery".into(),
                acceptance_criteria: vec!["The recovered Member can report".into()],
                ..Default::default()
            },
        )
        .await;
        let original_offer = tokio::time::timeout(Duration::from_secs(10), offers.recv())
            .await
            .unwrap()
            .expect("initial committed offer");
        let measuring = std::env::var_os("AZAMI_TEST_SAMPLE_RECONNECT").is_some();
        if measuring {
            tokio::time::sleep(Duration::from_millis(5_100)).await;
        }
        let stopped = std::time::Instant::now();
        if interrupted {
            server.interrupt().await;
        } else {
            let _ = server.stop().await;
        }
        assert!(
            Client::new(&origin, 500, Credential::Client("test-operator".into()))
                .unwrap()
                .connect()
                .await
                .is_err_and(ClientError::retry_safe)
        );
        if std::env::var_os("AZAMI_TEST_HOLD_RECONNECT").is_some() {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        let server = ReceiptServerProcess::start(server_binary, &replacement).await;
        let health = stopped.elapsed();
        let second = tokio::time::timeout(Duration::from_secs(10), connections.recv())
            .await
            .expect("Worker must resubscribe")
            .expect("replacement subscription");
        let subscribed = stopped.elapsed();
        assert_eq!(second.0, node);
        assert_ne!(second.1, first.1);
        let recovered_offer = tokio::time::timeout(Duration::from_secs(10), offers.recv())
            .await
            .unwrap()
            .expect("replacement must rescan the committed offer");
        if measuring {
            println!(
                "reconnect_sample,{},{},{}",
                health.as_micros(),
                subscribed.as_micros(),
                stopped.elapsed().as_micros()
            );
        }
        assert_eq!(recovered_offer.delivery_id, original_offer.delivery_id);
        assert_eq!(
            recovered_offer.action.as_known(),
            Some(DeliveryAction::FencedHandOff)
        );

        let execute = async |intent: Intent<'_>, id: String, command: EntryCommand| {
            client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    team_id: run.0.clone(),
                    target_ids: match intent {
                        Intent::TaskWrite {
                            task: Some(task), ..
                        }
                        | Intent::TaskClose { task } => {
                            vec![task.to_owned()]
                        }
                        _ => Vec::new(),
                    },
                    command_id: id,
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .await
                .unwrap()
                .unwrap()
                .execute(command)
                .await
                .unwrap()
        };
        let report_id = command_id("report");
        let body = "Worker reconnected";
        let report = execute(
            Intent::TaskWrite {
                task: Some(&assignment.assignment_id),
                kind: ReportKind::Result,
                body: body.as_bytes(),
            },
            report_id.clone(),
            SubmitReportRequest {
                command_id: report_id,
                assignment_id: assignment.assignment_id.clone(),
                kind: ReportKind::Result.into(),
                body: body.into(),
                ..Default::default()
            }
            .into(),
        )
        .await;
        let EntryResult::WrittenTask(report) = report else {
            panic!("expected the recorded Report");
        };
        assert!(!report.report_id.is_empty());
        let close_id = command_id("close");
        let closed = execute(
            Intent::TaskClose {
                task: &assignment.assignment_id,
            },
            close_id.clone(),
            CloseAssignmentRequest {
                command_id: close_id,
                run_id: run.0.clone(),
                assignment_id: assignment.assignment_id.clone(),
                ..Default::default()
            }
            .into(),
        )
        .await;
        let EntryResult::ClosedTask(closed) = closed else {
            panic!("expected Task closure");
        };
        assert_eq!(closed.assignment_id, assignment.assignment_id);
        // The previous Server waits for pending Task offers before sending Message notices.
        if pre_direct_binary.is_some() {
            assert!(
                !second.2,
                "reconnect must still use the existing delivery path"
            );
            let body = b"Keep delivering Messages to the previous Server";
            let digest: [u8; 32] = Sha256::digest(body).into();
            let intent = Intent::MessageWrite(digest);
            use buffa::Message as _;
            let mut retired_destination = PrepareTeamMessage {
                body_sha256: digest.to_vec(),
                ..Default::default()
            }
            .encode_to_vec();
            retired_destination.extend([0x90, 0x01, 1]);
            let mut retired_request = PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                payload_digest: intent.payload_digest().to_vec(),
                message_write: PrepareTeamMessage::decode_from_slice(&retired_destination)
                    .unwrap()
                    .into(),
                ..Default::default()
            }
            .encode_to_vec();
            // This fixture talks to the explicitly supplied previous Server.
            retired_request.extend([0xb8, 0x01, 1]);
            let proof = operator
                .prepare_formation_entry(
                    PrepareFormationEntryRequest::decode_from_slice(&retired_request).unwrap(),
                )
                .await
                .unwrap()
                .unwrap();
            let id = proof.scope.message_command_id.clone();
            let result = proof
                .execute(EntryCommand::SubmitMessage(Box::new(SubmitTeamMessage {
                    command_id: id,
                    body: body.to_vec(),
                    ..Default::default()
                })))
                .await
                .unwrap();
            assert!(matches!(result, EntryResult::Message(_)));
            let message = tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    let offer = offers.recv().await.expect("Worker delivery stream");
                    if offer.purpose.as_known() == Some(DeliveryPurpose::TeamMessage) {
                        break offer;
                    }
                }
            })
            .await
            .expect("the previous Server must deliver a legacy Message");
            assert_eq!(message.action.as_known(), Some(DeliveryAction::HandOff));
            assert!(
                message
                    .message
                    .as_option()
                    .is_some_and(|body| !body.message_id.is_empty())
            );
        }
        let end_id = command_id("end");
        let ended = execute(
            Intent::TeamClose,
            end_id.clone(),
            EndRunRequest {
                command_id: end_id,
                run_id: run.0.clone(),
                ..Default::default()
            }
            .into(),
        )
        .await;
        let EntryResult::ClosedTeam(ended) = ended else {
            panic!("expected Team closure");
        };
        assert_eq!(ended.run_id, run.0);
        let log = server.read_log();
        assert!(
            log.contains("worker_connected") && log.contains(&second.1),
            "{log}"
        );
        server
    };
    let server = tokio::select! {
        biased;
        result = &mut worker => panic!("running Worker stopped during Server replacement: {result:?}"),
        server = replacement => server,
    };
    stop.send(()).unwrap();
    worker.await.unwrap();
    let _ = server.stop().await;
}

#[cfg(unix)]
fn assert_worker_reconnect_log(stderr: &str) {
    let events: Vec<_> = stderr
        .lines()
        .filter(|line| {
            line.contains(r#""event":"worker_connection_lost""#)
                || line.contains(r#""event":"worker_reconnect_attempt""#)
                || line.contains(r#""event":"worker_reconnected""#)
        })
        .collect();
    let [lost, attempts @ .., recovered] = events.as_slice() else {
        panic!("Worker stderr must record loss, an attempt, and recovery: {stderr}");
    };
    assert!(
        lost.contains(r#""event":"worker_connection_lost""#),
        "{lost}"
    );
    assert!(lost.contains(r#""reason":"client_"#), "{lost}");
    assert!(!attempts.is_empty(), "{stderr}");
    assert!(attempts[0].contains(r#""attempt":1"#), "{attempts:?}");
    assert!(
        recovered.contains(r#""event":"worker_reconnected""#),
        "{recovered}"
    );
    let number = |line: &str, field: &str| -> u128 {
        line.split_once(&format!(r#""{field}":"#))
            .and_then(|(_, value)| value.split([',', '}']).next())
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("expected numeric {field}: {line}"))
    };
    assert!(number(recovered, "disconnected_ms") > 0, "{recovered}");
    for event in &events {
        assert!(event.contains(r#""level":"info""#), "{event}");
        assert!(number(event, "timestamp_unix_ms") > 0, "{event}");
        assert!(
            !event.contains("http") && !event.contains("test-operator"),
            "{event}"
        );
    }
    for attempt in attempts {
        assert!(
            attempt.contains(r#""event":"worker_reconnect_attempt""#),
            "{attempt}"
        );
        assert!(number(attempt, "attempt").is_power_of_two(), "{attempt}");
        if number(attempt, "backoff_ms") == 0 {
            // The early transport timeout can consume the remaining regular wait.
            assert_eq!(number(attempt, "attempt"), 2, "{attempt}");
        }
    }
}

#[cfg(unix)]
fn replacement_fixture_task_prepare(
    binding: &azami_client::MemberCredentialBinding,
    request: &azami_client::CreateAssignmentRequest,
) -> azami_client::formation_entry::PrepareFormationEntryRequest {
    use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};

    let intent = Intent::TaskCreate {
        recipient: &request.member_id,
        summary: &request.summary,
        editable_paths: &request.editable_paths,
        acceptance: &request.acceptance_criteria,
    };
    PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        pane_id: binding.pane_id.clone(),
        session_id: binding.session_id.clone(),
        team_id: binding.run_id.clone(),
        target_ids: vec![request.member_id.clone()],
        command_id: request.command_id.clone(),
        payload_digest: intent.payload_digest().to_vec(),
        ..Default::default()
    }
}

#[cfg(unix)]
async fn replacement_fixture_create(
    worker: &Client,
    binding: &azami_client::MemberCredentialBinding,
    request: azami_client::CreateAssignmentRequest,
) -> azami_client::CreateAssignmentResponse {
    use azami_client::formation_entry::execute_formation_entry_response::Result as Reply;

    let prepare = replacement_fixture_task_prepare(binding, &request);
    let prepared = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match worker
                .clone()
                .prepare_formation_entry(prepare.clone())
                .await
            {
                Err(
                    ClientError::Unavailable
                    | ClientError::MemberBinding(
                        MemberBindingFailure::ObservationMissing
                        | MemberBindingFailure::ObservationUnavailable(_),
                    ),
                ) => {
                    // Subscription opens before the initial observation is recorded.
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                other => break other,
            }
        }
    })
    .await
    .expect("the Worker must restore its observation snapshot")
    .unwrap()
    .expect("shared Formation entry is required");
    let Reply::CreatedTask(task) = prepared.execute(request.into()).await.unwrap() else {
        panic!("expected the recorded Task");
    };
    *task
}

#[cfg(unix)]
struct ReplacementFixtureHost;

#[cfg(unix)]
impl azami_plugin::WorkerHost for ReplacementFixtureHost {
    fn observe(
        &self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
    > {
        Box::pin(std::future::ready(Ok(
            azami_plugin::ObservationSubscription {
                initial: azami_plugin::ObservationSnapshot {
                    panes: vec![azami_plugin::PaneObservation {
                        alternate_target_id: None,
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        target: azami_plugin::TargetId("pane".into()),
                        label: None,
                        window_id: None,
                        workspace_id: None,
                        session: Some(azami_plugin::SessionObservation {
                            ended_predecessor: None,
                            window_rebind_verified: false,
                            id: azami_plugin::SessionId(SESSION.into()),
                            agent_label: Some("claude-code".into()),
                            activity: None,
                        }),
                    }],
                },
                updates: Box::new(ReplacementFixtureUpdates),
            },
        )))
    }

    fn submit<'a>(
        &'a self,
        _: azami_plugin::Submission<'a>,
    ) -> azami_plugin::HostFuture<'a, azami_plugin::SubmissionOutcome> {
        panic!("the subscription must never submit input itself")
    }
}

#[cfg(unix)]
struct ReplacementFixtureUpdates;

#[cfg(unix)]
impl azami_plugin::ObservationUpdates for ReplacementFixtureUpdates {
    fn qualified_foreground_process(
        &self,
        _: &azami_plugin::TargetId,
    ) -> Option<(u32, std::num::NonZeroU64)> {
        Some((std::process::id(), std::num::NonZeroU64::MIN))
    }

    fn next(
        &mut self,
    ) -> azami_plugin::HostFuture<
        '_,
        Result<azami_plugin::ObservationChange, azami_plugin::ContinuityLost>,
    > {
        Box::pin(std::future::pending())
    }
}

#[cfg(unix)]
#[test]
fn managed_worker_probe_requires_the_current_hello_contract() {
    for requested in [None, Some("1"), Some("9"), Some("10"), Some("11")] {
        let mut probe = std::process::Command::new(receipt_server_binary());
        probe.arg("__azami-managed-worker-protocol").env_clear();
        if let Some(version) = requested {
            probe.env("AZAMI_MANAGED_WORKER_CHILD_PROTOCOL", version);
        }
        let output = probe.output().unwrap();
        assert!(output.status.success());
        if requested == Some("10") {
            assert_eq!(output.stdout, b"azami-managed-worker:10\n");
        } else {
            assert!(output.stdout.is_empty(), "{requested:?}");
        }
    }
}

#[cfg(unix)]
fn receipt_server_binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_azami"))
}

#[cfg(unix)]
struct ReceiptServerProcess {
    child: tokio::process::Child,
    log: PathBuf,
}

#[cfg(unix)]
impl ReceiptServerProcess {
    async fn start(binary: &Path, config: &Path) -> Self {
        let log = config.with_extension("log");
        let output = std::fs::File::create(&log).unwrap();
        let child = tokio::process::Command::new(binary)
            .args(["server", "start", "--config"])
            .arg(config)
            .env("TOKIO_WORKER_THREADS", "2")
            .stdin(std::process::Stdio::null())
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut server = Self { child, log };
        let config = azami_server::Config::load(Some(config), None, None).unwrap();
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                assert!(
                    server.child.try_wait().unwrap().is_none(),
                    "server exited before readiness: {}",
                    server.read_log()
                );
                if matches!(
                    azami_server::check_ready(&config).await,
                    Ok(azami_server::ReadinessStatus::Ready)
                ) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("server did not become ready: {}", server.read_log()));
        server
    }

    async fn interrupt(mut self) {
        self.child.kill().await.unwrap();
        assert!(!self.child.wait().await.unwrap().success());
    }

    async fn stop(mut self) -> (Duration, String) {
        let started = std::time::Instant::now();
        let status = tokio::process::Command::new("kill")
            .args(["-TERM", &self.child.id().unwrap().to_string()])
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let exit = tokio::time::timeout(Duration::from_secs(15), self.child.wait())
            .await
            .expect("server did not stop")
            .unwrap();
        let elapsed = started.elapsed();
        let log = self.read_log();
        assert!(exit.success(), "server shutdown failed: {log}");
        (elapsed, log)
    }

    fn read_log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap()
    }
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "manual paired replacement measurement"]
async fn measure_server_replacement_drain() {
    let database_url = std::env::var_os("AZAMI_DRAIN_USE_POSTGRES")
        .map(|_| azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_REPORT_E2E_URL").unwrap());
    measure_replacement_drain(database_url.as_deref()).await;
}

#[cfg(unix)]
async fn measure_replacement_drain(database_url: Option<&str>) {
    let root = tempfile::tempdir().unwrap();
    let database_url = database_url.map(str::to_owned).unwrap_or_else(|| {
        format!(
            "sqlite://{}?mode=rwc",
            root.path().join("ledger.db").display()
        )
    });
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let config = server_config(root.path().join("measure.toml"), &database_url, &listeners);
    drop(listeners);
    let baseline = std::env::var_os("AZAMI_DRAIN_BASELINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| receipt_server_binary().to_owned());
    let candidate = std::env::var_os("AZAMI_DRAIN_CANDIDATE").map(PathBuf::from);
    let second = candidate.as_deref().unwrap_or(&baseline);
    let warmup = ReceiptServerProcess::start(&baseline, &config).await;
    let _ = warmup.stop().await;
    for hold in [false, true] {
        for (pair, binaries) in [[&baseline, second], [second, &baseline]]
            .into_iter()
            .enumerate()
        {
            for (slot, binary) in binaries.into_iter().enumerate() {
                let server = ReceiptServerProcess::start(binary, &config).await;
                let stream = if hold {
                    let enrollment = seed_receipt_worker(&database_url, &origin).await;
                    let client = Client::new(
                        &origin,
                        RPC_DEADLINE_MS,
                        Credential::Worker(enrollment.credential),
                    )
                    .unwrap();
                    let worker = client.connect_worker(handshake()).await.unwrap();
                    Some(worker.subscribe_deliveries().await.unwrap())
                } else {
                    None
                };
                let replacement_started = std::time::Instant::now();
                let (old_exit, log) = server.stop().await;
                drop(stream);
                let replacement = ReceiptServerProcess::start(binary, &config).await;
                let new_ready = replacement_started.elapsed();
                let _ = replacement.stop().await;
                println!(
                    "sample held={hold} pair={} slot={} old_exit_ms={} new_ready_ms={}",
                    pair + 1,
                    slot + 1,
                    old_exit.as_millis(),
                    new_ready.as_millis(),
                );
                for line in log.lines().filter(|line| {
                    line.contains("server_drain_started")
                        || line.contains("server_listener_drained")
                        || line.contains("server_reader_retired")
                }) {
                    println!("{line}");
                }
            }
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn native_hook_receipt_matches_the_canonical_id_and_preserves_the_ledger_binding() {
    use azami_client::{
        BindDeliverySessionRequest, DeliveryHookEvidence, DeliveryReceipt, ReceiptSource,
        ReceiptStage, RecordDeliveryReceiptRequest,
    };
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission,
        SubmissionOutcome, TargetId, WorkerHost, worker::NativeSessionIdentity,
    };

    use sha2::{Digest as _, Sha256};

    const NATIVE_SESSION: &str = "native-runtime-session";
    const TOKEN: &str = "AAECAwQFBgcICQoLDA0ODw";
    const WRONG_TOKEN: &str = "AAECAwQFBgcICQoLDA0ODA";
    let prompt = azami_message::DeliveryFrame::new(DELIVERY, TOKEN)
        .unwrap()
        .append_to("notice");
    let frame = azami_message::DeliveryFrame::parse(&prompt).unwrap();
    struct Provider;

    impl WorkerHost for Provider {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(std::future::ready(Err(HostUnavailable)))
        }
        fn native_sessions(
            &self,
        ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
            Box::pin(std::future::ready(Ok(vec![NativeSessionIdentity {
                target: TargetId("pane".into()),
                binding: SessionId(SESSION.into()),
                agent_label: "codex".into(),
                id: NATIVE_SESSION.into(),
            }])))
        }
        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("receipts never submit input")
        }
    }

    let root = tempfile::tempdir().unwrap();
    let listeners = ServerListeners::reserve();
    let listen = listeners.api_address();
    let origin = format!("http://{listen}");
    let database_url = receipt_database_url(root.path(), None).await;
    let config = server_config(root.path().join("server.toml"), &database_url, &listeners);
    let server = listeners.start(&config).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let run = RunId("native-hook-run".into());
    seed_delivery(&database_url, &run, &enrollment.node_id).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap();
    let worker = client.connect_worker(handshake()).await.unwrap();
    let subscription = worker.subscribe_deliveries().await.unwrap();
    let storage = Storage::connect(&database_url).await.unwrap();
    admit_fixture_hook_input(
        &storage,
        &run,
        &worker,
        BindDeliverySessionRequest {
            command_id: "test-bind".into(),
            delivery_id: DELIVERY.into(),
            session_id: SESSION.into(),
            native_session_id: Some(NATIVE_SESSION.into()),
            token_digest: Sha256::digest(frame.correlation_token().as_bytes()).to_vec(),
            ..Default::default()
        },
    )
    .await;

    let receipt = |id: &str, token: &str| RecordDeliveryReceiptRequest {
        command_id: "hook-command".into(),
        receipt: DeliveryReceipt {
            delivery_id: DELIVERY.into(),
            stage: ReceiptStage::TurnStarted.into(),
            source: ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: DeliveryHookEvidence {
            session_id: id.into(),
            token_digest: Sha256::digest(token.as_bytes()).to_vec(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let normalize = |request| azami_worker::native_input::validate_hook_receipt(&Provider, request);
    assert!(normalize(receipt(SESSION, TOKEN)).await.is_none());
    assert!(
        worker
            .record_delivery_receipt(receipt(SESSION, TOKEN))
            .await
            .is_err()
    );
    assert!(normalize(receipt("replacement", TOKEN)).await.is_none());
    let wrong_token = normalize(receipt(NATIVE_SESSION, WRONG_TOKEN))
        .await
        .unwrap();
    assert!(worker.record_delivery_receipt(wrong_token).await.is_err());
    let request = normalize(receipt(NATIVE_SESSION, frame.correlation_token()))
        .await
        .unwrap();
    let event = worker
        .record_delivery_receipt(request.clone())
        .await
        .unwrap();
    assert_eq!(
        worker.record_delivery_receipt(request).await.unwrap(),
        event
    );
    assert_eq!(receipt_events(&database_url, &run).await, [event]);
    drop(subscription);
    stop_server(server).await;
}

#[cfg(all(unix, feature = "bundled-herdr"))]
#[tokio::test]
async fn receipt_host_keeps_one_receipt_and_one_input_after_lost_reply_and_child_replacement() {
    verify_receipt_host_replacement(true).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn receipt_host_confirms_an_admitted_codex_receipt_without_a_herdr_socket() {
    verify_receipt_host_replacement(false).await;
}

#[cfg(any(
    all(unix, feature = "bundled-herdr"),
    target_os = "macos",
    target_os = "linux"
))]
async fn verify_receipt_host_replacement(herdr_present: bool) {
    use std::{
        process::Stdio,
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    #[cfg(feature = "bundled-herdr")]
    use tokio::io::AsyncBufReadExt as _;
    use tokio::io::AsyncWriteExt as _;

    use azami_client::{
        BindDeliverySessionRequest, DeliveryHookEvidence, DeliveryReceipt, ObservationSnapshot,
        ObservedPane, ObservedSession, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
        WorkerObservationOutcome, WorkerObservationReport, WorkerRetirementAction,
    };
    use azami_message::DeliveryFrame;
    use azami_plugin::{
        HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission,
        SubmissionOutcome, TargetId, WorkerHost, worker::NativeSessionIdentity,
    };
    use azami_worker::{
        hook_receipts::{
            HOOK_RECEIPT_BUDGET, HookForwardFailure, Listener, ReceiptStore, try_forward_until,
        },
        native_input::HookReceiptValidationError,
        receipt_host::{ReceiptChild, ReceiptHost, ReceiptHostError, ReceiptSettlement},
    };
    use sha2::{Digest as _, Sha256};

    const NATIVE_SESSION: &str = "host-native-session";
    struct Provider {
        inputs: AtomicUsize,
        changed: AtomicBool,
    }
    impl WorkerHost for Provider {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(std::future::ready(Err(HostUnavailable)))
        }

        fn native_sessions(
            &self,
        ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
            let session = if self.changed.load(Ordering::SeqCst) {
                "new-session"
            } else {
                NATIVE_SESSION
            };
            let entry = |id: &str| NativeSessionIdentity {
                target: TargetId("pane".into()),
                binding: SessionId(SESSION.into()),
                agent_label: "codex".into(),
                id: id.into(),
            };
            Box::pin(std::future::ready(Ok(vec![
                entry(session),
                entry("ambiguous"),
                entry("ambiguous"),
            ])))
        }

        fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            assert_eq!(request.expected_session.0, SESSION);
            assert_eq!(request.target.0, "pane");
            self.inputs.fetch_add(1, Ordering::SeqCst);
            Box::pin(std::future::ready(SubmissionOutcome::ConfirmedHandoff(
                azami_plugin::worker::HandoffEvidence {
                    receipt_id: None,
                    observed_at: None,
                },
            )))
        }
    }

    let root = tempfile::tempdir_in("/tmp").unwrap();
    let listeners = ServerListeners::reserve();
    let origin = format!("http://{}", listeners.api_address());
    let database_url = receipt_database_url(root.path(), None).await;
    let config = server_config(root.path().join("server.toml"), &database_url, &listeners);
    let server = listeners.start(&config).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let run = RunId("managed-hook-replacement".into());
    seed_delivery(&database_url, &run, &enrollment.node_id).await;
    let client = Client::new(
        &origin,
        RPC_DEADLINE_MS,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers();
    let worker = client
        .connect_input_worker(handshake(), true)
        .await
        .unwrap();
    let subscription = worker.subscribe_deliveries().await.unwrap();
    assert_eq!(
        worker
            .report_observations(
                1,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![ObservedPane {
                        pane_id: "pane".into(),
                        session: ObservedSession {
                            session_id: SESSION.into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }))
            )
            .await
            .unwrap(),
        WorkerObservationOutcome::Accepted
    );
    let identity = |worker: &ConnectedWorker, instance: &str| ReceiptChild {
        origin: origin.clone(),
        node: worker.node_id().into(),
        instance: instance.into(),
        generation: worker.generation().into(),
    };
    let original = identity(&worker, "first-child");
    let token = "b".repeat(64);
    let storage = Storage::connect(&database_url).await.unwrap();
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: "managed-test-offer".into(),
            occurred_at: 4,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(original.node.clone()),
            command_id: Some("managed-test-offer".into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::ReserveFencedDeliveryOffer {
                    delivery: DeliveryId(DELIVERY.into()),
                    generation: original.generation.clone(),
                    previous_generation: None,
                },
            },
        })
        .await
        .unwrap();
    let bind = worker
        .bind_delivery_session(BindDeliverySessionRequest {
            command_id: "managed-test-bind".into(),
            delivery_id: DELIVERY.into(),
            session_id: SESSION.into(),
            native_session_id: Some(NATIVE_SESSION.into()),
            token_digest: Sha256::digest(token.as_bytes()).to_vec(),
            ..Default::default()
        })
        .await
        .unwrap();

    let provider = Provider {
        inputs: AtomicUsize::new(0),
        changed: AtomicBool::new(false),
    };
    let budget = Duration::from_millis(300);
    let frame = DeliveryFrame::new(DELIVERY, &token)
        .unwrap()
        .append_to("fixture input");
    let permit = worker
        .begin_delivery_input(DELIVERY, SESSION, &bind)
        .await
        .unwrap();
    // Admission is already durable, although no provider has received input.
    // A hook from the correct session must still supply the delivery challenge.
    let uncorrelated = RecordDeliveryReceiptRequest {
        command_id: "hook-with-only-public-reference".into(),
        receipt: DeliveryReceipt {
            delivery_id: DELIVERY.into(),
            stage: ReceiptStage::TurnStarted.into(),
            source: ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: DeliveryHookEvidence {
            session_id: NATIVE_SESSION.into(),
            token_digest: Sha256::digest(b"1234abcd").to_vec(),
            ..Default::default()
        }
        .into(),
        require_input_admission: true,
        ..Default::default()
    };
    assert_eq!(
        worker
            .record_delivery_receipt(uncorrelated)
            .await
            .unwrap_err()
            .code(),
        "delivery_receipt_evidence_invalid"
    );
    assert!(receipt_events(&database_url, &run).await.is_empty());
    assert_eq!(provider.inputs.load(Ordering::SeqCst), 0);

    let input = provider
        .submit(Submission {
            target: &TargetId("pane".into()),
            expected_session: &SessionId(SESSION.into()),
            text: &frame,
            deadline: permit
                .into_deadline(DELIVERY, SESSION, &original.generation)
                .unwrap(),
        })
        .await;
    assert!(matches!(input, SubmissionOutcome::ConfirmedHandoff(_)));

    worker
        .retire_delivery_generation("activation", WorkerRetirementAction::Pause)
        .await
        .unwrap();
    assert!(
        worker
            .retire_delivery_generation("activation", WorkerRetirementAction::Seal)
            .await
            .is_err(),
        "unresolved admitted input must prevent retirement"
    );

    let socket = root.path().join("hooks/receipt.sock");
    let listener = Listener::bind(&socket).unwrap();
    let mut store = ReceiptStore::open(root.path(), &origin).unwrap();
    store.select_node(&original.node).unwrap();
    let host = ReceiptHost::new(store).unwrap();

    drop(subscription);
    wait_for_disconnect(&worker).await;
    provider.changed.store(true, Ordering::SeqCst);
    let current = client
        .connect_input_worker(handshake(), false)
        .await
        .unwrap();
    let current_subscription = current.subscribe_deliveries().await.unwrap();
    let current_child = identity(&current, "current-child");
    assert_ne!(original.generation, current_child.generation);

    let codex_home = root.path().join("codex");
    std::fs::create_dir(&codex_home).unwrap();
    let send_receipt = async |session: &str| {
        let hook = serde_json::json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": session,
            "turn_id": "fixture-turn",
            "prompt": frame,
        });
        let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_azami"))
            .args(["hook-receipt", "--worker-socket"])
            .arg(&socket)
            .arg("--codex-home")
            .arg(&codex_home)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        process
            .stdin
            .take()
            .unwrap()
            .write_all(hook.to_string().as_bytes())
            .await
            .unwrap();
        process.wait_with_output().await.unwrap()
    };

    // The first intake happens after the old session and connection are gone.
    for (session, observer, expected) in [
        (
            "ambiguous",
            Some(&provider as &dyn WorkerHost),
            HookReceiptValidationError::SessionMismatch,
        ),
        (
            NATIVE_SESSION,
            None,
            HookReceiptValidationError::ObservationUnavailable,
        ),
    ] {
        // Exercise the rejected local exchange directly. The successful
        // installed-hook exchange below still runs the CLI.
        let started = tokio::time::Instant::now();
        let (received, forwarded) =
            tokio::time::timeout_at(started + Duration::from_secs(2), async {
                tokio::join!(
                    host.receive(&listener, observer, budget),
                    try_forward_until(&socket, session, &frame, started + HOOK_RECEIPT_BUDGET)
                )
            })
            .await
            .unwrap();
        assert!(
            matches!(received, Err(ReceiptHostError::Validation(actual)) if std::mem::discriminant(&actual) == std::mem::discriminant(&expected))
        );
        let (delivery_id, failure) = forwarded.expect_err("rejected intake returned a durable ACK");
        assert_eq!(delivery_id, DELIVERY);
        assert!(
            matches!(
                failure,
                HookForwardFailure::Acknowledge(std::io::ErrorKind::UnexpectedEof)
            ),
            "{failure:?}"
        );
    }

    #[cfg(feature = "bundled-herdr")]
    let herdr_socket = root.path().join("herdr.sock");
    #[cfg(feature = "bundled-herdr")]
    let herdr_listener =
        herdr_present.then(|| tokio::net::UnixListener::bind(&herdr_socket).unwrap());
    #[cfg(feature = "bundled-herdr")]
    let terminal = std::sync::Arc::new(
        azami_plugin_herdr::HerdrWorkerProvider::default()
            .host(Some(&herdr_socket))
            .unwrap(),
    );
    #[cfg(all(
        feature = "bundled-herdr",
        any(target_os = "macos", target_os = "linux")
    ))]
    let observer = azami_worker::claude::ClaudeHost::new(Some(terminal));
    #[cfg(all(
        feature = "bundled-herdr",
        not(any(target_os = "macos", target_os = "linux"))
    ))]
    let observer = terminal;
    #[cfg(not(feature = "bundled-herdr"))]
    let observer = {
        assert!(!herdr_present);
        azami_worker::claude::ClaudeHost::new(None)
    };
    #[cfg(feature = "bundled-herdr")]
    let snapshot = async {
        if let Some(listener) = herdr_listener {
            let (stream, _) = listener.accept().await.unwrap();
            let mut wire = tokio::io::BufReader::new(stream);
            let mut line = String::new();
            wire.read_line(&mut line).await.unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(request["method"], "session.snapshot");
            let response = serde_json::json!({
                "id": request["id"],
                "result": {"type": "session_snapshot", "snapshot": {"panes": []}},
            });
            wire.get_mut()
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
        }
    };
    #[cfg(not(feature = "bundled-herdr"))]
    let snapshot = std::future::ready(());
    let (received, output, ()) = tokio::time::timeout(Duration::from_secs(2), async {
        tokio::join!(
            host.receive(&listener, Some(&observer), budget),
            send_receipt(NATIVE_SESSION),
            snapshot
        )
    })
    .await
    .unwrap();
    received.unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );

    host.attach(current_child.clone()).unwrap();
    let claim = host.claim(&current_child).unwrap().unwrap();
    assert!(claim.request().require_input_admission);
    assert!(
        worker
            .record_delivery_receipt(claim.request().clone())
            .await
            .is_err()
    );
    let mut wrong = claim.request().clone();
    wrong.hook_evidence.get_or_insert_default().token_digest = vec![9; 32];
    assert_eq!(
        current
            .record_delivery_receipt(wrong)
            .await
            .unwrap_err()
            .code(),
        "delivery_receipt_evidence_invalid"
    );
    assert!(receipt_events(&database_url, &run).await.is_empty());
    let committed = current
        .record_delivery_receipt(claim.request().clone())
        .await
        .unwrap();
    assert_eq!(
        receipt_events(&database_url, &run).await,
        std::slice::from_ref(&committed)
    );

    // The server committed, but the queue owner gets no reply. Retire the
    // original forwarding generation without settling its claim.
    current
        .retire_delivery_generation("current", WorkerRetirementAction::Pause)
        .await
        .unwrap();
    current
        .retire_delivery_generation("current", WorkerRetirementAction::Seal)
        .await
        .unwrap();
    assert!(
        current
            .retire_delivery_generation("current", WorkerRetirementAction::Release)
            .await
            .is_err()
    );
    host.detach(&current_child);
    drop(current_subscription);
    wait_for_disconnect(&current).await;
    let next = client.connect_worker(handshake()).await.unwrap();
    let replacement_subscription = next.subscribe_deliveries().await.unwrap();
    let replacement = identity(&next, "second-child");
    assert_ne!(replacement.generation, original.generation);
    host.attach(replacement.clone()).unwrap();
    let retry = host.claim(&replacement).unwrap().unwrap();
    assert_eq!(retry.request(), claim.request());
    assert!(matches!(
        host.confirm(&claim, Ok(())),
        Err(ReceiptHostError::StaleClaim)
    ));
    let received = next
        .record_delivery_receipt(retry.request().clone())
        .await
        .unwrap();
    assert_eq!(received, committed);
    assert_eq!(
        host.confirm(&retry, Ok(())).unwrap(),
        ReceiptSettlement::Accepted
    );
    assert!(host.claim(&replacement).unwrap().is_none());
    assert_eq!(receipt_events(&database_url, &run).await, [committed]);
    assert_eq!(provider.inputs.load(Ordering::SeqCst), 1);
    drop(replacement_subscription);
    stop_server(server).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(
    dead_code,
    reason = "The fixture runs the supervisor from the binary module, not its CLI and child entry points."
)]
#[path = "../src/managed_worker.rs"]
mod managed_worker;

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn managed_worker_replaces_child_after_installer_disconnect_and_preserves_receipt_socket() {
    use serde_json::{Value, json};
    use sha2::{Digest as _, Sha256};
    use std::{
        collections::BTreeMap,
        fs,
        os::unix::fs::{MetadataExt as _, PermissionsExt as _},
    };
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixStream,
    };

    let started = std::time::Instant::now();
    let stage =
        move |step: &str| eprintln!("Managed Worker fixture: {step} at {:?}", started.elapsed());
    let directory = tempfile::tempdir_in("/tmp").unwrap();
    let root = fs::canonicalize(directory.path()).unwrap();
    let home = root.join("home");
    let config_home = root.join("config");
    let data = root.join("data");
    let runtime = root.join("run");
    for path in [&home, &config_home, &data, &runtime] {
        fs::create_dir(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    use tokio::{io::AsyncBufReadExt as _, net::TcpStream};
    let listeners = ServerListeners::reserve();
    let destination = listeners.api_address();
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", proxy.local_addr().unwrap());
    let (arrived, reached_replacement) = oneshot::channel();
    let (release_replacement, released) = oneshot::channel();
    let gate = Arc::new(std::sync::Mutex::new(Some((arrived, released))));
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let proxy_task = tokio::spawn({
        let armed = Arc::clone(&armed);
        async move {
            while let Ok((mut stream, _)) = proxy.accept().await {
                let gate = Arc::clone(&gate);
                let armed = Arc::clone(&armed);
                tokio::spawn(async move {
                    // A replacement process always starts with a new HTTP connection.
                    let mut request = tokio::io::BufReader::new(&mut stream);
                    let mut first_line = Vec::new();
                    if request.read_until(b'\n', &mut first_line).await? == 0 {
                        return Ok::<_, std::io::Error>(());
                    }
                    let pause = if first_line
                        == b"POST /azami.v1.HandshakeService/Handshake HTTP/1.1\r\n"
                        && armed.load(std::sync::atomic::Ordering::Acquire)
                    {
                        gate.lock().unwrap().take()
                    } else {
                        None
                    };
                    if let Some((arrived, released)) = pause {
                        let _ = arrived.send(());
                        let _ = released.await;
                    }
                    let mut server = TcpStream::connect(destination).await?;
                    server.write_all(&first_line).await?;
                    server.write_all(request.buffer()).await?;
                    tokio::io::copy_bidirectional(&mut stream, &mut server).await?;
                    Ok(())
                });
            }
        }
    });
    let url = receipt_database_url(&root, None).await;
    let server_config_path = server_config(root.join("server.toml"), &url, &listeners);
    let server = listeners.start(&server_config_path).await;
    stage("server ready");

    let enrollment = seed_receipt_worker(&url, &origin).await;
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    CredentialStore::new(Some(data.join("azami/credentials")), OsKeyring)
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
    azami_config::save_worker_origin(&config_home.join("azami/worker-origin"), &origin).unwrap();
    stage("worker enrolled");

    let executable = root.join("azami");
    let candidate = root.join("candidate");
    executable_fixture::copy_executable(receipt_server_binary(), &executable);
    executable_fixture::copy_executable(receipt_server_binary(), &candidate);
    stage("images copied");
    #[cfg(target_os = "macos")]
    {
        let output = tokio::process::Command::new("/usr/bin/codesign")
            .args([
                "--force",
                "--sign",
                "-",
                "--identifier",
                "org.azami.fixture.replacement",
            ])
            .arg(&candidate)
            .env_clear()
            .env("HOME", &home)
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    #[cfg(target_os = "linux")]
    {
        let appended = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "printf '%s\\n' 'azami replacement fixture' >> \"$1\"",
                "append-fixture",
            ])
            .arg(&candidate)
            .status()
            .unwrap();
        assert!(appended.success(), "{appended}");
    }
    let hash = |path: &Path| {
        Sha256::digest(fs::read(path).unwrap())
            .iter()
            .map(|n| format!("{n:02x}"))
            .collect::<String>()
    };
    let previous = hash(&executable);
    let selected = hash(&candidate);
    assert_ne!(previous, selected);
    stage("images fingerprinted");

    #[cfg(feature = "bundled-herdr")]
    let adapter = {
        let path = root.join("adapter.sock");
        azami_config::save_worker_adapter(
            &config_home.join("azami/config.toml"),
            "herdr",
            true,
            Some(&path),
        )
        .unwrap();
        herdr_registration::register(&config_home);
        path
    };
    let environment = BTreeMap::from([
        ("HOME".into(), home.display().to_string()),
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("XDG_CONFIG_HOME".into(), config_home.display().to_string()),
        ("XDG_DATA_HOME".into(), data.display().to_string()),
        ("XDG_RUNTIME_DIR".into(), runtime.display().to_string()),
    ]);
    #[cfg(feature = "bundled-herdr")]
    let environment = {
        let mut environment = environment;
        environment.insert(
            "AZAMI_WORKER_PROVIDER_SOCKET".into(),
            adapter.display().to_string(),
        );
        environment
    };
    let state = root.join("service-state");
    fs::create_dir(&state).unwrap();
    let plan = managed_worker::HostPlan {
        executable: executable.clone(),
        config: None,
        state: state.clone(),
        environment,
        working_directory: home,
    };
    let receipt = runtime.join("azami-hooks/receipt.sock");
    let install = receipt.with_file_name("install.sock");
    let owned = receipt.with_file_name("owned.sock");
    let listener = azami_worker::hook_receipts::Listener::bind(&receipt).unwrap();
    let store = azami_worker::hook_receipts::ReceiptStore::open(&data, &origin).unwrap();
    let (stop_host, stop) = oneshot::channel::<()>();
    stage("starting host");
    let mut host = {
        let receipt = receipt.clone();
        // The CLI passes a parsed URL, whose serialization includes the root slash.
        let origin = format!("{origin}/");
        tokio::spawn(async move {
            managed_worker::run_host(plan, &receipt, listener, store, &origin, None, async {
                let _ = stop.await;
            })
            .await
        })
    };
    let pid = std::process::id();
    let request = |fingerprint: &str| {
        serde_json::to_vec(&json!({
            "version": 1, "host_pid": pid, "target": fingerprint
        }))
        .unwrap()
    };
    async fn send_install(socket: &Path, bytes: &[u8]) -> std::io::Result<UnixStream> {
        let mut stream = UnixStream::connect(socket).await?;
        stream.write_u32(bytes.len().try_into().unwrap()).await?;
        stream.write_all(bytes).await?;
        Ok(stream)
    }
    async fn response(mut stream: UnixStream) -> Value {
        let size = stream.read_u32().await.unwrap();
        let mut data = vec![0; size as usize];
        stream.read_exact(&mut data).await.unwrap();
        serde_json::from_slice(&data).unwrap()
    }

    async fn owned_generation(socket: &Path) -> std::io::Result<Vec<u8>> {
        let mut stream = UnixStream::connect(socket).await?;
        let request = br#"{"kind":"probe"}"#;
        stream.write_u16(request.len().try_into().unwrap()).await?;
        stream.write_all(request).await?;
        if stream.read_u8().await? != 1 {
            return Err(std::io::ErrorKind::NotConnected.into());
        }
        let length = stream.read_u16().await?;
        assert!((1..=256).contains(&length));
        let mut generation = vec![0; usize::from(length)];
        stream.read_exact(&mut generation).await?;
        assert!(!std::str::from_utf8(&generation).unwrap().is_empty());
        let mut capabilities = [0; 3];
        stream.read_exact(&mut capabilities).await?;
        assert_eq!(capabilities[1], 1, "native Message capability");
        Ok(generation)
    }

    tokio::time::timeout(Duration::from_secs(15), async {
        let mut first_response = true;
        loop {
            assert!(!host.is_finished(), "host exited before readiness");
            if let Ok(stream) = send_install(&install, &request(&previous)).await {
                let reply = response(stream).await;
                if first_response {
                    eprintln!(
                        "Managed Worker fixture: initial installer response {reply} at {:?}",
                        started.elapsed()
                    );
                    first_response = false;
                }
                if reply == "unchanged" {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("installer did not confirm that the original delivery child opened admission");
    stage("original child ready");
    let inode = fs::symlink_metadata(&receipt).unwrap().ino();
    fs::rename(&candidate, &executable).unwrap();
    #[cfg(feature = "bundled-herdr")]
    {
        let report = managed_worker::status(&receipt, pid).await.unwrap();
        assert_eq!(
            report.adapter.and_then(|adapter| adapter.endpoint),
            Some(adapter)
        );
        fs::remove_file(config_home.join("herdr/plugins.json")).unwrap();
    }
    let previous_generation = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(generation) = owned_generation(&owned).await {
                break generation;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("native relay before activation");
    armed.store(true, std::sync::atomic::Ordering::Release);
    let mut installer = send_install(&install, &request(&selected)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        tokio::select! {
            arrived = reached_replacement => arrived.unwrap(),
            result = installer.read_u32() => {
                let mut body = vec![0; result.unwrap() as usize];
                installer.read_exact(&mut body).await.unwrap();
                panic!("activation ended before replacement startup: {}", String::from_utf8_lossy(&body));
            }
        }
    })
    .await
    .unwrap();
    stage("replacement paused");
    let record: Value =
        serde_json::from_slice(&fs::read(state.join("activation.json")).unwrap()).unwrap();
    assert_eq!(record["phase"], "dispatching");
    assert_eq!(record["target"], selected);
    let waiting = managed_worker::status(&receipt, pid)
        .await
        .expect("managed status must answer during a committed activation");
    assert!(waiting.recovery_pending);
    assert!(!waiting.delivery_ready);
    assert!(waiting.running_fingerprint.is_none());

    // The child cannot open admission until the handshake is released.
    drop(installer);
    assert_eq!(fs::symlink_metadata(&receipt).unwrap().ino(), inode);
    assert_eq!(
        fs::read_dir(&state)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .count(),
        1
    );
    assert!(UnixStream::connect(&receipt).await.is_ok());
    release_replacement.send(()).unwrap();

    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            assert!(!host.is_finished(), "host exited while replacing its child");
            assert_eq!(fs::symlink_metadata(&receipt).unwrap().ino(), inode);
            if let Ok(bytes) = fs::read(state.join("activation.json")) {
                let record: Value = serde_json::from_slice(&bytes).unwrap();
                if record["phase"] == "complete" {
                    assert_eq!(record["target"], selected);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    stage("activation complete");

    assert_eq!(
        response(send_install(&install, &request(&selected)).await.unwrap()).await,
        "unchanged"
    );
    use rustix::process::{Pid, Signal, kill_process};
    let running = managed_worker::status(&receipt, pid).await.unwrap();
    assert!(running.delivery_ready);
    assert!(
        running
            .adapter
            .and_then(|adapter| adapter.endpoint)
            .is_none()
    );
    let current_generation = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(generation) = owned_generation(&owned).await {
                break generation;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("native relay after activation without the adapter");
    assert_ne!(previous_generation, current_generation);
    let running_pid = running.delivery_pid.unwrap();
    let delivery_pid = Pid::from_raw(running_pid.try_into().unwrap()).unwrap();
    // Suspend only this test's delivery child so shutdown must outlive the
    // host's eight-second wait budget. The receipt listener stays reachable.
    kill_process(delivery_pid, Signal::STOP).unwrap();
    let resume = core::mem::DropGuard::new(delivery_pid, |pid| {
        let _ = kill_process(pid, Signal::CONT);
    });
    stop_host.send(()).unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(9), &mut host)
            .await
            .is_err()
    );
    let stopping = managed_worker::status(&receipt, pid)
        .await
        .expect("managed status must answer while shutdown waits for its child");
    assert_eq!(
        stopping.admission.unwrap().state,
        managed_worker::AdmissionState::Stopping
    );
    assert_eq!(stopping.delivery_pid, Some(running_pid));
    assert!(!stopping.delivery_ready);
    assert!(stopping.running_fingerprint.is_none());
    assert_eq!(fs::symlink_metadata(&receipt).unwrap().ino(), inode);
    assert!(UnixStream::connect(&receipt).await.is_ok());
    drop(resume);
    tokio::time::timeout(Duration::from_secs(12), host)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!receipt.exists());
    proxy_task.abort();
    stop_server(server).await;
}

async fn verify_receipt_recovery(recovery: Recovery) {
    let root = tempfile::tempdir().unwrap();
    let listeners = ServerListeners::reserve();
    let listen = listeners.api_address();
    let origin = format!("http://{listen}");
    let database_url = receipt_database_url(root.path(), None).await;
    let original = server_config(root.path().join("original.toml"), &database_url, &listeners);
    let mut server = listeners.start(&original).await;

    let enrollment = seed_receipt_worker(&database_url, &origin).await;
    let node = enrollment.node_id;
    #[cfg(unix)]
    let new_client = {
        let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
        let credential_directory = root.path().join("credentials");
        CredentialStore::new(Some(credential_directory.clone()), OsKeyring)
            .save_enrollment(&target, Ok(enrollment.credential))
            .unwrap();
        move || load_worker(&target, &credential_directory)
    };
    #[cfg(not(unix))]
    let new_client = || {
        Client::new(
            &origin,
            RPC_DEADLINE_MS,
            Credential::Worker(enrollment.credential.clone()),
        )
        .unwrap()
    };
    let mut client = new_client();

    let run = RunId("receipt-recovery-run".into());
    seed_delivery(&database_url, &run, &node).await;

    let worker = client.connect_worker(handshake()).await.unwrap();
    let generation = worker.generation().to_owned();
    assert_eq!(worker.node_id(), node);
    let subscription = worker.subscribe_deliveries().await.unwrap();

    // The harness observes the committed reply, then loses it at the
    // caller boundary. Recovery receives neither the reply nor its Event ID.
    let (forward_reply, worker_reply) = oneshot::channel();
    let reply = replay_confirmed_receipt(&worker).await;
    assert_eq!(
        receipt_events(&database_url, &run).await,
        std::slice::from_ref(&reply)
    );
    drop(worker_reply);
    let committed = forward_reply
        .send(reply)
        .expect_err("the caller should never receive the committed reply");

    drop(subscription);
    match recovery {
        Recovery::Disconnect | Recovery::WorkerRestart => {
            wait_for_disconnect(&worker).await;
        }
        Recovery::ServerRestart | Recovery::CompatibleReplacement => {
            let config = match recovery {
                Recovery::CompatibleReplacement => server_config(
                    root.path().join("replacement.toml"),
                    &database_url,
                    &listeners,
                ),
                _ => original,
            };
            stop_server(server).await;
            server = listeners.start(&config).await;
        }
    }
    drop(worker);
    if matches!(recovery, Recovery::WorkerRestart) {
        drop(client);
        client = new_client();
    }

    let worker = client.connect_worker(handshake()).await.unwrap();
    assert_eq!(worker.node_id(), node);
    assert_ne!(worker.generation(), generation);
    let subscription = worker.subscribe_deliveries().await.unwrap();
    let replayed = replay_confirmed_receipt(&worker).await;
    assert_eq!(replayed, committed);
    assert_eq!(receipt_events(&database_url, &run).await, [committed]);
    drop(subscription);
    stop_server(server).await;
}

#[test]
fn receipt_fixture_holds_both_ports_before_server_start() {
    let root = tempfile::tempdir().unwrap();
    let listeners = ServerListeners::reserve();
    server_config(
        root.path().join("server.toml"),
        "sqlite::memory:",
        &listeners,
    );

    for address in [listeners.api_address(), listeners.health_address()] {
        let error = TcpListener::bind(address).expect_err("fixture should still own its port");
        assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
    }
}

struct ReceiptWorker {
    node_id: String,
    credential: azami_config::SecretString,
}

async fn seed_receipt_worker(database_url: &str, origin: &str) -> ReceiptWorker {
    use sha2::{Digest as _, Sha256};

    let storage = Storage::open_ledger(database_url, azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random).unwrap();
    let bearer = hex::encode(random);
    let digest = Sha256::digest(bearer.as_bytes()).into();
    let node_id = format!("node:{}", hex::encode(digest));
    // Several independent Server fixtures share this disposable PostgreSQL Ledger.
    // These tests begin after enrollment and must leave its registry authority alone.
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, &node_id, origin, &digest)
        .await
        .unwrap();
    ReceiptWorker {
        node_id,
        credential: bearer.into(),
    }
}

async fn receipt_database_url(root: &Path, postgres_url: Option<&str>) -> String {
    if let Some(url) = postgres_url {
        return url.to_owned();
    }
    let url = format!("sqlite://{}?mode=rwc", root.join("ledger.db").display());
    support::migrate_fixture_ledger(&url).await;
    url
}

fn server_config(path: PathBuf, database_url: &str, listeners: &ServerListeners) -> PathBuf {
    let listen = listeners.api_address();
    let port = listeners.health_address().port();
    std::fs::write(
        &path,
        format!("listen = '{listen}'\nhealth_port = {port}\ndatabase_url = '{database_url}'\n"),
    )
    .unwrap();
    path
}

async fn stop_server(server: JoinHandle<std::io::Result<()>>) {
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

#[cfg(unix)]
fn load_worker(target: &CredentialTarget, directory: &Path) -> Client {
    let credential = CredentialStore::new(Some(directory.to_owned()), OsKeyring)
        .resolve(target)
        .unwrap()
        .unwrap();
    Client::new(
        target.origin().as_str(),
        RPC_DEADLINE_MS,
        Credential::Worker(credential.secret),
    )
    .unwrap()
}

fn handshake() -> WorkerHandshake {
    WorkerHandshake {
        heartbeat_interval_ms: 200,
        ..Default::default()
    }
}

async fn wait_for_disconnect(worker: &ConnectedWorker) {
    tokio::time::timeout(Duration::from_millis(RPC_DEADLINE_MS), async {
        loop {
            match worker.heartbeat().await {
                Ok(()) => tokio::task::yield_now().await,
                Err(error) if error.code() == "worker_delivery_connection_expired" => return,
                Err(error) => panic!("unexpected disconnect outcome: {error}"),
            }
        }
    })
    .await
    .expect("closing the subscription should retire its generation");
}

async fn replay_confirmed_receipt(worker: &ConnectedWorker) -> String {
    let mut receipt = azami_client::DeliveryReceipt {
        delivery_id: DELIVERY.into(),
        stage: azami_client::ReceiptStage::Received.into(),
        source: azami_client::ReceiptSource::Worker.into(),
        ..Default::default()
    };
    receipt.source_at.get_or_insert_default().seconds = 1;
    worker
        .record_delivery_receipt(azami_client::RecordDeliveryReceiptRequest {
            command_id: RECEIPT_COMMAND.into(),
            receipt: receipt.into(),
            ..Default::default()
        })
        .await
        .expect("the original Receipt command should be replayable")
}

async fn receipt_events(database_url: &str, run: &RunId) -> Vec<String> {
    receipt_events_for(database_url, run, DELIVERY).await
}

async fn receipt_events_for(database_url: &str, run: &RunId, id: &str) -> Vec<String> {
    let storage = Storage::connect(database_url).await.unwrap();
    storage
        .read_run_events(run)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|record| match record.entry.event.transition {
            RunTransition::RecordDeliveryReceipt { delivery, .. } if delivery.0 == id => {
                Some(record.entry.event_id)
            }
            _ => None,
        })
        .collect()
}

async fn seed_delivery(database_url: &str, run: &RunId, node: &str) {
    seed_delivery_with_id(database_url, run, node, DELIVERY).await;
}

#[cfg(unix)]
async fn admit_fixture_hook_input(
    storage: &Storage,
    run: &RunId,
    worker: &ConnectedWorker,
    request: azami_client::BindDeliverySessionRequest,
) {
    let delivery = DeliveryId(request.delivery_id.clone());
    let session = request.session_id.clone();
    let offer = format!("hook-offer:{}", delivery.0);
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: offer.clone(),
            occurred_at: 4,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(worker.node_id().into()),
            command_id: Some(offer),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::ReserveFencedDeliveryOffer {
                    delivery: delivery.clone(),
                    generation: worker.generation().into(),
                    previous_generation: None,
                },
            },
        })
        .await
        .unwrap();
    let bind = worker.bind_delivery_session(request).await.unwrap();
    storage
        .append_delivery_input_admission(
            &delivery,
            worker.node_id(),
            azami_formation::DeliveryInputBinding {
                generation: worker.generation(),
                expected_session_id: &session,
                bind_event_id: &bind,
            },
            (500, 500),
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
}

fn fixture_session(delivery: &str) -> String {
    if delivery == DELIVERY {
        SESSION.to_owned()
    } else {
        format!("{SESSION}:{delivery}")
    }
}

async fn seed_delivery_with_id(database_url: &str, run: &RunId, node: &str, id: &str) {
    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let binding = seed_receipt_run(&lifecycle, run, node, id).await;
    let member = MemberId("member".into());
    let role = RoleId("coordinator".into());
    let assignment = TaskId(format!("assignment:{id}"));
    lifecycle
        .create_task(
            &RunCommand {
                run,
                command_id: &format!("assign:{id}"),
                occurred_at: 2,
            },
            &RunPrincipal::Member {
                placement_event: None,
                run: run.clone(),
                member: member.clone(),
                role,
                binding: binding.clone(),
            },
            Task {
                id: assignment.clone(),
                member,
                summary: "Check the example".into(),
                touching: vec![],
                acceptance: vec!["The example runs".into()],
            },
        )
        .await
        .unwrap();
    storage
        .append_run_command(&[NewLedgerEvent {
            event_id: id.into(),
            occurred_at: 3,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: Some(node.into()),
            command_id: Some(format!("register-delivery:{id}")),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::RegisterDelivery {
                    delivery: DeliveryId(id.into()),
                    task: assignment,
                    destination: binding,
                },
            },
        }])
        .await
        .unwrap();
}

async fn seed_receipt_run(
    lifecycle: &RunLifecycle,
    run: &RunId,
    node: &str,
    id: &str,
) -> SeatBinding {
    let member = MemberId("member".into());
    let role = RoleId("coordinator".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: node.into(),
        pane_id: if id == DELIVERY {
            "pane".into()
        } else {
            format!("pane:{id}")
        },
        session_id: fixture_session(id),
    };
    lifecycle
        .start_with_seating(
            &SeatingCommand {
                run,
                command_id: &format!("start:{}:{id}", run.0),
                occurred_at: 1,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n",
                    )
                    .unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: env!("CARGO_PKG_VERSION").into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding: binding.clone(),
                }],
            },
            |_| true,
        )
        .await
        .unwrap();
    binding
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
