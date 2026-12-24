use super::*;

use azami_application::RunLifecycle;
use azami_client::PickerPaneObservation;
use azami_formation::{DeliveryId, DeliveryReceiptStage, MemberId, RunId};

const A: &str = MANAGED_REVIEW_SESSION;

async fn start_peer(
    fixture: &Fixture,
    record_receipts: bool,
) -> (ManagedFixtureChild, FixtureClaudeProcess) {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let root = fixture.directory.path();
    std::fs::write(root.join("claude-session"), A).unwrap();
    let terminal = fixture_terminal::Terminal::new();
    let mut command = fixture_command(root, &std::env::current_exe().unwrap());
    command
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env(claude_pty_peer::ROOT, root)
        .args(["--exact", "claude_pty_peer::entry"])
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(Stdio::null())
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
            assert!(peer.try_wait().unwrap().is_none(), "PTY peer exited");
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
    let (registration, modified) =
        read_claude_registration(&root.join("home/.claude"), pid, uid).unwrap();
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
    operator: &Client,
    description: &str,
    accept: impl Fn(&PickerPaneObservation) -> bool,
) -> PickerPaneObservation {
    let mut last = Vec::new();
    timeout(Duration::from_secs(15), async {
        loop {
            last = operator
                .read_picker_view(Default::default())
                .await
                .unwrap()
                .panes;
            if let Some(pane) = last.iter().find(|pane| {
                !pane.pane.session.session_id.is_empty()
                    && pane.binding_revision.is_some()
                    && accept(pane)
            }) {
                return pane.clone();
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("missing {description}: {last:?}"))
}

async fn missing(operator: &Client, target: &str) {
    timeout(Duration::from_secs(12), async {
        loop {
            let panes = operator
                .read_picker_view(Default::default())
                .await
                .unwrap()
                .panes;
            if !panes
                .iter()
                .any(|pane| pane.pane.pane_id == target && pane.binding_revision.is_some())
            {
                break;
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("Herdr observation did not disappear");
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

async fn team(operator: &Client, name: &str, seats: Vec<SeatAdd>) -> String {
    operator.start_run(StartRunRequest {
        team_name: name.into(),
        command_id: name.into(),
        formation_toml: "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: seats,
        ..Default::default()
    }).await.unwrap().run_id
}

fn captured(fixture: &Fixture, text: &str) -> Vec<serde_json::Value> {
    std::fs::read_to_string(fixture.directory.path().join("claude-inputs"))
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
    timeout(Duration::from_secs(12), async {
        while captured(fixture, text).is_empty() {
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
async fn native_and_herdr_seats_keep_both_task_routes_after_recovery_and_worker_replacement() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start(binary, false).await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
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
    azami_config::save_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap();
    register_worker(&fixture, &operator).await;
    let mut first = worker(&fixture, binary, true);
    let lead = observation(&operator, "fixture coordinator", |row| {
        row.pane.pane_id == PANE
    })
    .await;
    let tty = observation(
        &operator,
        "ordinary Claude before Herdr is visible",
        |row| row.pane.pane_id.starts_with("tty:"),
    )
    .await;
    let native_team = team(
        &operator,
        "native-seat",
        vec![
            seat(&lead, "lead", "leader"),
            seat(&tty, "review", "reviewer"),
        ],
    )
    .await;

    std::fs::remove_file(&hidden).unwrap();
    foreground.send_replace(process.clone());
    let adapter = observation(&operator, "Herdr address of the same process", |row| {
        row.pane.pane_id == REVIEW_PANE
    })
    .await;
    let adapter_team = team(
        &operator,
        "herdr-seat",
        vec![
            seat(&lead, "lead", "leader"),
            seat(&adapter, "review", "reviewer"),
        ],
    )
    .await;

    std::fs::write(&hidden, b"").unwrap();
    foreground.send_replace(process.clone());
    missing(&operator, REVIEW_PANE).await;
    std::fs::remove_file(&hidden).unwrap();
    foreground.send_replace(process);
    let restored = observation(&operator, "restored Herdr observation", |row| {
        row.pane.pane_id == REVIEW_PANE
    })
    .await;
    assert_eq!(restored.pane.window_id, adapter.pane.window_id);
    stop(&mut first).await;
    let mut second = worker(&fixture, binary, true);
    for original in [&tty, &adapter] {
        observation(
            &operator,
            "the same address on the replacement Worker",
            |row| {
                row.pane.pane_id == original.pane.pane_id
                    && row.pane.window_id == original.pane.window_id
                    && row.pane.session.session_id == original.pane.session.session_id
                    && row.binding_revision != original.binding_revision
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
    let tasks = [
        (
            &native_team,
            tty,
            "R26 Task for the TTY seat",
            "native-route-task",
        ),
        (
            &adapter_team,
            adapter,
            "R26 Task for the Herdr seat",
            "herdr-route-task",
        ),
    ];
    for (run, original, marker, command_id) in &tasks {
        successful_member(
            &fixture,
            binary,
            PANE,
            &[
                "task",
                "create",
                "--team",
                run,
                "reviewer",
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
        input(&fixture, marker).await;
        let run = RunId((*run).clone());
        let delivery = DeliveryId(format!("delivery:{command_id}"));
        let seats = storage.direct_seats_for_team(&run).await.unwrap();
        assert_eq!(seats["reviewer"].2, original.pane.window_id);
        let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
        let binding = projection
            .seat_binding(&MemberId("reviewer".into()))
            .unwrap();
        assert_eq!(binding.pane_id, original.pane.pane_id);
        assert_eq!(binding.session_id, original.pane.session.session_id);
        started_from(&lifecycle, &run, &delivery, original).await;
    }
    for (_, _, marker, _) in &tasks {
        let received = captured(&fixture, marker);
        assert_eq!(received.len(), 1, "{received:?}");
        assert_eq!(received[0]["session_id"], A);
    }

    stop(&mut second).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[ignore = "requires a disposable controlling terminal"]
async fn tty_seat_receives_its_first_task_after_herdr_recovers() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start(binary, false).await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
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
    azami_config::save_worker_adapter(&config.join("azami/config.toml"), "herdr", true, None)
        .unwrap();
    register_worker(&fixture, &operator).await;
    let mut first = worker(&fixture, binary, true);
    let lead = observation(&operator, "fixture coordinator", |row| {
        row.pane.pane_id == PANE
    })
    .await;
    let tty = observation(
        &operator,
        "ordinary Claude before Herdr is visible",
        |row| row.pane.pane_id.starts_with("tty:"),
    )
    .await;
    let native_team = team(
        &operator,
        "native-seat",
        vec![
            seat(&lead, "lead", "leader"),
            seat(&tty, "review", "reviewer"),
        ],
    )
    .await;

    let probe = fixture
        .socket
        .with_file_name("fixture-observe-review-process");
    std::fs::write(&probe, b"").unwrap();
    std::fs::remove_file(&hidden).unwrap();
    foreground.send_replace(process);
    timeout(Duration::from_secs(10), async {
        while probe.exists() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("Worker checks the recovered Herdr process");
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let marker = "First Task for the TTY seat after the Herdr address appears";
    let command = "first-native-route-task";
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

    stop(&mut first).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}
