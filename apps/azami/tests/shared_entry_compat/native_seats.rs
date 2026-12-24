use super::*;
use azami_formation::{MemberId, RunEvent, RunId, RunTransition, Task, TaskId};
use azami_storage::{LedgerActor, NewLedgerEvent, Storage};

use super::fixture_terminal as pairing_terminal;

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
    rustix::process::setsid().unwrap();
    rustix::process::ioctl_tiocsctty(std::io::stdin()).unwrap();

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

    let accepts = tokio::spawn(async move {
        while let Ok((mut peer, _)) = native.accept().await {
            tokio::spawn(async move {
                let _ = tokio::io::copy(&mut peer, &mut tokio::io::sink()).await;
            });
        }
    });
    let mut controls = BufReader::new(tokio::net::UnixStream::connect(socket).await.unwrap());
    let mut request = String::new();
    while controls.read_line(&mut request).await.unwrap() != 0 {
        let (args, body): (Vec<String>, Option<String>) = serde_json::from_str(&request).unwrap();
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
