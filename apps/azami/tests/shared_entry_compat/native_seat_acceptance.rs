use super::*;

use azami_application::RunLifecycle;
use azami_client::PickerPaneObservation;
use azami_formation::{DeliveryId, DeliveryReceiptStage, MemberId, RunId};

const A: &str = MANAGED_REVIEW_SESSION;
const B: &str = "20000000-0000-4000-8000-000000000002";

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
        .stdout(Stdio::null())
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

async fn native_command(fixture: &Fixture, arguments: &[&str]) {
    let root = fixture.directory.path();
    let request = root.join("claude-cli-request");
    let staged = request.with_extension("next");
    std::fs::write(&staged, serde_json::to_vec(arguments).unwrap()).unwrap();
    std::fs::rename(staged, request).unwrap();
    let response = timeout(Duration::from_secs(12), async {
        loop {
            if let Ok(response) = std::fs::read(root.join("claude-cli-response")) {
                break serde_json::from_slice::<serde_json::Value>(&response).unwrap();
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("native Member CLI response");
    assert_eq!(response["status"], 0, "{response}");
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
#[ignore = "requires AZAMI_TEST_LEGACY_TTY_WORKER pointing to the previous binary"]
async fn legacy_tty_seat_rebind_preview_and_target_restore_claude_input() {
    let current = Path::new(CURRENT);
    let legacy = PathBuf::from(std::env::var_os("AZAMI_TEST_LEGACY_TTY_WORKER").unwrap());
    let mut fixture = Fixture::start(current, false).await;
    fixture.restart(&legacy).await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    let (mut peer, _) = start_peer(&fixture, true).await;
    register_worker(&fixture, &operator).await;
    let mut old_worker = worker(&fixture, &legacy, false);
    let old = observation(&operator, "old-format TTY seat", |row| {
        row.pane.pane_id.starts_with("tty:") && row.pane.pane_id == row.pane.session.session_id
    })
    .await;
    let run = team(&operator, "legacy-tty", vec![seat(&old, "lead", "leader")]).await;
    stop(&mut old_worker).await;
    fixture.restart(current).await;
    std::fs::write(fixture.directory.path().join("claude-session"), B).unwrap();
    let mut new_worker = worker(&fixture, current, false);
    let new = observation(
        &operator,
        "replacement conversation in the same TTY",
        |row| row.pane.pane_id == old.pane.pane_id && row.pane.session.session_id.ends_with(B),
    )
    .await;
    assert_eq!(new.pane.window_id, old.pane.window_id);

    let (ok, preview) = fixture
        .invoke(
            current,
            &["member", "rebind", "leader", "--team", &run, "--operator"],
        )
        .await;
    assert!(ok, "{preview}");
    let [candidate] = preview["result"]["candidates"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("expected only the replacement in the same TTY: {preview}");
    };
    let target = candidate["target"].as_str().unwrap();
    let (ok, result) = fixture
        .invoke(
            current,
            &[
                "member",
                "rebind",
                "leader",
                target,
                "--team",
                &run,
                "--operator",
                "--command-id",
                "restore-native",
            ],
        )
        .await;
    assert!(ok, "{result}");

    let body = "R26 acceptance Task after explicit TTY rebind";
    native_command(
        &fixture,
        &[
            "task",
            "create",
            "--team",
            &run,
            "--member",
            "leader",
            "--summary",
            body,
            "--acceptance",
            "confirm the replacement input",
            "--command-id",
            "rebound-native-task",
        ],
    )
    .await;
    input(&fixture, body).await;
    let lifecycle = RunLifecycle::new(Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    ));
    started_from(
        &lifecycle,
        &RunId(run),
        &DeliveryId("delivery:rebound-native-task".into()),
        &new,
    )
    .await;
    let received = captured(&fixture, body);
    assert_eq!(received.len(), 1);
    assert_eq!(received[0]["session_id"], B);
    stop(&mut new_worker).await;
    stop(&mut peer.process).await;
    stop(&mut fixture.server).await;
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
        None,
        "fixture",
        REVIEW_SESSION,
        Some(observations),
    );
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
                "--member",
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
