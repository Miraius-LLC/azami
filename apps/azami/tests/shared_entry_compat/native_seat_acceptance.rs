use super::*;

use azami_application::RunLifecycle;
use azami_client::PickerPaneObservation;
use azami_formation::{DeliveryId, DeliveryReceiptStage, MemberId, RunId};

const A: &str = MANAGED_REVIEW_SESSION;
const NATIVE_FORMATION: &str = "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n";

async fn start_peer(
    fixture: &Fixture,
    record_receipts: bool,
) -> (ManagedFixtureChild, FixtureClaudeProcess) {
    start_peer_at(fixture, record_receipts, &std::env::current_exe().unwrap()).await
}

pub(super) async fn start_peer_at(
    fixture: &Fixture,
    record_receipts: bool,
    executable: &Path,
) -> (ManagedFixtureChild, FixtureClaudeProcess) {
    start_peer_in(
        fixture,
        record_receipts,
        executable,
        fixture.directory.path(),
        A,
    )
    .await
}

async fn start_peer_in(
    fixture: &Fixture,
    record_receipts: bool,
    executable: &Path,
    root: &Path,
    conversation: &str,
) -> (ManagedFixtureChild, FixtureClaudeProcess) {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let config = fixture.directory.path().join("home/.claude");
    std::fs::write(root.join("claude-session"), conversation).unwrap();
    let terminal = fixture_terminal::Terminal::new();
    let mut command = fixture_command(fixture.directory.path(), executable);
    command
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("CLAUDE_CONFIG_DIR", &config)
        .env(claude_pty_peer::ROOT, root)
        .args(["--exact", "claude_pty_peer::entry"])
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(fixture_log(fixture.directory.path(), "claude-pty-peer.log"))
        .stderr(fixture_log(fixture.directory.path(), "claude-pty-peer.log"))
        .kill_on_drop(true);
    if record_receipts {
        command.env(claude_pty_peer::RECEIPTS, "1");
    }
    let mut peer = command.spawn().unwrap();
    let pid = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(pid) = std::fs::read_to_string(root.join("claude-registered"))
                && let Ok(pid) = pid.parse::<u32>()
            {
                break pid;
            }
            if let Some(status) = peer.try_wait().unwrap() {
                panic!("PTY peer exited before publishing its registration ({status})");
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("native PTY registration");
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).unwrap().unwrap();
    assert_ne!(info.e_tdev, u32::MAX, "fixture has no controlling terminal");
    assert_eq!(
        info.pbi_pgid, info.e_tpgid,
        "fixture is not in the foreground"
    );
    use azami_plugin::claude_process::{
        process_stamp, read_claude_registration, verify_claude_peer, verify_registered_socket,
        worker_effective_uid,
    };
    let uid = worker_effective_uid().unwrap();
    let (registration, modified) = read_claude_registration(&config, pid, uid).unwrap();
    let endpoint = managed_fixture_socket_name(root, pid);
    let peer = ManagedFixtureChild {
        process: peer,
        socket: endpoint,
        _terminal: Some(terminal),
    };
    verify_registered_socket(&registration, modified, &peer.socket, uid).unwrap();
    let socket = tokio::net::UnixStream::connect(&peer.socket).await.unwrap();
    verify_claude_peer(&socket, pid, uid).unwrap();
    let target = rustix::process::Pid::from_raw(pid.try_into().unwrap()).unwrap();
    let leader = u32::try_from(
        rustix::process::getsid(Some(target))
            .unwrap()
            .as_raw_nonzero()
            .get(),
    )
    .unwrap();
    assert_eq!(leader, pid);
    assert!(process_stamp(pid, uid).is_some());
    let bytes = info.pbi_comm.map(|byte| byte.to_ne_bytes()[0]);
    let name = std::ffi::CStr::from_bytes_until_nul(&bytes)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    (peer, FixtureClaudeProcess { pid, name })
}

fn worker(fixture: &Fixture, binary: &Path, herdr: bool) -> Child {
    let mut command = fixture_command(fixture.directory.path(), binary);
    command.env_remove(azami_config::CLIENT_TOKEN_ENV).env(
        "CLAUDE_CONFIG_DIR",
        fixture.directory.path().join("home/.claude"),
    );
    if herdr {
        command.env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket);
    }
    command
        .args(["--json", "worker", "start"])
        .stdin(Stdio::null())
        .stdout(fixture_log(fixture.directory.path(), "worker.log"))
        .stderr(fixture_log(fixture.directory.path(), "worker.stderr.log"))
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

async fn observation(
    client: &Client,
    description: &str,
    accept: impl Fn(&PickerPaneObservation) -> bool,
) -> PickerPaneObservation {
    let mut last = Vec::new();
    timeout(Duration::from_secs(15), async {
        loop {
            last = client
                .read_picker_view(azami_client::ReadPickerViewRequest {
                    enrolled_current_panes: true,
                    ..Default::default()
                })
                .await
                .unwrap()
                .panes;
            if let Some(pane) = last
                .iter()
                .find(|pane| !pane.pane.session.session_id.is_empty() && accept(pane))
            {
                return pane.clone();
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("missing {description}: {last:?}"))
}

fn seat(pane: &PickerPaneObservation, role: &str, member: &str) -> SeatAdd {
    SeatAdd {
        role_id: role.into(),
        member_id: member.into(),
        target: SeatTarget {
            node_id: pane.node_id.clone(),
            pane_id: pane.pane.pane_id.clone(),
            session_id: pane.pane.session.session_id.clone(),
            binding_revision: pane.binding_revision.clone().unwrap(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

async fn team(
    client: &Client,
    name: &str,
    lead: &PickerPaneObservation,
    seats: Vec<SeatAdd>,
    formation_toml: &str,
) -> String {
    let source =
        azami_cli::enrolled_create_source((PANE, &lead.pane.session.session_id), &name).unwrap();
    client
        .start_run(StartRunRequest {
            team_name: name.into(),
            command_id: name.into(),
            formation_toml: formation_toml.into(),
            initial_seats: seats,
            worker_create: Some(source).into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .run_id
}

#[tokio::test]
async fn herdr_task_list_waits_for_a_verified_claude_seat_and_rejects_a_replacement() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, None, true).await;
    let (mut peer, process) = start_peer(&fixture, false).await;
    let pid = process.pid;
    let (foreground_owner, foreground) = tokio::sync::watch::channel(process);
    std::fs::write(
        fixture.socket.with_file_name("native-delivery-windows"),
        b"",
    )
    .unwrap();
    let gate: ForegroundGate = Arc::default();
    let herdr = start_fake_herdr_with_process_gate(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        Some(foreground),
        Some(Arc::clone(&gate)),
    );
    let config = fixture.directory.path().join("config");
    herdr_registration::register(&config);
    azami_config::prepare_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap()()
    .unwrap();
    register_worker(&fixture).await;
    let mut worker = worker(&fixture, binary, true);
    let (lead, reviewer) = timeout(Duration::from_secs(15), async {
        loop {
            if let Some(view) = fixture_seating_view(&fixture).await {
                let find = |id| {
                    view.panes
                        .iter()
                        .find(|row| row.pane.pane_id == id && row.binding_revision.is_some())
                };
                if let (Some(lead), Some(reviewer)) = (find(PANE), find(REVIEW_PANE)) {
                    break (lead.clone(), reviewer.clone());
                }
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("the Worker publishes both fixture seats");
    let client = fixture_worker_client(&fixture);
    let launch =
        azami_cli::enrolled_create_source((PANE, &lead.pane.session.session_id), &"entry-compat")
            .unwrap();
    start_fixture_team_with(
        &client,
        vec![
            seat(&lead, "lead", "leader"),
            seat(&reviewer, "review", "reviewer"),
        ],
        Some(launch),
    )
    .await;
    let args = ["task", "list", "--team", TEAM];
    let trace = fixture.trace.as_ref().unwrap();

    for n in 1..=10 {
        let start = std::time::Instant::now();
        successful_member(&fixture, binary, REVIEW_PANE, &args, None).await;
        println!("WINDOW_READ	fast	{n}	0	{}", start.elapsed().as_micros());
    }

    let registration = fixture
        .directory
        .path()
        .join("home/.claude/sessions")
        .join(format!("{pid}.json"));
    let (preparing, prepare) = trace.pause_request(PREPARE_ENTRY);
    trace.take();
    let command = wait_for_paused_seated_command(&fixture, REVIEW_PANE, &args, preparing).await;
    let original = std::fs::read(&registration).unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
    changed["sessionId"] = "20000000-0000-4000-8000-000000000002".into();
    let replacement = registration.with_extension("next");
    std::fs::write(&replacement, changed.to_string()).unwrap();
    std::fs::rename(&replacement, &registration).unwrap();
    prepare.send(()).unwrap();
    let output = timeout(Duration::from_secs(5), command)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(output.status.code(), Some(15), "{output:?}");
    assert_eq!(
        trace.take(),
        [PREPARE_ENTRY],
        "the old seat reached Execute"
    );
    println!("WINDOW_READ	replaced	1	15	0");
    std::fs::write(&replacement, original).unwrap();
    std::fs::rename(&replacement, &registration).unwrap();

    let mut outcomes = Vec::new();
    for n in 1..=6 {
        let (preparing, prepare) = trace.pause_request(PREPARE_ENTRY);
        let command = wait_for_paused_seated_command(&fixture, REVIEW_PANE, &args, preparing).await;
        let (seen, arrived) = tokio::sync::oneshot::channel();
        let (resume, held) = tokio::sync::oneshot::channel();
        assert!(gate.lock().unwrap().replace((seen, held)).is_none());
        prepare.send(()).unwrap();
        timeout(crate::stock_claude::HANG_GUARD, arrived)
            .await
            .expect("receive the foreground read")
            .unwrap();
        let start = std::time::Instant::now();
        sleep(Duration::from_millis(300)).await;
        resume.send(()).unwrap();
        let output = timeout(Duration::from_secs(5), command)
            .await
            .unwrap()
            .unwrap();
        let exit = output.status.code().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        println!(
            "WINDOW_READ\tslow\t{n}\t{exit}\t{}\t{stderr}",
            start.elapsed().as_micros()
        );
        outcomes.push(exit);
    }

    stop(&mut worker).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    drop(foreground_owner);
    assert_eq!(
        outcomes,
        vec![0; 6],
        "a short foreground deadline rejected the known Claude seat"
    );
}

fn captured(fixture: &Fixture, text: &str) -> Vec<serde_json::Value> {
    captured_at(fixture.directory.path(), text)
}

fn captured_at(root: &Path, text: &str) -> Vec<serde_json::Value> {
    std::fs::read_to_string(root.join("claude-inputs"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| {
            row["message"]["content"]
                .as_str()
                .is_some_and(|body| body.contains(text))
        })
        .collect()
}

async fn input(fixture: &Fixture, text: &str) {
    input_at(fixture.directory.path(), text).await;
}

async fn input_at(root: &Path, text: &str) {
    timeout(Duration::from_secs(12), async {
        while captured_at(root, text).is_empty() {
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("missing socket input: {text}"));
}

async fn started_from(
    lifecycle: &RunLifecycle,
    run: &RunId,
    delivery: &DeliveryId,
    expected: &PickerPaneObservation,
) {
    timeout(Duration::from_secs(8), async {
        loop {
            let projection = lifecycle.load_run(run).await.unwrap().unwrap();
            if projection
                .delivery_receipts(delivery)
                .iter()
                .any(|receipt| receipt.stage == DeliveryReceiptStage::TurnStarted)
            {
                let destination = projection.delivery_destination(delivery).unwrap();
                assert_eq!(destination.pane_id, expected.pane.pane_id);
                assert_eq!(destination.session_id, expected.pane.session.session_id);
                break;
            }
            sleep(Duration::from_millis(35)).await;
        }
    })
    .await
    .expect("Task start receipt from the original placement");
}

#[tokio::test]
#[ignore = "requires a disposable controlling terminal"]
async fn worker_delivers_pending_work_to_a_stored_claude_binding() {
    use azami_application::{InitialSeating, SeatingCommand};
    use azami_config::ExposeSecret as _;
    use azami_formation::{
        FormationDefinition, RoleId, RunEvent, RunStart, RunTransition, SeatBinding, SeatingActor,
        SeatingChange, Task, TaskId, message::MessageRoute,
    };
    use azami_plugin::{TargetId, WorkerHost as _};
    use azami_plugin_herdr::HerdrWorkerProvider;
    use azami_storage::{LedgerActor, NewLedgerEvent, messages::MessageScope};
    use sha2::{Digest as _, Sha256};

    const MESSAGE: &str = "Message saved for the original Claude conversation";
    const TASK: &str = "Task saved for the original Claude conversation";
    const TASK_COMMAND: &str = "saved-claude-task";
    const ADAPTER_PANE: &str = "w3:p1";

    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start(binary, false).await;
    let executable = fixture.directory.path().join("claude");
    let test_binary = std::env::current_exe().unwrap();
    if std::fs::hard_link(&test_binary, &executable).is_err() {
        std::fs::copy(test_binary, &executable).unwrap();
    }
    let (mut peer, process) = start_peer_at(&fixture, true, &executable).await;
    std::fs::write(
        fixture.socket.with_file_name("native-delivery-windows"),
        b"",
    )
    .unwrap();
    let (_foreground, observations) = tokio::sync::watch::channel(process);
    let herdr = start_fake_herdr_with_review_pane(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        ADAPTER_PANE,
        Some(observations),
        None,
    );
    let config = fixture.directory.path().join("config");
    herdr_registration::register(&config);
    azami_config::prepare_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap()()
    .unwrap();
    let enrollment = register_worker(&fixture).await;

    // Resolve only the window. Seed the prior Ledger with the established
    // binding spelling independently of the new Worker's observation codec.
    let adapter = HerdrWorkerProvider::new(fixture.socket.clone())
        .host(None)
        .unwrap();
    let window = adapter
        .window_id_at(&TargetId(ADAPTER_PANE.into()))
        .await
        .unwrap()
        .expect("the Claude peer has a Herdr window");
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let run = RunId("run:saved-claude-binding".into());
    let member = MemberId("reviewer".into());
    let role = RoleId("lead".into());
    let binding = SeatBinding {
        node_id: enrollment.node_id,
        pane_id: ADAPTER_PANE.into(),
        session_id: serde_json::json!(["herdr:claude", "claude", A]).to_string(),
        window_id: None,
    };
    let actor = SeatingActor::Operator {
        operator_id: "fixture-owner".into(),
    };
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let definition = FormationDefinition::from_toml(
        "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
    )
    .unwrap();
    lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "saved-claude-seat",
                occurred_at: now,
                actor: &actor,
            },
            InitialSeating {
                start: RunStart {
                    definition,
                    definition_digest: "fixture".into(),
                    azami_version: "test".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "fixture-owner".into(),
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
    storage
        .remember_direct_window(
            &binding.node_id,
            &binding.pane_id,
            &binding.session_id,
            &window,
        )
        .await
        .unwrap();

    let digest = Sha256::digest(enrollment.credential.expose_secret()).into();
    let scope = MessageScope {
        team: &run,
        member: &member,
        binding: &binding,
        credential: (&fixture.origin, &digest),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let prepared = storage
        .prepare_message(
            scope,
            MessageRoute::OwnCoordinator,
            Sha256::digest(MESSAGE).into(),
        )
        .await
        .unwrap();
    let sent = storage
        .submit_direct_message(scope, &prepared.command_id, MESSAGE.as_bytes(), || Ok(()))
        .await
        .unwrap();
    let message_delivery = format!("delivery:{}", sent.receipt.id);

    storage
        .append_task_fenced_delivery_ordered(
            &NewLedgerEvent {
                event_id: TASK_COMMAND.into(),
                occurred_at: now,
                source_at: None,
                actor: LedgerActor {
                    member: Some(member.clone()),
                    role: Some(role),
                    session_id: Some(binding.session_id.clone()),
                    ..Default::default()
                },
                node_id: Some(binding.node_id.clone()),
                command_id: Some(TASK_COMMAND.into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: TaskId("task:saved-claude".into()),
                            member: member.clone(),
                            summary: TASK.into(),
                            touching: vec![],
                            acceptance: vec!["Receive the original Task".into()],
                        },
                    },
                },
            },
            &binding,
            azami_storage::TaskOfferChecks::default(),
            |_, _| Ok(("previous-worker".into(), true)),
        )
        .await
        .unwrap();
    let task_delivery = DeliveryId(format!("delivery:{TASK_COMMAND}"));
    let placement = storage.direct_seats_for_team(&run).await.unwrap();
    assert_eq!(placement["reviewer"].2.as_deref(), Some(window.as_str()));
    let saved = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(
        saved.fenced_delivery_generation(&task_delivery),
        Some("previous-worker")
    );
    assert!(saved.delivery_receipts(&task_delivery).is_empty());

    for directory in [
        "runtime/azami-hooks/claude-windows",
        "data/azami/claude-windows",
    ] {
        assert!(!fixture.directory.path().join(directory).exists());
    }
    let mut replacement = worker(&fixture, binary, true);
    input(&fixture, MESSAGE).await;
    input(&fixture, TASK).await;
    timeout(Duration::from_secs(8), async {
        loop {
            let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
            let task_started = projection
                .delivery_receipts(&task_delivery)
                .iter()
                .any(|receipt| receipt.stage == DeliveryReceiptStage::TurnStarted);
            let message_started =
                azami_storage::test_fixtures::fixture_direct_message_receipt_count(
                    &storage,
                    &message_delivery,
                )
                .await
                .unwrap()
                    == 1;
            if task_started && message_started {
                assert_eq!(projection.seat_binding(&member), Some(&binding));
                let destination = projection.delivery_destination(&task_delivery).unwrap();
                assert_eq!(destination.pane_id, binding.pane_id);
                assert_eq!(destination.session_id, binding.session_id);
                break;
            }
            sleep(Duration::from_millis(35)).await;
        }
    })
    .await
    .expect("receipts for the original Message and Task");
    assert_eq!(
        storage.direct_seats_for_team(&run).await.unwrap(),
        placement
    );
    for body in [MESSAGE, TASK] {
        let received = captured(&fixture, body);
        assert_eq!(received.len(), 1, "{received:?}");
        assert_eq!(received[0]["session_id"], A);
    }

    stop(&mut replacement).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
async fn native_coordinator_receives_a_message_after_runtime_pin_cleanup() {
    use azami_config::ExposeSecret as _;
    use azami_formation::{SeatBinding, message::MessageRoute};
    use azami_storage::messages::MessageScope;
    use sha2::{Digest as _, Sha256};

    const MESSAGE: &str = "Message for the original native coordinator";
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, None, true).await;
    let executable = fixture.directory.path().join("claude");
    std::fs::hard_link(std::env::current_exe().unwrap(), &executable).unwrap();
    let (mut peer, process) = start_peer_at(&fixture, true, &executable).await;
    let hidden = fixture.socket.with_file_name("fixture-review-hidden");
    std::fs::write(&hidden, b"").unwrap();
    std::fs::write(
        fixture.socket.with_file_name("native-delivery-windows"),
        b"",
    )
    .unwrap();
    let (foreground, observations) = tokio::sync::watch::channel(process.clone());
    let herdr = start_fake_herdr_with_reviewer_and_process(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        Some(observations),
    );
    let config = fixture.directory.path().join("config");
    herdr_registration::register(&config);
    azami_config::prepare_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap()()
    .unwrap();
    let enrollment = register_worker(&fixture).await;
    let client = fixture_worker_client(&fixture);
    let launch = azami_cli::enrolled_create_source((PANE, SESSION), &"native-coordinator").unwrap();
    let observed = async |description: &str, accept: &dyn Fn(&PickerPaneObservation) -> bool| {
        timeout(Duration::from_secs(10), async {
            loop {
                if let Some(pane) = fixture_enrolled_view(&client, &launch)
                    .await
                    .and_then(|view| {
                        view.panes
                            .into_iter()
                            .find(|row| row.binding_revision.is_some() && accept(row))
                    })
                {
                    return pane;
                }
                sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("missing {description}"))
    };
    let mut first = worker(&fixture, binary, true);
    let source = observed("message sender", &|row| row.pane.pane_id == PANE).await;
    let native = observed("native coordinator", &|row| {
        row.pane.pane_id.starts_with("tty::")
    })
    .await;
    let mut coordinator = seat(&native, "lead", "leader");
    coordinator.target.get_or_insert_default().window_id = native.pane.window_id.clone();
    let run = fixture_operator::seed_retained_team(
        &fixture.database_url,
        StartRunRequest {
            team_name: "native-coordinator".into(),
            command_id: "native-coordinator".into(),
            formation_toml: "version = 1\nid = 'pin-cleanup'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
            initial_seats: vec![coordinator, seat(&source, "review", "reviewer")],
            ..Default::default()
        },
    )
    .await;
    stop(&mut first).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let sender = SeatBinding {
        node_id: source.node_id,
        pane_id: source.pane.pane_id.clone(),
        session_id: source.pane.session.session_id.clone(),
        window_id: None,
    };
    let digest = Sha256::digest(enrollment.credential.expose_secret()).into();
    let scope = MessageScope {
        team: &run,
        member: &MemberId("reviewer".into()),
        binding: &sender,
        credential: (&fixture.origin, &digest),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let pending = storage
        .prepare_message(
            scope,
            MessageRoute::OwnCoordinator,
            Sha256::digest(MESSAGE).into(),
        )
        .await
        .unwrap();
    let saved = storage
        .submit_direct_message(scope, &pending.command_id, MESSAGE.as_bytes(), || Ok(()))
        .await
        .unwrap();
    let runtime_pins = fixture
        .directory
        .path()
        .join("runtime/azami-hooks/claude-windows");
    if runtime_pins.is_dir() {
        std::fs::rename(runtime_pins, fixture.directory.path().join("swept-pins")).unwrap();
    }
    std::fs::remove_file(hidden).unwrap();
    foreground.send_replace(process);
    let mut published = fixture
        .trace
        .as_ref()
        .unwrap()
        .observation_replied
        .subscribe();
    let mut replacement = worker(&fixture, binary, true);
    timeout(Duration::from_secs(10), published.changed())
        .await
        .expect("replacement Worker published after cleanup")
        .unwrap();
    let published = fixture_enrolled_view(&client, &launch).await.unwrap();
    // A seated tty is omitted from the choices for a new Team. Its alternate
    // address must not appear as a free seat for the same conversation.
    let adapter = published
        .panes
        .iter()
        .find(|row| row.pane.pane_id == REVIEW_PANE && row.binding_revision.is_some());
    assert!(
        adapter.is_none(),
        "the native coordinator appeared at a free adapter address: {:?}",
        adapter.map(|row| &row.pane.session.session_id),
    );

    timeout(Duration::from_secs(10), async {
        loop {
            let sent = storage.sent_messages(scope, false).await.unwrap();
            assert_eq!(sent.messages.len(), 1);
            let message = &sent.messages[0];
            assert_eq!(message.message_id, saved.receipt.id);
            assert_ne!(
                message.reason.as_deref(),
                Some(azami_storage::messages::DIRECT_WINDOW_MISSING),
                "the coordinator's old tty disappeared after temporary pin cleanup"
            );
            if matches!(message.stage.as_str(), "handed_off" | "started") {
                break;
            }
            sleep(Duration::from_millis(35)).await;
        }
    })
    .await
    .expect("handoff for the original Message");
    input(&fixture, MESSAGE).await;
    assert_eq!(captured(&fixture, MESSAGE).len(), 1);
    stop(&mut replacement).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[ignore = "requires a disposable controlling terminal"]
async fn native_and_herdr_seats_keep_both_task_routes_after_recovery_and_worker_replacement() {
    const NATIVE_SESSION: &str = "20000000-0000-4000-8000-000000000002";
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, None, true).await;
    let native_root = fixture.directory.path().join("native-claude");
    std::fs::create_dir(&native_root).unwrap();
    // One conversation has one canonical address. Exercise both routes on the
    // same Worker with distinct foreground processes.
    let (mut native_peer, _) = start_peer_in(
        &fixture,
        true,
        &std::env::current_exe().unwrap(),
        &native_root,
        NATIVE_SESSION,
    )
    .await;
    let (mut adapter_peer, process) = start_peer(&fixture, true).await;
    let hidden = fixture.socket.with_file_name("fixture-review-hidden");
    std::fs::write(
        fixture.socket.with_file_name("native-delivery-windows"),
        b"",
    )
    .unwrap();
    let (foreground, observations) = tokio::sync::watch::channel(process.clone());
    let herdr = start_fake_herdr_with_reviewer_and_process(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        Some(observations),
    );
    let config = fixture.directory.path().join("config");
    herdr_registration::register(&config);
    azami_config::prepare_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap()()
    .unwrap();
    register_worker(&fixture).await;
    let client = fixture_worker_client(&fixture);
    let mut first = worker(&fixture, binary, true);
    let lead = observation(&client, "fixture coordinator", |row| {
        row.pane.pane_id == PANE
    })
    .await;
    let tty = observation(&client, "native Claude in a separate terminal", |row| {
        row.pane.pane_id.starts_with("tty::")
            && row.pane.session.session_id.ends_with(NATIVE_SESSION)
    })
    .await;
    let adapter = observation(&client, "Herdr Claude in the adapter terminal", |row| {
        row.pane.pane_id == REVIEW_PANE
    })
    .await;
    let run = team(
        &client,
        "native-and-adapter-seats",
        &lead,
        vec![
            seat(&lead, "lead", "leader"),
            seat(&tty, "review", "native-reviewer"),
            seat(&adapter, "adapter-review", "adapter-reviewer"),
        ],
        &format!("{NATIVE_FORMATION}\n[[roles]]\nid = 'adapter-review'\n"),
    )
    .await;

    let snapshot = hidden.with_extension("pending");
    std::fs::write(&snapshot, b"").unwrap();
    std::fs::write(&hidden, b"").unwrap();
    foreground.send_replace(process.clone());
    timeout(Duration::from_secs(12), async {
        while snapshot.exists() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("Herdr returned a snapshot without the adapter pane");
    let probe = fixture
        .socket
        .with_file_name("fixture-observe-review-process");
    std::fs::write(&probe, b"").unwrap();
    std::fs::remove_file(&hidden).unwrap();
    foreground.send_replace(process);
    wait_for_review_process(&probe).await;
    let restored = observation(&client, "restored Herdr observation", |row| {
        row.pane.pane_id == REVIEW_PANE
    })
    .await;
    assert_eq!(restored.pane.window_id, adapter.pane.window_id);
    stop(&mut first).await;
    let mut published = fixture
        .trace
        .as_ref()
        .unwrap()
        .observation_replied
        .subscribe();
    let mut second = worker(&fixture, binary, true);
    timeout(Duration::from_secs(10), published.changed())
        .await
        .expect("replacement Worker published its observations")
        .unwrap();
    for original in [&tty, &adapter] {
        observation(
            &client,
            "the same address on the replacement Worker",
            |row| {
                row.pane.pane_id == original.pane.pane_id
                    && row.pane.window_id == original.pane.window_id
                    && row.pane.session.session_id == original.pane.session.session_id
            },
        )
        .await;
    }

    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local.path().into());
    let _local_terminal = fixture.publish_local_terminal();
    let tasks = [
        (
            "native-reviewer",
            tty,
            native_root.as_path(),
            NATIVE_SESSION,
            "Task for the TTY seat",
            "native-route-task",
        ),
        (
            "adapter-reviewer",
            adapter,
            fixture.directory.path(),
            A,
            "Task for the Herdr seat",
            "herdr-route-task",
        ),
    ];
    for (member, original, root, _, marker, command_id) in &tasks {
        successful_member(
            &fixture,
            binary,
            PANE,
            &[
                "task",
                "create",
                "--team",
                &run,
                member,
                "--summary",
                marker,
                "--acceptance",
                "confirm the assigned delivery",
                "--command-id",
                command_id,
            ],
            None,
        )
        .await;
        input_at(root, marker).await;
        let run = RunId(run.clone());
        let delivery = DeliveryId(format!("delivery:{command_id}"));
        let seats = storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(seats[*member].2, original.pane.window_id);
        let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
        let binding = projection
            .seat_binding(&MemberId((*member).into()))
            .unwrap();
        assert_eq!(binding.pane_id, original.pane.pane_id);
        assert_eq!(binding.session_id, original.pane.session.session_id);
        started_from(&lifecycle, &run, &delivery, original).await;
    }
    for (_, _, root, conversation, marker, _) in &tasks {
        let received = captured_at(root, marker);
        assert_eq!(received.len(), 1, "{received:?}");
        assert_eq!(received[0]["session_id"], *conversation);
        let other = if *conversation == A {
            native_root.as_path()
        } else {
            fixture.directory.path()
        };
        assert!(captured_at(other, marker).is_empty());
    }

    stop(&mut second).await;
    stop(&mut native_peer.process).await;
    stop(&mut adapter_peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[ignore = "requires a disposable controlling terminal"]
async fn tty_seat_receives_its_first_task_after_herdr_recovers() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, None, true).await;
    let (mut peer, process) = start_peer(&fixture, true).await;
    let hidden = fixture.socket.with_file_name("fixture-review-hidden");
    std::fs::write(&hidden, b"").unwrap();
    std::fs::write(
        fixture.socket.with_file_name("native-delivery-windows"),
        b"",
    )
    .unwrap();
    let (foreground, observations) = tokio::sync::watch::channel(process.clone());
    let herdr = start_fake_herdr_with_reviewer_and_process(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        Some(observations),
    );
    let config = fixture.directory.path().join("config");
    herdr_registration::register(&config);
    azami_config::prepare_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap()()
    .unwrap();
    register_worker(&fixture).await;
    let client = fixture_worker_client(&fixture);
    let mut first = worker(&fixture, binary, true);
    let lead = observation(&client, "fixture coordinator", |row| {
        row.pane.pane_id == PANE
    })
    .await;
    let tty = observation(&client, "ordinary Claude before Herdr is visible", |row| {
        row.pane.pane_id.starts_with("tty:")
    })
    .await;
    let native_team = team(
        &client,
        "native-seat",
        &lead,
        vec![
            seat(&lead, "lead", "leader"),
            seat(&tty, "review", "reviewer"),
        ],
        NATIVE_FORMATION,
    )
    .await;

    let probe = fixture
        .socket
        .with_file_name("fixture-observe-review-process");
    std::fs::write(&probe, b"").unwrap();
    std::fs::remove_file(&hidden).unwrap();
    foreground.send_replace(process);
    wait_for_review_process(&probe).await;
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let marker = "First Task for the TTY seat after the Herdr address appears";
    let command = "first-native-route-task";
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local.path().into());
    let _local_terminal = fixture.publish_local_terminal();
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "create",
            "--team",
            &native_team,
            "reviewer",
            "--summary",
            marker,
            "--acceptance",
            "confirm the assigned delivery",
            "--command-id",
            command,
        ],
        None,
    )
    .await;
    input(&fixture, marker).await;
    started_from(
        &lifecycle,
        &RunId(native_team.clone()),
        &DeliveryId(format!("delivery:{command}")),
        &tty,
    )
    .await;
    let received = captured(&fixture, marker);
    assert_eq!(received.len(), 1, "{received:?}");
    assert_eq!(received[0]["session_id"], A);

    stop(&mut first).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn wait_for_review_process(probe: &Path) {
    timeout(Duration::from_secs(10), async {
        while probe.exists() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("Worker checks the recovered Herdr process");
}
