use super::*;
use azami_formation::{MemberId, RunEvent, RunId, RunTransition, Task, TaskId};
use azami_storage::{LedgerActor, NewLedgerEvent, Storage};

use super::fixture_terminal as pairing_terminal;

#[path = "../support/managed_claude.rs"]
mod managed_claude_support;

struct NativeSeat {
    _terminal: pairing_terminal::Terminal,
    child: Child,
    control: BufReader<tokio::net::UnixStream>,
}

impl NativeSeat {
    async fn start(fixture: &Fixture, role: &str) -> Self {
        let root = fixture.directory.path().canonicalize().unwrap();
        let socket = root.join(format!("{role}.sock"));
        let control = UnixListener::bind(&socket).unwrap();
        let terminal = pairing_terminal::Terminal::new();
        let child = fixture_command(&root, &std::env::current_exe().unwrap())
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("CLAUDE_CODE_SESSION_ID", role)
            .env("AZAMI_NATIVE_SEAT_CONTROL", &socket)
            .args(["--exact", "native_seats::native_seat_fixture_entry"])
            .stdin(terminal.slave.try_clone().unwrap())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let (control, _) = timeout(Duration::from_secs(5), control.accept())
            .await
            .expect("fixture opened its native terminal and registered")
            .unwrap();
        Self {
            _terminal: terminal,
            child,
            control: BufReader::new(control),
        }
    }

    async fn run(&mut self, args: &[&str], body: Option<&str>) -> serde_json::Value {
        let (status, stdout, stderr) = self.response(args, body).await;
        assert_eq!(status, Some(0), "{args:?}: {stderr}");
        serde_json::from_str(&stdout).unwrap()
    }

    async fn response(
        &mut self,
        args: &[&str],
        body: Option<&str>,
    ) -> (Option<i32>, String, String) {
        let mut request = serde_json::to_vec(&(args, body)).unwrap();
        request.push(b'\n');
        self.control.write_all(&request).await.unwrap();

        let mut reply = String::new();
        timeout(Duration::from_secs(10), self.control.read_line(&mut reply))
            .await
            .expect("seated CLI deadline")
            .unwrap();
        serde_json::from_str(&reply).unwrap_or_else(|error| panic!("{args:?}: {error}"))
    }

    async fn finish(self) {
        drop(self.control);
        let mut child = self.child;
        assert!(
            timeout(Duration::from_secs(5), child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }
}

#[tokio::test]
async fn native_seat_fixture_entry() {
    let Some(socket) = std::env::var_os("AZAMI_NATIVE_SEAT_CONTROL") else {
        return;
    };
    let managed_child = std::env::var_os("AZAMI_FIXTURE_MANAGED_CHILD").is_some();
    if !managed_child {
        rustix::process::setsid().unwrap();
        rustix::process::ioctl_tiocsctty(std::io::stdin()).unwrap();
        if std::env::var_os("AZAMI_FIXTURE_MANAGED_LAUNCH").is_some() {
            use std::os::unix::process::CommandExt as _;
            panic!(
                "{}",
                std::process::Command::new(CURRENT)
                    .args(["agent", "create", "claude"])
                    .exec()
            );
        }
    }

    let pid = std::process::id();
    let config = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".claude");
    std::fs::create_dir_all(config.join("sessions")).unwrap();
    let native_socket = config.join(format!("{pid}.sock"));
    let native = UnixListener::bind(&native_socket).unwrap();
    let session = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap();
    std::fs::write(
        config.join(format!("sessions/{pid}.json")),
        serde_json::json!({
            "pid": pid,
            "sessionId": session,
            "messagingSocketPath": native_socket,
        })
        .to_string(),
    )
    .unwrap();

    if managed_child {
        let mut startup = Command::new(CURRENT)
            .arg("--azami-managed-claude-start")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        startup
            .stdin
            .take()
            .unwrap()
            .write_all(
                &serde_json::to_vec(&serde_json::json!({
                    "hook_event_name": "SessionStart", "source": "startup", "session_id": session,
                }))
                .unwrap(),
            )
            .await
            .unwrap();
        assert!(startup.wait().await.unwrap().success());
    }
    let capture =
        managed_child.then(|| PathBuf::from(&socket).with_extension(format!("{session}.input")));
    let accepts = tokio::spawn(async move {
        while let Ok((mut peer, _)) = native.accept().await {
            let capture = capture.clone();
            tokio::spawn(async move {
                let mut input = Vec::new();
                if peer.read_to_end(&mut input).await.is_ok()
                    && !input.is_empty()
                    && let Some(path) = capture
                {
                    use std::io::Write as _;
                    let mut file = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                        .unwrap();
                    file.write_all(&input).unwrap();
                }
            });
        }
    });
    let mut controls = BufReader::new(tokio::net::UnixStream::connect(socket).await.unwrap());
    let mut request = String::new();
    while controls.read_line(&mut request).await.unwrap() != 0 {
        let (args, body): (Vec<String>, Option<String>) = serde_json::from_str(&request).unwrap();
        if managed_child && args == ["fixture-exit"] {
            break;
        }
        let mut child = Command::new(CURRENT)
            .args(["--lang", "en", "--json"])
            .args(args)
            .stdin(if body.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        if let Some(body) = body {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(body.as_bytes())
                .await
                .unwrap();
        }
        let output = child.wait_with_output().await.unwrap();
        let mut reply = serde_json::to_vec(&(
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        ))
        .unwrap();
        reply.push(b'\n');
        controls.write_all(&reply).await.unwrap();
        request.clear();
    }
    accepts.abort();
}

#[tokio::test]
async fn native_seats_complete_task_and_recover_message_reply_without_terminal_plugin() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, None, true).await;
    let mut leader = NativeSeat::start(&fixture, "leader").await;
    let mut reviewer = NativeSeat::start(&fixture, "reviewer").await;
    register_worker(&fixture).await;
    let mut worker = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .args(["--json", "worker", "start"])
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let labels = [
        format!("Claude Code ({})", leader.child.id().unwrap()),
        format!("Claude Code ({})", reviewer.child.id().unwrap()),
    ];
    timeout(Duration::from_secs(15), async {
        loop {
            assert!(worker.try_wait().unwrap().is_none(), "Worker exited");
            let (status, stdout, stderr) = leader.response(&["pane", "list"], None).await;
            if status == Some(0) {
                let panes: serde_json::Value = serde_json::from_str(&stdout).unwrap();
                let targets = panes["result"]["targets"].as_array().unwrap();
                if labels.iter().all(|label| {
                    targets.iter().any(|target| {
                        target["label"] == label.as_str()
                            && target["target_id"]
                                .as_str()
                                .is_some_and(|id| id.starts_with("tty:"))
                    })
                }) {
                    break;
                }
            } else {
                let failure: serde_json::Value = serde_json::from_str(&stderr).unwrap();
                assert_eq!(failure["code"], "client_unavailable", "{failure}");
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("registered Node can read both native terminal seats");

    let pid = leader.child.id().unwrap();
    let (target, foreground) = azami_worker::claude::native_foreground(pid).unwrap();
    let session = format!("claude:tty:{pid}:{}:leader", foreground.instance.1);
    let source = azami_cli::enrolled_create_source((&target.0, &session), &"entry-compat").unwrap();
    let client = fixture_worker_client(&fixture);
    let view = azami_cli::read_enrolled_panes(&client, &source)
        .await
        .unwrap();
    let seats = [("lead", "leader"), ("review", "reviewer")]
        .into_iter()
        .zip(labels)
        .map(|((role, member), label)| {
            let pane = view
                .panes
                .iter()
                .find(|pane| pane.pane.label.as_deref() == Some(&label))
                .unwrap();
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
        })
        .collect();
    let created = fixture_operator::seed_retained_team(&fixture.database_url, StartRunRequest {
        team_name: "entry-compat".into(),
        command_id: "entry-compat".into(),
        formation_toml: "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: seats,
        ..Default::default()
    }).await;
    assert_eq!(created.0, TEAM);

    let (status, _, refusal) = leader
        .response(
            &["member", "move", "reviewer", "--fresh", "--team", TEAM],
            None,
        )
        .await;
    assert_ne!(status, Some(0), "an unowned Claude session cannot restart");
    let refusal: serde_json::Value = serde_json::from_str(&refusal).unwrap();
    assert_eq!(refusal["code"], "managed_parent_unavailable");

    let storage = Storage::connect(&fixture.database_url).await.unwrap();
    // Seed an Assignment without scheduling automatic input. The real CLI
    // writes the Result and closes the Task from the two seated terminals.
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: "native-fixture-assignment".into(),
            occurred_at: 2,
            source_at: None,
            actor: LedgerActor {
                member: Some(MemberId("leader".into())),
                ..Default::default()
            },
            node_id: None,
            command_id: Some("matrix-task".into()),
            causation_id: None,
            event: RunEvent {
                run: RunId(TEAM.into()),
                transition: RunTransition::IssueTask {
                    by: MemberId("leader".into()),
                    task: Task {
                        id: TaskId("task:matrix-task".into()),
                        member: MemberId("reviewer".into()),
                        summary: "Review the fixture".into(),
                        touching: vec![],
                        acceptance: vec!["Record the fixture Result".into()],
                    },
                },
            },
        })
        .await
        .unwrap();
    let actor = reviewer
        .run(&["member", "show", "--team", TEAM], None)
        .await;
    assert_eq!(
        actor["result"]["contexts"][0]["actor"]["member_id"],
        "reviewer"
    );
    reviewer.run(WRITE, Some(REPORT)).await;
    let close = [
        "task",
        "close",
        "task:matrix-task",
        "--team",
        TEAM,
        "--command-id",
        "native-close",
    ];
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let closed = leader.run(&close, None).await;
    assert_eq!(closed["result"]["task_id"], "task:matrix-task");
    assert_eq!(closed["result"]["command_id"], "native-close");
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);

    const BODY: &str = "Native seat message with a lost submit reply";
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let sent = reviewer
        .run(
            &["message", "write", "coordinator", "--team", TEAM],
            Some(BODY),
        )
        .await;
    assert_eq!(
        trace.take(),
        [PREPARE_ENTRY, EXECUTE_ENTRY, PREPARE_ENTRY, EXECUTE_ENTRY]
    );

    let entries = history(&storage).await;
    assert_eq!(
        entries
            .iter()
            .filter(|row| matches!(
                &row.entry.event.transition,
                RunTransition::CloseTask { task, .. } if task.0 == "task:matrix-task"
            ))
            .count(),
        1
    );
    let messages: Vec<_> = entries
        .iter()
        .filter(|row| {
            matches!(
                &row.entry.event.transition,
                RunTransition::RecordMessage { .. }
            )
        })
        .collect();
    assert_eq!(messages.len(), 1);
    assert!(matches!(
        &messages[0].entry.event.transition,
        RunTransition::RecordMessage { by } if by.0 == "reviewer"
    ));
    let command_id = sent["result"]["command_id"].as_str().unwrap();
    assert_eq!(messages[0].entry.command_id.as_deref(), Some(command_id));
    let message_id = sent["result"]["message_id"].as_str().unwrap();
    let read = leader
        .run(&["message", "read", message_id, "--team", TEAM], None)
        .await;
    assert_eq!(read["result"]["messages"][0]["body"], BODY);

    leader.finish().await;
    reviewer.finish().await;
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
}

#[tokio::test]
async fn managed_claude_restarts_and_receives_work_without_terminal_plugin() {
    exercise_native_managed_restart(None, false).await;
    exercise_native_managed_restart(None, true).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_managed_claude_restarts_and_receives_work_without_terminal_plugin() {
    for fail_successor in [false, true] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        exercise_native_managed_restart(Some(database.url()), fail_successor).await;
    }
}

async fn exercise_native_managed_restart(database: Option<&str>, fail_successor: bool) {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, database, true).await;
    let root = fixture.directory.path().canonicalize().unwrap();
    let mut leader = NativeSeat::start(&fixture, "leader").await;
    let sockets = managed_claude_support::StartupSockets(root.join("startup-sockets"));
    let bin = root.join("native-bin");
    std::fs::create_dir(&bin).unwrap();
    executable_fixture::write_executable(
        bin.join("claude"),
        r#"#!/bin/sh
set -eu
test "$1" = --session-id
printf '%s\n' "$AZAMI_MANAGED_CLAUDE_START_SOCKET" >> "$FIXTURE_STARTUP_SOCKETS"
test ! -f fail-claude-start
export AZAMI_FIXTURE_MANAGED_CHILD=1 CLAUDE_CODE_SESSION_ID="$2"
exec "$AZAMI_FIXTURE_NATIVE_BINARY" --exact native_seats::native_seat_fixture_entry --nocapture
"#,
        0o700,
    );
    let socket = root.join("managed.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let terminal = pairing_terminal::Terminal::new();
    register_worker(&fixture).await;
    let mut worker = fixture_command(&root, binary)
        .args(["worker", "start"])
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let receipt =
        azami_worker::hook_receipts::socket_path_for_runtime(Some(&root.join("runtime"))).unwrap();
    receipt_socket::wait_for_listener(
        &receipt.with_file_name("claude.sock"),
        tokio::time::Instant::now() + Duration::from_secs(10),
    )
    .await
    .expect("Worker opened the managed Claude relay");
    let mut launcher = fixture_command(&root, &std::env::current_exe().unwrap())
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("AZAMI_NATIVE_SEAT_CONTROL", &socket)
        .env("AZAMI_FIXTURE_MANAGED_LAUNCH", "1")
        .env("FIXTURE_STARTUP_SOCKETS", &sockets.0)
        .env(
            "AZAMI_FIXTURE_NATIVE_BINARY",
            std::env::current_exe().unwrap(),
        )
        .args([
            "--exact",
            "native_seats::native_seat_fixture_entry",
            "--nocapture",
        ])
        .stdin(terminal.slave.try_clone().unwrap())
        .stdout(terminal.slave.try_clone().unwrap())
        .stderr(terminal.slave.try_clone().unwrap())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let accept = || async {
        timeout(Duration::from_secs(20), listener.accept())
            .await
            .unwrap()
            .unwrap()
            .0
    };
    let mut child = accept().await;
    let launch_target = |child: &tokio::net::UnixStream| {
        let pid = u32::try_from(child.peer_cred().unwrap().pid().unwrap()).unwrap();
        azami_worker::claude::native_foreground(pid).unwrap().0
    };
    let first_target = launch_target(&child);
    let lead_pid = leader.child.id().unwrap();
    let (lead_target, _) = azami_worker::claude::native_foreground(lead_pid).unwrap();
    let stamp = azami_plugin::claude_process::process_stamp(
        lead_pid,
        azami_plugin::unix_process::worker_effective_uid().unwrap(),
    )
    .unwrap()
    .0;
    let session = format!("claude:tty:{lead_pid}:{stamp}:leader");
    let source = azami_cli::enrolled_create_source((&lead_target.0, &session), &()).unwrap();
    let client = fixture_worker_client(&fixture);
    let initial = timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(view) = azami_cli::read_enrolled_panes(&client, &source).await
                && let Some(a) = view
                    .panes
                    .iter()
                    .find(|row| row.pane.pane_id == lead_target.0 && row.binding_revision.is_some())
                && let Some(b) = view.panes.iter().find(|row| {
                    row.pane.pane_id == first_target.0 && row.binding_revision.is_some()
                })
            {
                break [a.clone(), b.clone()];
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("Worker observes both native seats");
    let old_session = initial[1].pane.session.session_id.clone();
    let seats = [("lead", "leader"), ("review", "reviewer")]
        .into_iter()
        .zip(initial)
        .map(|((role, member), pane)| SeatAdd {
            role_id: role.into(),
            member_id: member.into(),
            target: SeatTarget {
                node_id: pane.node_id,
                pane_id: pane.pane.pane_id.clone(),
                session_id: pane.pane.session.session_id.clone(),
                binding_revision: pane.binding_revision.unwrap(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .collect();
    let created = fixture_operator::seed_retained_team(&fixture.database_url, StartRunRequest {
        team_name: "entry-compat".into(),
        command_id: "entry-compat".into(),
        formation_toml: "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: seats,
        ..Default::default()
    }).await;
    assert_eq!(created.0, TEAM);

    let fresh = ["member", "move", "reviewer", "--fresh", "--team", TEAM];
    timeout(Duration::from_secs(10), async {
        loop {
            let (status, _, stderr) = leader.response(&fresh, None).await;
            assert_ne!(status, Some(0), "a running child must refuse restart");
            let rejected: serde_json::Value = serde_json::from_str(&stderr).unwrap();
            let code = rejected["code"].as_str().unwrap();
            if code.ends_with("managed_child_running") {
                break;
            }
            assert!(code.ends_with("managed_parent_unavailable"), "{rejected}");
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("managed parent registers the live child");

    if !fail_successor {
        let worker_pid = worker.id();
        fixture.restart(binary).await;
        timeout(Duration::from_secs(10), async {
            loop {
                let (status, stdout, _) = leader.response(&["pane", "list"], None).await;
                if status == Some(0)
                    && serde_json::from_str::<serde_json::Value>(&stdout).unwrap()["result"]
                        ["contexts"][0]["result"]["targets"].as_array().is_some_and(|targets| {
                            targets.iter().any(|row| row["target_id"] == first_target.0
                                && row["freshness"] == "current")
                        })
                {
                    break;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the same Worker observes the living Claude after Server replacement");
        assert_eq!(worker.id(), worker_pid);
    }

    if fail_successor {
        std::fs::write(root.join("fail-claude-start"), b"").unwrap();
    }
    child
        .write_all(b"[[\"fixture-exit\"],null]\n")
        .await
        .unwrap();
    drop(child);
    timeout(Duration::from_secs(5), async {
        loop {
            let view = azami_cli::read_enrolled_panes(&client, &source)
                .await
                .unwrap();
            if view
                .panes
                .iter()
                .all(|row| row.pane.pane_id != first_target.0)
            {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the exited native child no longer has an observation");
    let reserved = timeout(Duration::from_secs(10), async {
        loop {
            let (status, stdout, stderr) = leader.response(&fresh, None).await;
            if status == Some(0) {
                break serde_json::from_str::<serde_json::Value>(&stdout).unwrap();
            }
            let rejected: serde_json::Value = serde_json::from_str(&stderr).unwrap();
            assert!(
                rejected["code"].as_str().is_some_and(|code| {
                    code.ends_with("managed_child_running")
                        || code.ends_with("managed_parent_unavailable")
                }),
                "{rejected}"
            );
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("coordinator can reserve a restart after a clean exit");
    assert_eq!(reserved["result"]["phase"], "reserved");
    let command = reserved["result"]["command_id"].as_str().unwrap();
    let next_command = reserved["result"]["next_commands"][0].as_str().unwrap();
    assert!(next_command.contains("--command-id=") && next_command.contains(command));
    let replacement = if fail_successor {
        None
    } else {
        Some(accept().await)
    };
    if let Some(replacement) = &replacement {
        assert_eq!(launch_target(replacement), first_target);
    }
    let inspect = [
        "member",
        "move",
        "reviewer",
        "--fresh",
        "--team",
        TEAM,
        "--command-id",
        command,
    ];
    let settled = timeout(Duration::from_secs(10), async {
        loop {
            let answer = leader.run(&inspect, None).await;
            match answer["result"]["phase"].as_str() {
                Some("seated" | "unseated") => break answer,
                Some("reserved" | "claimed") => sleep(Duration::from_millis(25)).await,
                _ => panic!("{answer}"),
            }
        }
    })
    .await
    .expect("restart settles after launch");
    let storage = Storage::connect(&fixture.database_url).await.unwrap();
    let events = history(&storage).await;
    if fail_successor {
        assert_eq!(settled["result"]["phase"], "unseated");
        assert!(settled["result"]["successor_member_id"].is_null());
        assert!(
            settled["result"]["message"]
                .as_str()
                .unwrap()
                .contains("Inspect the terminal and Team")
        );
        assert_eq!(settled["result"]["next_commands"], serde_json::json!([]));
        let run = azami_formation::Run::replay(
            &events
                .into_iter()
                .map(|row| row.entry.event)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let old = run.seat_binding(&MemberId("reviewer".into())).unwrap();
        assert_eq!(old.session_id, old_session);
    } else {
        assert_eq!(settled["result"]["phase"], "seated");
        let successor = settled["result"]["successor_member_id"].as_str().unwrap();
        assert_ne!(successor, "reviewer");
        assert_eq!(settled["result"]["role_id"], "review");
        let binding = events
            .iter()
            .find_map(|row| match &row.entry.event.transition {
                RunTransition::ChangeSeat(azami_formation::SeatingChange::Transfer {
                    successor: member,
                    binding,
                    ..
                }) if member.0 == successor => Some(binding),
                _ => None,
            })
            .unwrap();
        assert_eq!(binding.pane_id, first_target.0);
        assert_ne!(binding.session_id, old_session);
        let session = azami_formation::PlainClaudeSession::parse(&binding.session_id)
            .unwrap()
            .conversation;
        let capture = socket.with_extension(format!("{session}.input"));
        let input = async |expected| {
            timeout(Duration::from_secs(10), async {
                loop {
                    let seen = std::fs::read_to_string(&capture).unwrap_or_default();
                    if seen.contains(expected) {
                        break seen;
                    }
                    sleep(Duration::from_millis(25)).await;
                }
            })
            .await
            .expect("replacement Claude socket received the input")
        };
        let message = "Message to the restarted Claude";
        leader
            .run(
                &["message", "write", "member", "review", "--team", TEAM],
                Some(message),
            )
            .await;
        assert_eq!(input(message).await.matches(message).count(), 1);
        let summary = "Task for the restarted Claude";
        leader
            .run(
                &[
                    "task",
                    "create",
                    "review",
                    "--summary",
                    summary,
                    "--team",
                    TEAM,
                ],
                None,
            )
            .await;
        let seen = input(summary).await;
        assert_eq!(seen.matches(summary).count(), 1);
        assert_eq!(seen.matches(message).count(), 1);
    }

    drop(replacement);
    let parent = launcher.id().unwrap();
    timeout(Duration::from_secs(5), async {
        while azami_worker::claude::native_foreground(parent).is_none() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("launcher reclaimed the fixture terminal");
    drop(terminal);
    launcher.kill().await.unwrap();
    leader.finish().await;
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
}
