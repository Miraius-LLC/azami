#![cfg(unix)]

use std::{
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use azami_client::{
    Client, ClientError, Credential, ObservationSnapshot, ObservedPane, ObservedSession, SeatAdd,
    SeatTarget, StartRunRequest, WorkerHandshake, WorkerObservationReport,
    formation_entry::{Intent, PrepareFormationEntryRequest},
};
use secrecy::SecretString;
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{TcpStream, UnixListener},
    process::{Child, Command},
    time::{sleep, timeout},
};

const CURRENT: &str = env!("CARGO_BIN_EXE_azami");
const OPERATOR: &str = "local-operator";
const OPERATOR_DIGEST: &str = "e89ea0f9ebb9513d9e60a9155fcd81ba6704ff8a473b65257f36a28b6785f472";
const TEAM: &str = "run:entry-compat";
const PANE: &str = "fixture-pane";
const SESSION: &str = r#"["fixture","claude","fixture-session"]"#;

struct Fixture {
    directory: TempDir,
    origin: String,
    socket: PathBuf,
    _server: Child,
}

impl Fixture {
    async fn start(binary: &Path, release: bool) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let api = TcpListener::bind("127.0.0.1:0").unwrap();
        let health = TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, health_address) = (api.local_addr().unwrap(), health.local_addr().unwrap());
        let path = directory.path();
        std::fs::create_dir_all(path.join("config/azami")).unwrap();
        std::fs::create_dir_all(path.join("home")).unwrap();
        let configuration = path.join("server.toml");
        let database = path.join("fixture.sqlite");
        std::fs::write(
            &configuration,
            format!(
                "listen = '{address}'\nhealth_port = {}\ndatabase_url = 'sqlite://{}?mode=rwc'\nclient_token_sha256 = '{OPERATOR_DIGEST}'\n",
                health_address.port(),
                database.display(),
            ),
        )
        .unwrap();
        let origin = format!("http://{address}");
        std::fs::write(
            path.join("config/azami/config.toml"),
            format!("version = 1\nserver_url = '{origin}'\n"),
        )
        .unwrap();
        let socket = path.join("herdr.sock");
        let mut command = fixture_command(path, binary);
        command.args(["server", "--config"]).arg(configuration);
        if !release {
            command.arg("start");
        }
        drop((api, health));
        let mut server = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        timeout(Duration::from_secs(10), async {
            while !ready(health_address).await {
                assert!(
                    server.try_wait().unwrap().is_none(),
                    "fixture Server exited"
                );
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("fixture Server ready");
        Self {
            directory,
            origin,
            socket,
            _server: server,
        }
    }

    async fn invoke(&self, binary: &Path, args: &[&str]) -> (bool, serde_json::Value) {
        let output = fixture_command(self.directory.path(), binary)
            .env("HERDR_PANE_ID", PANE)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &self.socket)
            .args(["--lang", "en", "--json"])
            .args(args)
            .output()
            .await
            .unwrap();
        let success = output.status.success();
        let data = if success {
            &output.stdout
        } else {
            &output.stderr
        };
        let value = serde_json::from_slice(data).unwrap_or_else(|reason| {
            panic!("{args:?}: {reason}: {}", String::from_utf8_lossy(data))
        });
        (success, value)
    }
}

fn fixture_command(path: &Path, binary: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .env_clear()
        .current_dir(path)
        .env("HOME", path.join("home"))
        .env("XDG_CONFIG_HOME", path.join("config"))
        .env("XDG_DATA_HOME", path.join("data"))
        .env(azami_config::CLIENT_TOKEN_ENV, OPERATOR);
    command
}

async fn ready(address: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect(address).await else {
        return false;
    };
    if stream
        .write_all(b"GET /readyz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .is_err()
    {
        return false;
    }
    let mut response = [0; 12];
    stream.read_exact(&mut response).await.is_ok() && &response == b"HTTP/1.1 200"
}

fn member_show_preparation() -> PrepareFormationEntryRequest {
    let intent = Intent::MemberShow;
    PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        team_id: TEAM.into(),
        pane_id: PANE.into(),
        session_id: SESSION.into(),
        payload_digest: intent.payload_digest().to_vec(),
        ..Default::default()
    }
}

fn normalized_member_view(mut response: serde_json::Value) -> serde_json::Value {
    for context in response["result"]["contexts"].as_array_mut().unwrap() {
        for row in context["result"]["member_overview"]["members"]
            .as_array_mut()
            .unwrap()
        {
            if let Some(age) = row["observation"]["age_ms"].as_u64() {
                assert!(age < 20_000, "fixture observation should be current");
                row["observation"]["age_ms"] = serde_json::json!(0);
            }
        }
    }
    response
}

async fn compare_real_processes(
    server_binary: &Path,
    preceding_cli: &Path,
    release: bool,
    shared: bool,
) {
    let fixture = Fixture::start(server_binary, release).await;
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let pairing = operator.grant_worker_pairing().await.unwrap();
    let enrollment = Client::enroll_worker(&fixture.origin, 4_000, pairing.pairing_input)
        .await
        .unwrap();
    let credential = Credential::Worker(enrollment.credential.clone());
    let worker_client = Client::new(
        &fixture.origin,
        4_000,
        Credential::Worker(enrollment.credential.clone()),
    )
    .unwrap();
    let worker = worker_client
        .connect_input_worker(
            WorkerHandshake {
                heartbeat_interval_ms: 500,
                ..Default::default()
            },
            true,
        )
        .await
        .unwrap();
    worker
        .report_observations(
            1,
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: PANE.into(),
                    label: Some("fixture".into()),
                    session: ObservedSession {
                        session_id: SESSION.into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            })),
        )
        .await
        .unwrap();
    let picker = operator
        .read_picker_view(azami_client::ReadPickerViewRequest::default())
        .await
        .unwrap();
    let binding_revision = picker
        .panes
        .into_iter()
        .find(|view| view.pane.pane_id == PANE)
        .and_then(|view| view.binding_revision)
        .expect("current fixture binding");
    let result = operator
        .start_run(StartRunRequest {
            command_id: "entry-compat".into(),
            formation_toml:
                "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                    .into(),
            initial_seats: vec![SeatAdd {
                role_id: "lead".into(),
                member_id: "leader".into(),
                target: SeatTarget {
                    node_id: worker.node_id().into(),
                    pane_id: PANE.into(),
                    session_id: SESSION.into(),
                    binding_revision,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(result.run_id, TEAM);
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let store = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    );
    store
        .save_enrollment(&target, Ok(enrollment.credential))
        .unwrap();
    azami_config::save_worker_origin(
        &fixture.directory.path().join("config/azami/worker-origin"),
        &fixture.origin,
    )
    .unwrap();

    let listener = UnixListener::bind(&fixture.socket).unwrap();
    let herdr = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut input = String::new();
                stream.read_line(&mut input).await.unwrap();
                let response = if input.contains("events.subscribe") {
                    r#"{"id":"observations","result":{"type":"subscription_started"}}"#
                } else {
                    assert!(input.contains("session.snapshot"));
                    r#"{"id":"snapshot","result":{"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"fixture-pane","agent_session":{"source":"fixture","agent":"claude","kind":"id","value":"fixture-session"}}]}}}"#
                };
                let _ = stream
                    .get_mut()
                    .write_all(format!("{response}\n").as_bytes())
                    .await;
                let _ = stream.read_line(&mut input).await;
            });
        }
    });

    let prepare = Client::new(&fixture.origin, 4_000, credential).unwrap();
    let prepared = prepare
        .prepare_formation_entry(member_show_preparation())
        .await
        .unwrap();
    assert_eq!(prepared.is_some(), shared);
    let unauthorized = Client::new(
        &fixture.origin,
        4_000,
        Credential::Worker(SecretString::from("fixture-unknown")),
    )
    .unwrap();
    assert!(matches!(
        unauthorized
            .prepare_formation_entry(member_show_preparation())
            .await,
        Err(ClientError::RemoteAuthenticationRejected)
    ));

    let current = Path::new(CURRENT);
    let member_args = ["member", "show", "--team", TEAM];
    let shown = fixture.invoke(current, &member_args).await;
    if release {
        // Release 0.0.2 predates member discovery. Compare the Operator view
        // and preserve the preceding CLI's failure to discover a seated Member.
        let preceding = fixture.invoke(preceding_cli, &member_args).await;
        assert!(!shown.0, "{shown:?}");
        assert_eq!(shown.1["code"], preceding.1["code"]);
    } else {
        let preceding = fixture.invoke(preceding_cli, &member_args).await;
        assert!(shown.0 && preceding.0, "{shown:?} {preceding:?}");
        assert_eq!(
            normalized_member_view(shown.1.clone()),
            normalized_member_view(preceding.1),
        );
        assert!(shown.1.to_string().contains("leader"));
    }
    let current_status = fixture
        .invoke(current, &["team", "show", "--team", TEAM, "--operator"])
        .await;
    assert!(current_status.0, "{current_status:?}");
    if release {
        let old = std::env::var_os("AZAMI_TEST_COMPAT_RELEASE").unwrap();
        let old_status = fixture
            .invoke(Path::new(&old), &["status", "--run", TEAM])
            .await;
        assert!(old_status.0, "{old_status:?}");
        let (old, new) = (&old_status.1["result"], &current_status.1["result"]);
        assert_eq!(old["run_id"], TEAM);
        assert_eq!(new["team_id"], TEAM);
        for field in ["formation_id", "ended", "seated_roles", "ledger_sequence"] {
            assert!(!old[field].is_null(), "{field}: {old}");
            assert_eq!(old[field], new[field], "{field}");
        }
        assert_eq!(old["open_assignments"], new["open_tasks"]);
        assert_eq!(old["canceled_assignments"], new["canceled_tasks"]);
    }
    eprintln!(
        "binary compatibility: release={release}, shared={shared}, member_show={}",
        shown
            .1
            .get("code")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("ok")
    );
    herdr.abort();
}

#[tokio::test]
#[ignore = "requires the preceding Homebrew release and a clean preceding develop binary"]
async fn shared_entry_interoperates_with_preceding_binaries() {
    let release = PathBuf::from(std::env::var_os("AZAMI_TEST_COMPAT_RELEASE").unwrap());
    let develop = PathBuf::from(std::env::var_os("AZAMI_TEST_COMPAT_DEVELOP").unwrap());
    compare_real_processes(&release, &develop, true, false).await;
    compare_real_processes(&develop, &develop, false, false).await;
    compare_real_processes(Path::new(CURRENT), &develop, false, true).await;
}
