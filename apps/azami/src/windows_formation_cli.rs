//! Runs the Windows proof path with real process ancestry and a loopback Ledger.

#[path = "../tests/support/fixture_operator.rs"]
mod fixture_operator;

use std::{
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use azami_client::{Client, Credential, SeatAdd, SeatTarget, StartRunRequest};
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, OsKeyring,
};
use azami_plugin::{TargetId, windows_process::Process, worker::WindowsForeground};
use clap::FromArgMatches as _;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::TcpListener,
    process::{Child, Command},
    sync::{mpsc, watch},
    task::JoinSet,
    time::timeout,
};

use crate::{
    owned_mcp::{self, Hello},
    owned_worker::{
        self,
        windows::{WindowsOwnedHost, WindowsTerminal},
    },
};

const TEST: &str =
    "windows_formation_cli::verified_windows_caller_writes_and_closes_a_task_and_team";
const PANE: &str = "fixture-pane";
const TEAM: &str = "run:windows-seat-fixture";
const TASK: &str = "task:windows-task-fixture";
const KEY: [u8; 32] = [11; 32];

fn child(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", TEST, "--ignored", "--nocapture"])
        .env("AZAMI_WINDOWS_CLI_FIXTURE", mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    command
}

fn cli(args: &[&str]) -> Command {
    // The Worker authenticates the executable image of every pipe client.
    let mut command = child("command");
    command.env(
        "AZAMI_WINDOWS_CLI_ARGUMENTS",
        serde_json::to_string(args).unwrap(),
    );
    command
}

async fn read_marker(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    prefix: &str,
) -> String {
    loop {
        let line = lines
            .next_line()
            .await
            .unwrap()
            .expect("fixture ended before phase signal");
        if let Some(marker) = line.strip_prefix(prefix) {
            return marker.into();
        }
        eprintln!("{line}");
    }
}

async fn signal(child: &mut Child) {
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"go\n")
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "uses the owned Worker rendezvous in an isolated Windows logon"]
async fn verified_windows_caller_writes_and_closes_a_task_and_team() {
    timeout(Duration::from_secs(35), async {
        match std::env::var("AZAMI_WINDOWS_CLI_FIXTURE").as_deref() {
            Ok("setup") => {
                let path = azami_config::worker_origin_path(None, None).unwrap();
                let origin = std::env::var("AZAMI_SERVER_URL").unwrap();
                azami_config::save_worker_origin(&path, &origin).unwrap();
            }
            Ok("owner") => owner().await,
            Ok("provider") => provider().await,
            Ok("tool") => {
                let pipe = owned_worker::windows::rendezvous().unwrap();
                let mut stream = owned_mcp::connect(&pipe, Hello::Tool { key: &KEY })
                    .await
                    .unwrap();
                owned_mcp::acknowledged(&mut stream).await.unwrap();
                std::future::pending::<()>().await;
            }
            Ok("command") => execute().await,
            _ => tokio::task::LocalSet::new().run_until(exercise()).await,
        }
    })
    .await
    .expect("Windows seated CLI fixture deadline");
}

async fn owner() {
    let mut provider = child("provider").stdout(Stdio::inherit()).spawn().unwrap();
    let pid = provider.id().unwrap();
    println!("PROVIDER={pid}");
    let mut gates = BufReader::new(tokio::io::stdin()).lines();
    gates.next_line().await.unwrap().unwrap();
    let pipe = owned_worker::windows::rendezvous().unwrap();
    let image = owned_worker::windows::image(&std::env::current_exe().unwrap()).unwrap();
    let epoch = std::env::var("AZAMI_WINDOWS_CLI_EPOCH").unwrap();
    let mut stream = owned_mcp::connect(
        &pipe,
        Hello::Owner {
            key: &KEY,
            id: &[2; 16],
            pane: PANE,
            provider_pid: pid,
            provider_image: image,
            epoch: &epoch,
            team: "",
            member: "",
            task_delivery_supported: false,
            message_delivery_supported: false,
            resume: false,
        },
    )
    .await
    .unwrap();
    owned_mcp::acknowledged(&mut stream).await.unwrap();
    signal(&mut provider).await;
    stream.write_u8(1).await.unwrap();
    owned_mcp::acknowledged(&mut stream).await.unwrap();
    println!("OWNER_VERIFIED");
    gates.next_line().await.unwrap().unwrap();
    signal(&mut provider).await;
    assert!(provider.wait().await.unwrap().success());
}

async fn provider() {
    let mut gates = BufReader::new(tokio::io::stdin()).lines();
    gates.next_line().await.unwrap().unwrap();
    let _tool = child("tool").spawn().unwrap();
    gates.next_line().await.unwrap().unwrap();
    message_lookup().await;
    for (arguments, body) in [
        (
            vec![
                "task",
                "create",
                "lead",
                "--team",
                TEAM,
                "--summary",
                "Check CLI",
                "--acceptance",
                "Result recorded",
                "--command-id",
                "windows-task-fixture",
            ],
            "",
        ),
        (
            vec!["task", "write", TASK, "--team", TEAM, "--kind", "result"],
            "Windows Result",
        ),
        (vec!["task", "close", TASK, "--team", TEAM], ""),
        (vec!["team", "close", TEAM], ""),
    ] {
        let mut invocation = cli(&arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = invocation.stdin.take().unwrap();
        input.write_all(body.as_bytes()).await.unwrap();
        drop(input);
        let result = invocation.wait_with_output().await.unwrap();
        assert!(
            result.status.success(),
            "{arguments:?}\n{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let ended = cli(&["team", "show", TEAM])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    assert!(ended.status.success(), "{ended:?}");
    let status = json_output(&ended.stdout);
    let contexts = status["result"]["contexts"].as_array().unwrap();
    let [coordinator] = contexts.as_slice() else {
        panic!("expected the final coordinator's status: {status}");
    };
    assert_eq!(coordinator["actor"]["team_id"], TEAM);
    assert_eq!(coordinator["actor"]["member_id"], "lead");
    assert_eq!(coordinator["result"]["ended"], true);
}

async fn message_lookup() {
    let sent = input_command(
        &["message", "write", "coordinator", "--team", TEAM],
        "Windows Message",
    )
    .await;
    assert!(sent.status.success(), "{sent:?}");
    let receipt = json_output(&sent.stdout);
    let receipt = &receipt["result"];
    let command_id = receipt["command_id"].as_str().unwrap();
    let message_id = receipt["message_id"].as_str().unwrap();
    let lookup = ["message", "write", "--team", TEAM, "-c", command_id];

    let null = cli(&lookup).stdin(Stdio::null()).output().await.unwrap();
    let empty_pipe = input_command(&lookup, "").await;
    for output in [null, empty_pipe] {
        assert!(output.status.success(), "{output:?}");
        let actual = json_output(&output.stdout);
        assert_eq!(actual["result"]["command_id"], command_id);
        assert_eq!(actual["result"]["message_id"], message_id);
    }

    let with_body = input_command(&lookup, "Windows Message").await;
    assert!(!with_body.status.success(), "{with_body:?}");
    assert!(
        String::from_utf8_lossy(&with_body.stderr)
            .contains("cannot be combined with a destination or body input"),
        "{with_body:?}"
    );
    let with_destination = cli(&[lookup.as_slice(), &["coordinator"]].concat())
        .stdin(Stdio::null())
        .output()
        .await
        .unwrap();
    assert!(!with_destination.status.success(), "{with_destination:?}");
    let error = String::from_utf8_lossy(&with_destination.stderr);
    assert!(error.contains("ArgumentConflict"), "{with_destination:?}");
}

async fn input_command(args: &[&str], body: &str) -> std::process::Output {
    let mut child = cli(args).stderr(Stdio::piped()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(body.as_bytes()).await.unwrap();
    drop(input);
    child.wait_with_output().await.unwrap()
}

fn json_output(output: &[u8]) -> serde_json::Value {
    String::from_utf8_lossy(output)
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .expect("CLI returned JSON")
}

async fn execute() {
    let args: Vec<String> =
        serde_json::from_str(&std::env::var("AZAMI_WINDOWS_CLI_ARGUMENTS").unwrap()).unwrap();
    let matches = azami_cli::command_definition()
        .try_get_matches_from(["azami".to_owned()].into_iter().chain(args))
        .unwrap();
    let mut command = azami_cli::Command::from_arg_matches(&matches).unwrap();
    if let azami_cli::Command::Run { action } = &mut command {
        // The CLI normalizer selects Member mode without claiming a Member ID.
        action.set_member_actor(&azami_cli::MemberArgs {
            run: TEAM.into(),
            as_member: String::new(),
        });
    }
    let deadline = crate::formation_invocation_deadline(&command)
        .unwrap()
        .unwrap();
    let result = azami_client::formation_entry::with_invocation_deadline(deadline, async {
        let mut binding = None;
        if let azami_cli::Command::Message(args) = command {
            return Box::pin(crate::team_messages::run(
                args,
                true,
                azami_cli::Language::English,
            ))
            .await
            .map(|()| true);
        }
        match &command {
            azami_cli::Command::Run {
                action: azami_cli::RunSubcommand::Status { run, .. },
            } => Box::pin(crate::run_scoped_read(
                None,
                run.clone(),
                true,
                azami_cli::Language::English,
            ))
            .await
            .map(|()| true),
            azami_cli::Command::Run { .. } => {
                Box::pin(crate::formation_entry::dispatch_team_mutation(
                    &command,
                    &mut binding,
                    true,
                    azami_cli::Language::English,
                ))
                .await
            }
            _ => {
                Box::pin(crate::formation_entry::dispatch_single_task(
                    &mut command,
                    &mut binding,
                    &mut None,
                    true,
                    azami_cli::Language::English,
                ))
                .await
            }
        }
    })
    .await;
    if std::env::var_os("AZAMI_WINDOWS_CLI_EXPECT_OUTSIDE").is_some() {
        let error = result.expect_err("a caller outside the conversation must be rejected");
        let report = serde_json::to_value(error.report()).unwrap();
        assert_eq!(
            report["diagnostic"]["reason"], "member_pane_context_missing",
            "{report}"
        );
    } else {
        assert!(result.unwrap_or_else(|error| panic!("{:?}", error.report())));
    }
}

async fn loopback(parent: &Path, jobs: &mut JoinSet<()>) -> (String, String) {
    let api = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let health = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let listen = api.local_addr().unwrap();
    let origin = format!("http://{listen}");
    let database = format!("sqlite://{}?mode=rwc", parent.join("fixture.db").display());
    let config = parent.join("server.toml");
    std::fs::write(
        &config,
        format!(
            "listen = '{listen}'\nhealth_port = {}\ndatabase_url = {database:?}\n",
            health.local_addr().unwrap().port()
        ),
    )
    .unwrap();
    fixture_operator::FixtureOperator::register(&database, &origin, "fixture-operator").await;
    let config = azami_server::Config::load(Some(&config), None, None).unwrap();
    let (ready, mut started) = mpsc::unbounded_channel();
    let mut hooks = azami_core::Hooks::default();
    hooks.server_started.add(
        0,
        Box::new(move |_| {
            let _ = ready.send(());
        }),
    );
    jobs.spawn(async move {
        azami_server::serve_with_listeners(config, &hooks, api, health)
            .await
            .unwrap();
    });
    started.recv().await.unwrap();
    (origin, database)
}

async fn exercise() {
    let root = azami_config::test_fixtures::windows_profile().unwrap();
    let mut jobs = JoinSet::new();
    let (origin, database) = loopback(root.path(), &mut jobs).await;
    let worker_target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    let _cleanup =
        core::mem::DropGuard::new(&worker_target, |target| OsKeyring.forget(target).unwrap());
    let bearer = "fixture-windows-worker";
    let digest: [u8; 32] = <sha2::Sha256 as sha2::Digest>::digest(bearer.as_bytes()).into();
    let node = format!("node:{}", hex::encode(digest));
    let storage =
        azami_storage::Storage::open_ledger(&database, azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, &node, &origin, &digest)
        .await
        .unwrap();
    let worker_directory = root.path().join("azami/worker");
    CredentialStore::new(Some(worker_directory.join("credentials")), OsKeyring)
        .save_enrollment(&worker_target, Ok(bearer.into()))
        .unwrap();
    assert!(
        child("setup")
            .env("LOCALAPPDATA", root.path())
            .env("AZAMI_SERVER_URL", &origin)
            .stdout(Stdio::inherit())
            .status()
            .await
            .unwrap()
            .success()
    );

    let worker = Client::new(&origin, 2_000, Credential::Worker(bearer.into())).unwrap();
    let operator = Client::new(
        &origin,
        2_000,
        Credential::Client("fixture-operator".into()),
    )
    .unwrap();
    let shell = Process::open(std::process::id()).unwrap();
    let provider = Arc::new(AtomicU32::new(0));
    let foreground = Arc::clone(&provider);
    let host = Arc::new(
        WindowsOwnedHost::new(
            move |target: TargetId| {
                assert_eq!(target.0, PANE);
                let pid = foreground.load(Ordering::Acquire);
                Ok(WindowsTerminal {
                    instance: (shell.pid, shell.birth),
                    foreground: Box::pin(std::future::ready(Ok(WindowsForeground {
                        shell_pid: shell.pid,
                        pids: vec![pid],
                    }))),
                    running: Box::new(|| true),
                })
            },
            Box::new(|_, _| Box::pin(std::future::ready(Ok(None)))),
            Duration::from_millis(10),
        )
        .unwrap(),
    );
    let (active, mut connected) = watch::channel(None);
    let _relay =
        owned_worker::start_windows_dispatch(host.clone(), worker.clone(), connected.clone())
            .unwrap();
    let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
    let connection_worker = worker.clone();
    jobs.spawn_local(async move {
        azami_worker::run_foreground_worker(
            &connection_worker,
            timing,
            Some(Box::new(host)),
            std::future::pending(),
            (
                |_| (),
                |connection| {
                    active.send_replace(Some(connection.clone()));
                },
            ),
        )
        .await
        .unwrap();
    });
    let epoch = connected
        .wait_for(Option::is_some)
        .await
        .unwrap()
        .as_ref()
        .unwrap()
        .generation()
        .to_owned();
    let mut owner = child("owner")
        .env("AZAMI_WINDOWS_CLI_EPOCH", epoch)
        .env("LOCALAPPDATA", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("AZAMI_SERVER_URL", &origin)
        .spawn()
        .unwrap();
    let mut output = BufReader::new(owner.stdout.take().unwrap()).lines();
    let pid = read_marker(&mut output, "PROVIDER=").await.parse().unwrap();
    provider.store(pid, Ordering::Release);
    signal(&mut owner).await;
    read_marker(&mut output, "OWNER_VERIFIED").await;
    assert!(
        owned_mcp::native_caller().await.is_none(),
        "the shell is outside the owned conversation"
    );

    let pane = loop {
        let view = operator.read_picker_view(Default::default()).await.unwrap();
        if let Some(pane) = view
            .panes
            .into_iter()
            .find(|p| p.pane.pane_id == PANE && p.binding_revision.is_some())
        {
            break pane;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    let source = azami_cli::enrolled_create_source(
        (PANE, &pane.pane.session.session_id),
        &"windows-seat-fixture",
    )
    .unwrap();
    let team = worker.start_run(StartRunRequest {
        command_id: "windows-seat-fixture".into(), team_name: "windows-seat-fixture".into(),
        formation_toml: "version = 1\nid = 'windows-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n".into(),
        worker_create: source.into(),
        initial_seats: vec![SeatAdd {
            role_id: "lead".into(), member_id: "lead".into(),
            target: SeatTarget {
                node_id: pane.node_id, pane_id: PANE.into(), session_id: pane.pane.session.session_id.clone(),
                binding_revision: pane.binding_revision.unwrap(), ..Default::default()
            }.into(), ..Default::default()
        }],
        ..Default::default()
    }).await.unwrap();
    assert_eq!(team.run_id, TEAM);
    let outside = cli(&["team", "close", TEAM])
        .env("AZAMI_WINDOWS_CLI_EXPECT_OUTSIDE", "1")
        .env("LOCALAPPDATA", root.path())
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("AZAMI_SERVER_URL", &origin)
        .output()
        .await
        .unwrap();
    assert!(outside.status.success(), "{outside:?}");
    signal(&mut owner).await;
    assert!(owner.wait().await.unwrap().success());
    let run = azami_application::RunLifecycle::new(Arc::new(storage))
        .load_run(&azami_formation::RunId(TEAM.into()))
        .await
        .unwrap()
        .unwrap();
    assert!(run.is_ended());
    let task = run.task(&azami_formation::TaskId(TASK.into())).unwrap();
    assert!(task.is_closed());
    assert_eq!(task.reports().len(), 1);
    assert_eq!(task.reports()[0].kind, azami_formation::ReportKind::Result);
    assert_eq!(task.reports()[0].by.0, "lead");
}
