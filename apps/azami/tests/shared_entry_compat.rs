#![cfg(unix)]

#[cfg(all(
    feature = "bundled-herdr",
    any(target_os = "macos", target_os = "linux")
))]
#[path = "shared_entry_compat/claude_follow.rs"]
mod claude_follow;

#[cfg(feature = "bundled-herdr")]
#[path = "support/herdr_registration.rs"]
mod herdr_registration;

#[path = "support/fixture_operator.rs"]
mod fixture_operator;

#[path = "support/enrolled_worker.rs"]
mod enrolled_worker;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "shared_entry_compat/native_seats.rs"]
mod native_seats;
#[path = "support/receipt_socket.rs"]
mod receipt_socket;

use std::{
    collections::VecDeque,
    net::{SocketAddr, TcpListener},
    os::{
        fd::{AsFd as _, OwnedFd},
        unix::{
            fs::{DirBuilderExt as _, PermissionsExt as _},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

#[allow(dead_code)]
#[path = "../src/formation_copy.rs"]
mod formation_copy;

#[path = "../src/server_copy.rs"]
mod server_copy;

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
const REVIEW_SESSION: &str = "6e688cde-8d18-440c-9a85-b77809b99a24";
const SESSION: &str = r#"["fixture","codex","fixture-session"]"#;

struct FixtureDirectory(TempDir);

impl FixtureDirectory {
    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for FixtureDirectory {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        use std::io::{Read as _, Seek as _, SeekFrom, Write as _};

        const TAIL_BYTES: u64 = 32 * 1024;
        let mut stderr = std::io::stderr().lock();
        for name in [
            "server-startup.log",
            "native-delivery-server.log",
            "server.stderr.log",
            "worker.log",
            "worker.stderr.log",
            "claude-pty-peer.log",
        ] {
            let Ok(mut file) = std::fs::File::open(self.path().join(name)) else {
                continue;
            };
            let start = file
                .metadata()
                .map_or(0, |metadata| metadata.len().saturating_sub(TAIL_BYTES));
            let mut tail = Vec::new();
            if file.seek(SeekFrom::Start(start)).is_ok()
                && file.take(TAIL_BYTES).read_to_end(&mut tail).is_ok()
                && !tail.is_empty()
            {
                let _ = writeln!(
                    stderr,
                    "\n--- fixture {name} (tail) ---\n{}",
                    String::from_utf8_lossy(&tail)
                );
            }
        }
    }
}

fn fixture_log(path: &Path, name: &str) -> Stdio {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path.join(name))
        .unwrap()
        .into()
}

#[test]
fn fixture_logs_are_printed_only_on_failure() {
    const PROBE: &str = "AZAMI_TEST_FIXTURE_LOG_PROBE";
    const MARKER: &str = "worker output from the fixture";
    if let Ok(mode) = std::env::var(PROBE) {
        let directory = FixtureDirectory(tempfile::tempdir().unwrap());
        let status = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "printf '%s\n' \"$1\"; printf '%s\n' \"$1\" >&2",
                "fixture",
                MARKER,
            ])
            .stdout(fixture_log(directory.path(), "worker.log"))
            .stderr(fixture_log(directory.path(), "worker.stderr.log"))
            .status()
            .unwrap();
        assert!(status.success());
        assert_ne!(mode, "fail", "fixture log probe panicked");
        return;
    }

    for mode in ["pass", "fail"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "fixture_logs_are_printed_only_on_failure",
                "--nocapture",
            ])
            .env(PROBE, mode)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), mode == "pass");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        for name in ["worker.log", "worker.stderr.log"] {
            assert_eq!(stderr.contains(name), mode == "fail", "{stderr}");
        }
        assert_eq!(
            stderr.matches(MARKER).count(),
            if mode == "fail" { 2 } else { 0 }
        );
        assert!(!stdout.contains(MARKER), "{stdout}");
    }
}

struct Fixture {
    _saved_operator: fixture_operator::FixtureOperator,
    directory: FixtureDirectory,
    origin: String,
    socket: PathBuf,
    member_runtime: Option<PathBuf>,
    server: Child,
    health: SocketAddr,
    listeners: Option<[TcpListener; 2]>,
    database_url: String,
    trace: Option<RpcTrace>,
}

impl Fixture {
    async fn start(binary: &Path, release: bool) -> Self {
        Self::start_with_database(binary, release, None, false).await
    }

    async fn start_with_database(
        binary: &Path,
        release: bool,
        database_url: Option<&str>,
        traced: bool,
    ) -> Self {
        Self::start_with_reader_lifetime(binary, release, database_url, traced, None).await
    }

    async fn start_with_reader_lifetime(
        binary: &Path,
        release: bool,
        database_url: Option<&str>,
        traced: bool,
        reader_lifetime_ms: Option<u64>,
    ) -> Self {
        Self::start_before_spawn(
            binary,
            release,
            database_url,
            traced,
            reader_lifetime_ms,
            false,
            |_, _| {},
        )
        .await
    }

    async fn start_before_spawn(
        binary: &Path,
        release: bool,
        database_url: Option<&str>,
        traced: bool,
        reader_lifetime_ms: Option<u64>,
        recovery_admin: bool,
        before_spawn: impl FnOnce(SocketAddr, SocketAddr),
    ) -> Self {
        // Task wait checks the permissions of every checkpoint ancestor.
        let directory = FixtureDirectory(
            tempfile::Builder::new()
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap(),
        );
        let api = TcpListener::bind("127.0.0.1:0").unwrap();
        let health = TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, health_address) = (api.local_addr().unwrap(), health.local_addr().unwrap());
        let path = directory.path();
        std::fs::create_dir_all(path.join("config/azami")).unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(path.join("home"))
            .unwrap();
        std::fs::create_dir_all(path.join("runtime")).unwrap();
        let configuration = path.join("server.toml");
        let database = path.join("fixture.sqlite");
        let current = binary == Path::new(CURRENT);
        let database_url = database_url.map_or_else(
            || format!("sqlite://{}?mode=rwc", database.display()),
            str::to_owned,
        );
        let credential_lifetime = reader_lifetime_ms.map_or_else(String::new, |ms| {
            format!("member_credential_ttl_ms = {ms}\n")
        });
        let authentication = if current {
            String::new()
        } else {
            format!("client_token_sha256 = '{OPERATOR_DIGEST}'\n")
        };
        std::fs::write(
            &configuration,
            format!(
                "listen = '{address}'\nhealth_port = {}\ndatabase_url = {database_url:?}\n{authentication}{credential_lifetime}",
                health_address.port(),
            ),
        )
        .unwrap();
        let trace = if traced {
            Some(RpcTrace::start(address).await)
        } else {
            None
        };
        let origin = if recovery_admin {
            assert!(!traced);
            install_recovery_fixture_tls(path, &configuration, address)
        } else {
            format!(
                "http://{}",
                trace.as_ref().map_or(address, |proxy| proxy.address)
            )
        };
        std::fs::write(
            path.join("config/azami/config.toml"),
            format!("version = 1\nserver_url = '{origin}'\n"),
        )
        .unwrap();
        let socket = path.join("herdr.sock");
        let saved_operator = fixture_operator::FixtureOperator::save(path, &origin, OPERATOR);
        if current {
            fixture_operator::FixtureOperator::register(&database_url, &origin, OPERATOR).await;
        }
        // Older commands cannot receive bound listeners and require explicit ports.
        let listeners = (binary == Path::new(CURRENT)).then_some([api, health]);
        before_spawn(address, health_address);
        let server = Self::spawn(path, binary, release, health_address, listeners.as_ref()).await;
        Self {
            _saved_operator: saved_operator,
            directory,
            origin,
            socket,
            member_runtime: None,
            server,
            health: health_address,
            listeners,
            database_url,
            trace,
        }
    }

    async fn restart(&mut self, binary: &Path) {
        stop(&mut self.server).await;
        self.start_server(binary).await;
    }

    async fn start_server(&mut self, binary: &Path) {
        if binary != Path::new(CURRENT) {
            // A rollback to the preceding binary must bind its own ports.
            self.listeners = None;
        }
        self.server = Self::spawn(
            self.directory.path(),
            binary,
            false,
            self.health,
            self.listeners.as_ref(),
        )
        .await;
    }

    async fn spawn(
        path: &Path,
        binary: &Path,
        release: bool,
        health_address: SocketAddr,
        listeners: Option<&[TcpListener; 2]>,
    ) -> Child {
        let (mut command, channel) = match listeners {
            Some(listeners) => {
                let (command, channel) = bound_server_command(path, listeners);
                (command, Some(channel))
            }
            None => {
                let mut command = fixture_command(path, binary);
                command
                    .args(["server", "--config"])
                    .arg(path.join("server.toml"))
                    .stdin(Stdio::null());
                if !release {
                    command.arg("start");
                }
                (command, None)
            }
        };
        let native_log = "native-delivery-server.log";
        let lost_outcome = path.join("lose-direct-outcome-ack");
        if lost_outcome.exists() {
            command.env("AZAMI_TEST_LOSE_DIRECT_OUTCOME_ACK", lost_outcome);
        }
        let log = if path.join(native_log).exists() {
            native_log
        } else {
            "server-startup.log"
        };
        let mut server = command
            .stdout(fixture_log(path, log))
            .stderr(fixture_log(path, "server.stderr.log"))
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        drop(command);
        if let Some(mut channel) = channel {
            let ready = async { assert_eq!(channel.read_u8().await.unwrap(), 1) };
            tokio::select! {
                biased;
                status = server.wait() => panic!("fixture Server exited before readiness: {status:?}"),
                result = timeout(Duration::from_secs(10), ready) => result.expect("fixture Server ready"),
            }
            return server;
        }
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
        server
    }

    async fn invoke(&self, binary: &Path, args: &[&str]) -> (bool, serde_json::Value) {
        let (status, value) = self.invoke_from(binary, PANE, args, None, true).await;
        (status.success(), value)
    }

    fn member_command(&self, binary: &Path, pane: &str) -> Command {
        let mut command = fixture_command(self.directory.path(), binary);
        if let Some(runtime) = &self.member_runtime {
            command.env("XDG_RUNTIME_DIR", runtime);
        }
        command
            .env("HERDR_PANE_ID", pane)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &self.socket);
        command
    }

    // Keep local terminal discovery separate from observations sent to the Server.
    #[cfg(feature = "bundled-herdr")]
    fn publish_local_terminal(&self) -> receipt_socket::FixtureTargets {
        receipt_socket::serve_fixture_targets(self.bind_local_terminal(), &self.socket)
    }

    #[cfg(not(feature = "bundled-herdr"))]
    fn publish_local_terminal(&self) -> azami_worker::hook_receipts::Listener {
        self.bind_local_terminal()
    }

    fn bind_local_terminal(&self) -> azami_worker::hook_receipts::Listener {
        let runtime = self
            .member_runtime
            .clone()
            .unwrap_or_else(|| self.directory.path().join("runtime"));
        let receipt = azami_worker::hook_receipts::socket_path_for_runtime(Some(&runtime)).unwrap();
        let worker = azami_worker::hook_receipts::Listener::bind(&receipt).unwrap();
        worker.publish_provider_socket(&self.socket).unwrap();
        worker
    }

    async fn invoke_from(
        &self,
        binary: &Path,
        pane: &str,
        args: &[&str],
        body: Option<&str>,
        operator: bool,
    ) -> (ExitStatus, serde_json::Value) {
        let mut command = self.member_command(binary, pane);
        if !operator {
            command.env_remove(azami_config::CLIENT_TOKEN_ENV);
        }
        let mut child = command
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
        let output = timeout(Duration::from_secs(10), child.wait_with_output())
            .await
            .unwrap_or_else(|_| panic!("fixture CLI deadline: {args:?} from {pane}"))
            .unwrap();
        let data = if output.status.success() {
            &output.stdout
        } else {
            &output.stderr
        };
        let value = serde_json::from_slice(data).unwrap_or_else(|reason| {
            panic!("{args:?}: {reason}: {}", String::from_utf8_lossy(data))
        });
        (output.status, value)
    }
}

fn bound_server_command(
    path: &Path,
    listeners: &[TcpListener; 2],
) -> (Command, tokio::net::UnixStream) {
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    use std::{io::IoSlice, mem::MaybeUninit};

    let (parent, child) = UnixStream::pair().unwrap();
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    let descriptors = listeners.each_ref().map(|listener| listener.as_fd());
    assert!(control.push(SendAncillaryMessage::ScmRights(&descriptors)));
    assert_eq!(
        sendmsg(
            &parent,
            &[IoSlice::new(&[1])],
            &mut control,
            SendFlags::empty()
        )
        .unwrap(),
        1
    );
    parent.set_nonblocking(true).unwrap();
    let mut command = fixture_command(path, &std::env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "serve_fixture_with_bound_listeners",
            "--nocapture",
        ])
        .stdin(Stdio::from(OwnedFd::from(child)));
    (command, tokio::net::UnixStream::from_std(parent).unwrap())
}

#[test]
#[ignore = "child process launched by the compatibility fixture"]
fn serve_fixture_with_bound_listeners() {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
    use std::{
        io::{IoSliceMut, Write as _},
        mem::MaybeUninit,
    };

    let channel = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut marker = [0];
    let received = recvmsg(
        &channel,
        &mut [IoSliceMut::new(&mut marker)],
        &mut control,
        RecvFlags::empty(),
    )
    .unwrap();
    assert_eq!((received.bytes, marker), (1, [1]));
    let mut messages = control.drain();
    let Some(RecvAncillaryMessage::ScmRights(mut descriptors)) = messages.next() else {
        panic!("fixture Server requires both bound listeners");
    };
    let api = TcpListener::from(descriptors.next().unwrap());
    let health = TcpListener::from(descriptors.next().unwrap());
    assert!(descriptors.next().is_none());
    tracing_subscriber::fmt()
        .json()
        .with_writer(std::io::stdout)
        .with_current_span(false)
        .with_span_list(false)
        .init();
    let config = server_copy::configure_server(
        azami_server::Config::load(Some(Path::new("server.toml")), None, None).unwrap(),
    );
    let mut hooks = azami_core::Hooks::default();
    hooks.server_started.add(
        0,
        Box::new(move |_| {
            (&channel)
                .write_all(&[1])
                .expect("signal fixture Server readiness");
        }),
    );
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            api.set_nonblocking(true).unwrap();
            health.set_nonblocking(true).unwrap();
            azami_server::serve_with_listeners(
                config,
                &hooks,
                tokio::net::TcpListener::from_std(api).unwrap(),
                tokio::net::TcpListener::from_std(health).unwrap(),
            )
            .await
            .unwrap();
        });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_fixture_starts_keep_both_ports_owned_at_handoff() {
    fn assert_reserved(address: SocketAddr) {
        let error = TcpListener::bind(address).expect_err("fixture released its listener");
        assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
    }

    let mut fixtures = tokio::task::JoinSet::new();
    for _ in 0..4 {
        fixtures.spawn(async {
            let mut fixture = Fixture::start_before_spawn(
                Path::new(CURRENT),
                false,
                None,
                false,
                None,
                false,
                |api, health| {
                    assert_reserved(api);
                    assert_reserved(health);
                },
            )
            .await;
            let address = fixture.listeners.as_ref().unwrap()[0].local_addr().unwrap();
            assert!(ready(fixture.health).await);
            stop(&mut fixture.server).await;
            assert_reserved(address);
            assert_reserved(fixture.health);
            fixture.start_server(Path::new(CURRENT)).await;
            assert!(ready(fixture.health).await);
            stop(&mut fixture.server).await;
        });
    }
    while let Some(fixture) = fixtures.join_next().await {
        fixture.unwrap();
    }
}

fn fixture_command(path: &Path, binary: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .env_clear()
        .current_dir(path)
        .env("HOME", path.join("home"))
        .env(
            "XDG_STATE_HOME",
            path.canonicalize().unwrap().join("home/.local/state"),
        )
        .env("XDG_CONFIG_HOME", path.join("config"))
        .env("XDG_DATA_HOME", path.join("data"))
        .env("XDG_RUNTIME_DIR", path.join("runtime"));
    if binary != Path::new(CURRENT) {
        command.env(azami_config::CLIENT_TOKEN_ENV, OPERATOR);
    }
    let ca = path.join("ca.pem");
    if ca.is_file() {
        command.env("SSL_CERT_FILE", ca);
    }
    let native_bin = path.join("native-bin");
    if native_bin.is_dir() {
        command.env("PATH", native_bin);
    }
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
    let enrollment = enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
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
    assert_eq!(worker.node_id(), enrollment.node_id);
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
            team_name: "fixture-one".into(),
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
                    r#"{"id":"snapshot","result":{"type":"session_snapshot","snapshot":{"panes":[{"pane_id":"fixture-pane","agent_session":{"source":"fixture","agent":"codex","kind":"id","value":"fixture-session"}}]}}}"#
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
        // Release 0.0.2 predates Member discovery. Preserve the preceding
        // CLI's failure to discover a seated Member.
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
    let current_status = fixture.invoke(current, &["team", "show", TEAM]).await;
    if release {
        let old = std::env::var_os("AZAMI_TEST_COMPAT_RELEASE").unwrap();
        let old_status = fixture
            .invoke(Path::new(&old), &["status", "--run", TEAM])
            .await;
        assert!(old_status.0, "{old_status:?}");
        assert_eq!(old_status.1["result"]["run_id"], TEAM);
        assert!(!current_status.0, "{current_status:?}");
    } else {
        assert!(current_status.0, "{current_status:?}");
        assert!(
            current_status.1.to_string().contains(TEAM),
            "{current_status:?}"
        );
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

async fn stop(child: &mut Child) {
    use rustix::process::{Pid, Signal, kill_process};
    let pid = Pid::from_raw(child.id().unwrap().try_into().unwrap()).unwrap();
    kill_process(pid, Signal::TERM).unwrap();
    let status = timeout(Duration::from_secs(10), child.wait())
        .await
        .expect("fixture shutdown deadline")
        .unwrap();
    assert!(status.success(), "fixture process exited with {status}");
}

const PATHS: &[&str] = &[
    HANDSHAKE,
    PREPARE_ENTRY,
    EXECUTE_ENTRY,
    "WorkerService/DiscoverMemberSeats",
    MOVE_COORDINATOR,
    "WorkerService/RecordDeliveryReceipt",
    REPORT_OBSERVATIONS,
    REPORT_DEFERRAL,
    BIND_DELIVERY,
    BEGIN_DELIVERY_INPUT,
    PREPARE_CREDENTIAL,
    EXCHANGE_CREDENTIAL,
    BASELINE_TEAM_MESSAGE,
    "FormationService/ListActiveTeams",
    "FormationService/ListMemberPanes",
    "FormationService/ReadRunStatus",
    "FormationService/CreateAssignment",
    "FormationService/CloseAssignment",
    "FormationService/CancelAssignment",
    "FormationService/RenameTeam",
    "FormationService/EndRun",
    APPLY_SEATING_PLAN,
    "FormationService/SubmitReport",
    "FormationService/ListAssignmentReports",
];
const REPORT_OBSERVATIONS: &str = "WorkerService/ReportObservations";
const BIND_DELIVERY: &str = "WorkerService/BindDeliverySession";
const BEGIN_DELIVERY_INPUT: &str = "WorkerService/BeginDeliveryInput";
const REPORT_DEFERRAL: &str = "WorkerService/ReportDeliveryDeferral";
const HANDSHAKE: &str = "HandshakeService/Handshake";
const PREPARE_CREDENTIAL: &str = "WorkerService/PrepareMemberCredential";
const EXCHANGE_CREDENTIAL: &str = "WorkerService/ExchangeMemberCredential";
const PREPARE_ENTRY: &str = "WorkerService/PrepareFormationEntry";
const MOVE_COORDINATOR: &str = "WorkerService/MoveCoordinator";
const EXECUTE_ENTRY: &str = "WorkerService/ExecuteFormationEntry";
const BASELINE_TEAM_MESSAGE: &str = "WorkerService/TeamMessage";
const APPLY_SEATING_PLAN: &str = "FormationService/ApplySeatingPlan";
#[cfg(feature = "bundled-herdr")]
const DISCOVER_SEATS: &str = "WorkerService/DiscoverMemberSeats";

#[derive(Clone, Copy)]
struct Refusal {
    status: u16,
    message: &'static str,
}

const READER_UNAVAILABLE: Refusal = Refusal {
    status: 503,
    message: "ledger_reader_unavailable",
};
const OBSERVATION_UNAVAILABLE: Refusal = Refusal {
    status: 503,
    message: "member_observation_unavailable",
};
const PERMISSION_DENIED: Refusal = Refusal {
    status: 403,
    message: "permission denied",
};
#[derive(Clone, Copy)]
enum RpcFault {
    Refuse(Refusal),
    Interrupted,
    LostCommittedReply,
    LostCommittedRefusal,
}

#[derive(Clone, Copy)]
struct RefusalInjection {
    route: &'static str,
    fault: RpcFault,
    repeat: bool,
    skip: usize,
}

struct RpcTrace {
    address: SocketAddr,
    paths: Arc<Mutex<Vec<&'static str>>>,
    requests: Arc<Mutex<Vec<(usize, &'static str)>>>,
    observation_replied: tokio::sync::watch::Sender<()>,
    request_pause: Arc<Mutex<Option<RequestPause>>>,
    #[cfg(feature = "bundled-herdr")]
    admission_requests: Arc<Mutex<Vec<&'static str>>>,
    deferral_pause: Arc<Mutex<Option<DeferralPause>>>,
    refused_command: Arc<Mutex<Option<String>>>,
    refusal: Arc<Mutex<VecDeque<RefusalInjection>>>,
    listener: tokio::task::JoinHandle<()>,
}

type RequestPause = (
    &'static str,
    usize,
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
);

struct DeferralPause {
    arrived: tokio::sync::oneshot::Sender<()>,
    resume: tokio::sync::oneshot::Receiver<()>,
    response: tokio::sync::oneshot::Sender<String>,
}

impl RpcTrace {
    async fn start(backend: SocketAddr) -> Self {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        let paths = Arc::new(Mutex::new(Vec::new()));
        let observations = Arc::clone(&paths);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let accepted = Arc::clone(&requests);
        let (observation_replied, _) = tokio::sync::watch::channel(());
        let observation_responses = observation_replied.clone();
        let request_pause = Arc::new(Mutex::new(None::<RequestPause>));
        let pause = Arc::clone(&request_pause);
        #[cfg(feature = "bundled-herdr")]
        let admission_requests = Arc::new(Mutex::new(Vec::new()));
        #[cfg(feature = "bundled-herdr")]
        let admission = Arc::clone(&admission_requests);
        let deferral_pause = Arc::new(Mutex::new(None::<DeferralPause>));
        let deferred = Arc::clone(&deferral_pause);
        let refused_command = Arc::new(Mutex::new(None));
        let command = Arc::clone(&refused_command);
        let refusal = Arc::new(Mutex::new(VecDeque::<RefusalInjection>::new()));
        let refused = Arc::clone(&refusal);
        let listener = tokio::spawn(async move {
            let mut connection = 0;
            while let Ok((front, _)) = socket.accept().await {
                connection += 1;
                let observations = Arc::clone(&observations);
                let accepted = Arc::clone(&accepted);
                let observation_responses = observation_responses.clone();
                let pause = Arc::clone(&pause);
                #[cfg(feature = "bundled-herdr")]
                let admission = Arc::clone(&admission);
                let deferred = Arc::clone(&deferred);
                let command = Arc::clone(&command);
                let refused = Arc::clone(&refused);
                tokio::spawn(async move {
                    let Ok(upstream) = TcpStream::connect(backend).await else {
                        return;
                    };
                    let (mut front_read, mut front_write) = front.into_split();
                    let (mut server_read, mut server_write) = upstream.into_split();
                    let (inject, response) = tokio::sync::oneshot::channel();
                    let (capture, capture_response) = tokio::sync::oneshot::channel();
                    let mut capture = Some(capture);
                    let observation_pending = std::sync::atomic::AtomicBool::new(false);
                    let send = async {
                        let patterns: Vec<_> = PATHS
                            .iter()
                            .map(|path| (*path, format!("POST /azami.v1.{path} HTTP/1.1\r\n")))
                            .collect();
                        let mut tail = Vec::new();
                        let mut buffer = [0; 8192];
                        loop {
                            let size = front_read.read(&mut buffer).await?;
                            if size == 0 {
                                return server_write.shutdown().await;
                            }
                            let previous_end = tail.len();
                            tail.extend_from_slice(&buffer[..size]);
                            // Keep only recognized request paths in the observation record.
                            for (path, pattern) in &patterns {
                                if tail
                                    .windows(pattern.len())
                                    .enumerate()
                                    .any(|(offset, bytes)| {
                                        offset + pattern.len() > previous_end
                                            && bytes == pattern.as_bytes()
                                    })
                                {
                                    if *path == REPORT_OBSERVATIONS {
                                        observation_pending.store(true, Ordering::Relaxed);
                                        continue;
                                    }
                                    if *path == REPORT_DEFERRAL {
                                        let paused = deferred.lock().unwrap().take();
                                        if let Some(paused) = paused {
                                            let _ = paused.arrived.send(());
                                            let _ = paused.resume.await;
                                            if !paused.response.is_closed() {
                                                let _ =
                                                    capture.take().unwrap().send(paused.response);
                                            }
                                        }
                                        continue;
                                    }
                                    if matches!(*path, BIND_DELIVERY | BEGIN_DELIVERY_INPUT) {
                                        #[cfg(feature = "bundled-herdr")]
                                        admission.lock().unwrap().push(*path);
                                    } else {
                                        accepted.lock().unwrap().push((connection, *path));
                                        observations.lock().unwrap().push(*path);
                                    }
                                    let paused = {
                                        let mut pause = pause.lock().unwrap();
                                        match pause.as_mut() {
                                            Some((route, 0, ..)) if route == path => pause.take(),
                                            Some((route, skip, ..)) if route == path => {
                                                *skip -= 1;
                                                None
                                            }
                                            _ => None,
                                        }
                                    };
                                    if let Some((_, _, arrived, resume)) = paused {
                                        let _ = arrived.send(());
                                        let _ = resume.await;
                                    }
                                    let refusal = {
                                        let mut refusal = refused.lock().unwrap();
                                        refusal
                                            .front()
                                            .copied()
                                            .filter(|injection| injection.route == *path)
                                            .and_then(|injection| {
                                                if injection.skip > 0 {
                                                    refusal.front_mut().unwrap().skip -= 1;
                                                    return None;
                                                }
                                                if !injection.repeat {
                                                    refusal.pop_front();
                                                }
                                                Some(injection.fault)
                                            })
                                    };
                                    if let Some(fault) = refusal {
                                        let _ = inject.send(fault);
                                        match fault {
                                            RpcFault::LostCommittedReply => {
                                                server_write.write_all(&buffer[..size]).await?;
                                                tokio::io::copy(&mut front_read, &mut server_write)
                                                    .await?;
                                            }
                                            RpcFault::LostCommittedRefusal => {
                                                let mut request = tail;
                                                server_write.write_all(&buffer[..size]).await?;
                                                loop {
                                                    let size = front_read.read(&mut buffer).await?;
                                                    if size == 0 {
                                                        break;
                                                    }
                                                    server_write.write_all(&buffer[..size]).await?;
                                                    request.extend_from_slice(&buffer[..size]);
                                                }
                                                let prefix = b"message-write-";
                                                let id = request
                                                    .windows(prefix.len() + 64)
                                                    .find(|part| {
                                                        part.starts_with(prefix)
                                                            && part[prefix.len()..]
                                                                .iter()
                                                                .all(u8::is_ascii_hexdigit)
                                                    })
                                                    .expect(
                                                        "original Message Command ID on Submit",
                                                    );
                                                *command.lock().unwrap() =
                                                    Some(String::from_utf8(id.to_vec()).unwrap());
                                            }
                                            _ => return Ok(()),
                                        }
                                        return server_write.shutdown().await;
                                    }
                                }
                            }
                            tail.drain(..tail.len().saturating_sub(128));
                            server_write.write_all(&buffer[..size]).await?;
                        }
                    };
                    let receive = async {
                        let forward = async {
                            let mut bytes = [0; 8192];
                            loop {
                                let size = server_read.read(&mut bytes).await?;
                                if size == 0 {
                                    break Ok::<_, std::io::Error>(());
                                }
                                // The Worker waits for its current unary response
                                // before sending the next report on this connection.
                                if observation_pending.swap(false, Ordering::Relaxed) {
                                    observation_responses.send_replace(());
                                }
                                front_write.write_all(&bytes[..size]).await?;
                            }
                        };
                        let refusal = tokio::select! {
                            biased;
                            Ok(capture) = capture_response => {
                                let mut stream = BufReader::new(&mut server_read);
                                let mut reply = Vec::new();
                                stream.read_until(b'\n', &mut reply).await?;
                                // Only a refusal carries a JSON body to wait for.
                                if !reply.starts_with(b"HTTP/1.1 200 ") {
                                    stream.read_until(b'}', &mut reply).await?;
                                }
                                let _ = capture.send(String::from_utf8_lossy(&reply).into_owned());
                                front_write.write_all(&reply).await?;
                                tokio::io::copy(&mut stream, &mut front_write).await?;
                                None
                            }
                            refusal = async {
                                tokio::select! {
                                    Ok(fault) = response => Ok(Some(fault)),
                                    result = forward => result.map(|()| None),
                                }
                            } => refusal?,
                        };
                        match refusal {
                            Some(
                                fault @ (RpcFault::Interrupted
                                | RpcFault::LostCommittedReply
                                | RpcFault::LostCommittedRefusal),
                            ) => {
                                if matches!(fault, RpcFault::LostCommittedReply) {
                                    // The real response starts only after the command commits.
                                    server_read.read_exact(&mut [0]).await?;
                                }
                                if matches!(fault, RpcFault::LostCommittedRefusal) {
                                    let mut real = BufReader::new(&mut server_read);
                                    let mut status = String::new();
                                    real.read_line(&mut status).await?;
                                    assert!(status.starts_with("HTTP/1.1 400 "), "{status}");
                                    let mut response = Vec::new();
                                    real.read_until(b'}', &mut response).await?;
                                    assert!(
                                        String::from_utf8_lossy(&response)
                                            .contains("message_destination_changed")
                                    );
                                }
                                front_write.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/proto\r\nContent-Length: 2\r\nConnection: close\r\n\r\n\x00").await?;
                            }
                            Some(RpcFault::Refuse(Refusal { status, message })) => {
                                let (label, code) = match status {
                                    503 => ("Service Unavailable", "unavailable"),
                                    504 => ("Gateway Timeout", "deadline_exceeded"),
                                    501 => ("Not Implemented", "unimplemented"),
                                    403 => ("Forbidden", "permission_denied"),
                                    412 => ("Precondition Failed", "failed_precondition"),
                                    _ => unreachable!("unsupported fixture response"),
                                };
                                let body = serde_json::json!({"code": code, "message": message})
                                    .to_string();
                                let reply = format!(
                                    "HTTP/1.1 {status} {label}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                                    body.len()
                                );
                                front_write.write_all(reply.as_bytes()).await?;
                            }
                            None => {}
                        }
                        front_write.shutdown().await
                    };
                    let _ = tokio::try_join!(send, receive);
                });
            }
        });
        Self {
            address,
            paths,
            requests,
            observation_replied,
            request_pause,
            #[cfg(feature = "bundled-herdr")]
            admission_requests,
            deferral_pause,
            refused_command,
            refusal,
            listener,
        }
    }

    fn pause_deferral(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
        tokio::sync::oneshot::Receiver<String>,
    ) {
        let (arrived, before) = tokio::sync::oneshot::channel();
        let (resume, proceed) = tokio::sync::oneshot::channel();
        let (response, after) = tokio::sync::oneshot::channel();
        *self.deferral_pause.lock().unwrap() = Some(DeferralPause {
            arrived,
            resume: proceed,
            response,
        });
        (before, resume, after)
    }

    fn take(&self) -> Vec<&'static str> {
        self.take_all()
            .into_iter()
            .filter(|path| *path != HANDSHAKE)
            .collect()
    }

    fn take_all(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.paths.lock().unwrap())
    }

    fn take_requests(&self) -> (usize, usize) {
        let requests = std::mem::take(&mut *self.requests.lock().unwrap());
        let connections: std::collections::HashSet<_> =
            requests.iter().map(|(connection, _)| *connection).collect();
        (connections.len(), requests.len())
    }

    fn pause_execute(
        &self,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        self.pause_request(EXECUTE_ENTRY)
    }

    fn pause_request(
        &self,
        route: &'static str,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        self.pause_request_after(route, 0)
    }

    fn pause_request_after(
        &self,
        route: &'static str,
        skip: usize,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (arrived, wait) = tokio::sync::oneshot::channel();
        let (resume, proceed) = tokio::sync::oneshot::channel();
        *self.request_pause.lock().unwrap() = Some((route, skip, arrived, proceed));
        (wait, resume)
    }

    #[cfg(feature = "bundled-herdr")]
    async fn wait_for_calls(&self, route: &str, count: usize) {
        self.wait_for_calls_within(route, count, Duration::from_secs(5))
            .await;
    }

    #[cfg(feature = "bundled-herdr")]
    async fn wait_for_calls_within(&self, route: &str, count: usize, budget: Duration) {
        timeout(budget, async {
            while self
                .paths
                .lock()
                .unwrap()
                .iter()
                .filter(|path| **path == route)
                .count()
                < count
            {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "missing {count} calls to {route}: {:?}",
                self.paths.lock().unwrap()
            )
        });
    }

    fn refuse(&self, route: &'static str, response: Refusal, repeat: bool) {
        self.refuse_after(route, RpcFault::Refuse(response), repeat, 0);
    }

    fn refuse_after(&self, route: &'static str, fault: RpcFault, repeat: bool, skip: usize) {
        self.refusal.lock().unwrap().push_back(RefusalInjection {
            route,
            fault,
            repeat,
            skip,
        });
    }
}

impl Drop for RpcTrace {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

const REVIEW_PANE: &str = "review-pane";
const SUCCESSOR_PANE: &str = "successor-pane";
const REPORT: &str = "Result retained through Server rollback.";
const CREATE: &[&str] = &[
    "task",
    "create",
    "--team",
    TEAM,
    "reviewer",
    "--summary",
    "Read the fixture",
    "--acceptance",
    "Give the fixture result",
    "--command-id",
    "matrix-task",
];
const WRITE: &[&str] = &[
    "task",
    "write",
    "--team",
    TEAM,
    "task:matrix-task",
    "--kind",
    "result",
    "--command-id",
    "matrix-report",
];
const READ: &[&str] = &[
    "task",
    "read",
    "--team",
    TEAM,
    "task:matrix-task",
    "--history",
];

fn start_fake_herdr(socket: &Path) -> tokio::task::JoinHandle<()> {
    start_fake_herdr_with_source(socket, "fixture")
}

fn start_fake_herdr_with_source(
    socket: &Path,
    session_source: &'static str,
) -> tokio::task::JoinHandle<()> {
    start_fake_herdr_with_review_session(socket, session_source, None)
}

#[derive(Clone)]
struct FixtureClaudeProcess {
    pid: u32,
    name: String,
}

fn start_fake_herdr_with_review_session(
    socket: &Path,
    session_source: &'static str,
    foreground: Option<tokio::sync::watch::Receiver<FixtureClaudeProcess>>,
) -> tokio::task::JoinHandle<()> {
    start_fake_herdr_with_reviewer_and_process(socket, session_source, REVIEW_SESSION, foreground)
}

fn start_fake_herdr_with_reviewer(
    socket: &Path,
    session_source: &'static str,
    review_session: &'static str,
) -> tokio::task::JoinHandle<()> {
    start_fake_herdr_with_reviewer_and_process(socket, session_source, review_session, None)
}

fn start_fake_herdr_with_reviewer_and_process(
    socket: &Path,
    session_source: &'static str,
    review_session: &'static str,
    foreground: Option<tokio::sync::watch::Receiver<FixtureClaudeProcess>>,
) -> tokio::task::JoinHandle<()> {
    start_fake_herdr_with_process_gate(socket, session_source, review_session, foreground, None)
}

type ForegroundGate = Arc<
    Mutex<
        Option<(
            tokio::sync::oneshot::Sender<()>,
            tokio::sync::oneshot::Receiver<()>,
        )>,
    >,
>;

fn start_fake_herdr_with_process_gate(
    socket: &Path,
    session_source: &'static str,
    review_session: &'static str,
    foreground: Option<tokio::sync::watch::Receiver<FixtureClaudeProcess>>,
    gate: Option<ForegroundGate>,
) -> tokio::task::JoinHandle<()> {
    start_fake_herdr_with_review_pane(
        socket,
        session_source,
        review_session,
        REVIEW_PANE,
        foreground,
        gate,
    )
}

fn start_fake_herdr_with_review_pane(
    socket: &Path,
    session_source: &'static str,
    review_session: &'static str,
    review_pane: &'static str,
    foreground: Option<tokio::sync::watch::Receiver<FixtureClaudeProcess>>,
    gate: Option<ForegroundGate>,
) -> tokio::task::JoinHandle<()> {
    let listener = UnixListener::bind(socket).unwrap();
    let destination_session = socket.with_file_name("fixture-review-session");
    let successor_identity = socket.with_file_name("fixture-successor-session");
    let reviewer_hidden = socket.with_file_name("fixture-review-hidden");
    let observe_reviewer = socket.with_file_name("fixture-observe-review-process");
    let leader_session = socket.with_file_name("fixture-leader-session");
    let terminal_ids = socket.with_file_name("native-delivery-windows").exists();
    let codex_process = socket.with_file_name("fixture-review-codex-pid");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let mut foreground = foreground.clone();
            let gate = gate.clone();
            let destination_session = destination_session.clone();
            let successor_identity = successor_identity.clone();
            let reviewer_hidden = reviewer_hidden.clone();
            let observe_reviewer = observe_reviewer.clone();
            let leader_session = leader_session.clone();
            let codex_process = codex_process.clone();
            tokio::spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                if stream.read_line(&mut line).await.is_err() || line.is_empty() {
                    return;
                }
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let mut omitted_reviewer = false;
                let response = match request["method"].as_str() {
                    Some("events.subscribe") => serde_json::json!({"type":"subscription_started"}),
                    Some("session.snapshot") => {
                        let agent = if session_source == "herdr:claude" {
                            "claude"
                        } else {
                            "codex"
                        };
                        let leader = std::fs::read_to_string(&leader_session)
                            .unwrap_or_else(|_| "fixture-session".into());
                        if leader.is_empty() {
                            std::fs::write(leader_session.with_extension("observed"), "").unwrap();
                        }
                        let review = std::fs::read_to_string(&destination_session)
                            .unwrap_or_else(|_| review_session.into());
                        // Keep Herdr's session unchanged when the native child changes.
                        let review_identity = if foreground.is_some() {
                            serde_json::json!({"source":"herdr:claude","agent":"claude","kind":"id","value":MANAGED_REVIEW_SESSION})
                        } else {
                            serde_json::json!({"source":session_source,"agent":agent,"kind":"id","value":review})
                        };
                        let rebind_fixture = review_session == "review-replacement";
                        let review_workspace = if rebind_fixture {
                            "reused-workspace"
                        } else {
                            "team-workspace"
                        };
                        let successor_session = std::fs::read_to_string(&successor_identity)
                            .unwrap_or_else(|_| {
                                if rebind_fixture {
                                    "replacement-successor-session"
                                } else {
                                    "successor-session"
                                }
                                .into()
                            });
                        let mut panes = vec![
                            serde_json::json!({"pane_id":PANE,"terminal_id":terminal_ids.then_some("terminal-leader"),"workspace_id":"team-workspace","agent_session":(!leader.is_empty()).then(|| serde_json::json!({"source":session_source,"agent":agent,"kind":"id","value":leader}))}),
                            serde_json::json!({"pane_id":review_pane,"terminal_id":terminal_ids.then_some("terminal-reviewer"),"workspace_id":review_workspace,"label":(review_session != REVIEW_SESSION).then_some("duplicate"),"agent_session":review_identity}),
                            serde_json::json!({"pane_id":SUCCESSOR_PANE,"terminal_id":terminal_ids.then_some("terminal-successor"),"workspace_id":"other-workspace","label":if review_session == REVIEW_SESSION || rebind_fixture {"successor"} else {"duplicate"},"agent_session":{"source":session_source,"agent":agent,"kind":"id","value":successor_session}}),
                        ];
                        if rebind_fixture {
                            panes.push(serde_json::json!({
                                "pane_id":"zz-team-workspace",
                                "terminal_id":"terminal-team-workspace",
                                "workspace_id":"team-workspace",
                                "label":"duplicate",
                                "agent_session":{"source":session_source,"agent":agent,"kind":"id","value":"same-workspace-session"}
                            }));
                            panes.push(serde_json::json!({
                                "pane_id":"aa-reused-workspace",
                                "terminal_id":"terminal-reused-workspace",
                                "workspace_id":"reused-workspace",
                                "agent_session":{"source":session_source,"agent":agent,"kind":"id","value":"reused-workspace-session"}
                            }));
                        }
                        if reviewer_hidden.exists() {
                            panes.retain(|pane| pane["pane_id"] != review_pane);
                            omitted_reviewer = true;
                        }
                        serde_json::json!({"type":"session_snapshot","snapshot":{"panes":panes}})
                    }
                    Some("pane.process_info")
                        if request["params"]["pane_id"] == review_pane && foreground.is_some() =>
                    {
                        let held = gate.as_ref().and_then(|gate| gate.lock().unwrap().take());
                        if let Some((arrived, resume)) = held {
                            let _ = arrived.send(());
                            let _ = resume.await;
                        }
                        let process = foreground.as_ref().unwrap().borrow();
                        serde_json::json!({"type":"pane_process_info","process_info":{"pane_id":review_pane,
                            "foreground_processes": [{"pid":process.pid,"name":process.name}]}})
                    }
                    Some("pane.process_info") if session_source != "herdr:claude" => {
                        let pid = if request["params"]["pane_id"] == review_pane {
                            std::fs::read_to_string(&codex_process)
                                .ok()
                                .and_then(|pid| pid.parse().ok())
                        } else {
                            None
                        };
                        serde_json::json!({"type":"pane_process_info","process_info":{
                            "pane_id": request["params"]["pane_id"],
                            "foreground_processes": [{"pid":pid.unwrap_or_else(std::process::id),"name":"codex"}]
                        }})
                    }
                    _ => return, // No native session is attached to the fake panes.
                };
                let reply = format!(
                    "{}\n",
                    serde_json::json!({"id":request["id"],"result":response})
                );
                if stream.get_mut().write_all(reply.as_bytes()).await.is_ok() {
                    if omitted_reviewer
                        && let Err(error) =
                            std::fs::remove_file(reviewer_hidden.with_extension("pending"))
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        panic!("could not signal the hidden reviewer snapshot: {error}");
                    }
                    if request["method"] == "pane.process_info"
                        && request["params"]["pane_id"] == review_pane
                        && foreground.is_some()
                        && observe_reviewer.exists()
                    {
                        let _ = std::fs::remove_file(&observe_reviewer);
                    }
                    if request["method"] == "events.subscribe"
                        && let Some(process) = &mut foreground
                    {
                        loop {
                            tokio::select! {
                                _ = stream.read_line(&mut line) => break,
                                change = process.changed() => {
                                    if change.is_err() || stream.get_mut().write_all(
                                        b"{\"event\":\"pane_updated\",\"data\":{}}\n",
                                    ).await.is_err() { break; }
                                }
                            }
                        }
                    } else {
                        let _ = stream.read_line(&mut line).await;
                    }
                }
            });
        }
    })
}

#[tokio::test]
async fn a_claude_provider_id_without_foreground_evidence_cannot_authorize_member_commands() {
    let binary = Path::new(CURRENT);
    let fixture = Fixture::start_with_database(binary, false, None, true).await;
    #[cfg(feature = "bundled-herdr")]
    let _local_worker = {
        let config = fixture.directory.path().join("config");
        let path = config.join("azami/config.toml");
        std::fs::write(&path, "version = 1\n[client]\nunary_deadline_ms = 1000\n").unwrap();
        herdr_registration::register(&config);
        azami_config::prepare_worker_adapter(&path, "herdr", true, None).unwrap()().unwrap();
        fixture.publish_local_terminal()
    };
    let herdr = start_fake_herdr_with_source(&fixture.socket, "herdr:claude");
    register_worker(&fixture).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_all();
    trace.take_requests();
    let member_command = |session: &str, args: &[&str]| {
        let mut command = fixture_command(fixture.directory.path(), binary);
        command
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", PANE)
            .env("CLAUDE_CODE_SESSION_ID", session)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
            .args(["--lang", "en", "--json"])
            .args(args);
        command
    };
    let list = ["task", "list", "--team", TEAM];
    let commands = [&["member", "show", "--team", TEAM][..], &list, CREATE].into_iter();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let commands = commands.chain([&["member", "move", "reviewer", "--fresh", "--team", TEAM][..]]);
    for (session, args) in ["other-session", "fixture-session"]
        .into_iter()
        .flat_map(|session| commands.clone().map(move |args| (session, args)))
    {
        let output = member_command(session, args).output().await.unwrap();
        let bundled = cfg!(feature = "bundled-herdr");
        let exit = if bundled { 8 } else { 15 };
        assert_eq!(output.status.code(), Some(exit), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let stderr = std::str::from_utf8(&output.stderr).unwrap();
        let error: serde_json::Value = serde_json::from_str(stderr).unwrap();
        #[cfg(feature = "bundled-herdr")]
        let reason = "member_observation_unavailable";
        #[cfg(not(feature = "bundled-herdr"))]
        let reason = "member_pane_context_missing";
        assert_eq!(error["diagnostic"]["reason"], reason, "{args:?}");
        let stage = bundled.then_some("local_observation");
        assert_eq!(error["diagnostic"]["observation_stage"].as_str(), stage);
        assert_eq!(error["retry_safe"], bundled, "{args:?}");
        assert!(!stderr.contains("other-session"), "{stderr}");
        assert!(!stderr.contains("fixture-session"), "{stderr}");
        assert_eq!(trace.take_requests(), (0, 0), "{args:?}");
    }

    assert!(trace.take().is_empty());
    herdr.abort();
}

async fn register_worker(fixture: &Fixture) -> enrolled_worker::EnrolledWorker {
    let enrollment = enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let path = fixture.directory.path();
    azami_config::CredentialStore::new(
        Some(path.join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .save_enrollment(&target, Ok(enrollment.credential.clone()))
    .unwrap();
    azami_config::save_worker_origin(&path.join("config/azami/worker-origin"), &fixture.origin)
        .unwrap();
    enrollment
}

async fn start_worker(
    fixture: &Fixture,
    binary: &Path,
    operator: &Client,
) -> (Child, Vec<SeatAdd>) {
    start_worker_after(fixture, binary, operator, None).await
}

async fn start_worker_after(
    fixture: &Fixture,
    binary: &Path,
    operator: &Client,
    previous: Option<&azami_client::PickerPaneObservation>,
) -> (Child, Vec<SeatAdd>) {
    start_worker_with_observation(fixture, binary, operator, |view| {
        previous.is_none_or(|old| {
            view.pane.pane_id != old.pane.pane_id
                || (view.node_id == old.node_id
                    && view.pane.session.session_id == old.pane.session.session_id
                    && view.binding_revision != old.binding_revision)
        })
    })
    .await
}

fn fixture_worker_client(fixture: &Fixture) -> Client {
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap();
    with_fixture_ca(
        fixture,
        Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(credential.secret),
        )
        .unwrap(),
    )
}

async fn fixture_seating_view(fixture: &Fixture) -> Option<azami_client::ReadPickerViewResponse> {
    use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};

    let client = fixture_worker_client(fixture);
    let leader = std::fs::read_to_string(fixture.socket.with_file_name("fixture-leader-session"))
        .unwrap_or_else(|_| "fixture-session".into());
    let session = serde_json::json!(["fixture", "codex", leader]).to_string();
    let intent = Intent::MemberSeating(br#"[2,[],[],[]]"#);
    let prepared = client
        .clone()
        .prepare_formation_entry(PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: TEAM.into(),
            pane_id: PANE.into(),
            session_id: session.clone(),
            command_id: "fixture-read-seating".into(),
            payload_digest: intent.payload_digest().to_vec(),
            ..Default::default()
        })
        .await;
    let enrolled = async || {
        let launch = azami_cli::enrolled_create_source((PANE, &session), &"entry-compat").unwrap();
        fixture_enrolled_view(&client, &launch).await
    };
    match prepared {
        Ok(Some(prepared)) => {
            let view = prepared.scope.seating_view.into_option().unwrap();
            Some(view)
        }
        Ok(None) => enrolled().await,
        Err(error)
            if matches!(
                error.code(),
                "run_actor_required" | "member_selection_no_match"
            ) =>
        {
            enrolled().await
        }
        Err(ClientError::MemberCredentialRejected) => enrolled().await,
        Err(ClientError::MemberBinding(
            azami_client::MemberBindingFailure::ObservationUnavailable(_),
        )) => None,
        Err(error) => panic!("reading fixture seating: {error:?}"),
    }
}

async fn start_worker_with_observation(
    fixture: &Fixture,
    binary: &Path,
    operator: &Client,
    accepts: impl Fn(&azami_client::PickerPaneObservation) -> bool,
) -> (Child, Vec<SeatAdd>) {
    start_worker_with_view(fixture, binary, accepts, async || {
        if binary == Path::new(CURRENT) {
            fixture_seating_view(fixture).await
        } else {
            Some(operator.read_picker_view(Default::default()).await.unwrap())
        }
    })
    .await
}

async fn start_worker_with_view(
    fixture: &Fixture,
    binary: &Path,
    accepts: impl Fn(&azami_client::PickerPaneObservation) -> bool,
    mut observe: impl AsyncFnMut() -> Option<azami_client::ReadPickerViewResponse>,
) -> (Child, Vec<SeatAdd>) {
    if binary == Path::new(CURRENT) {
        azami_config::prepare_worker_adapter(
            &fixture.directory.path().join("config/azami/config.toml"),
            "herdr",
            true,
            None,
        )
        .unwrap()()
        .unwrap();
        #[cfg(feature = "bundled-herdr")]
        herdr_registration::register(&fixture.directory.path().join("config"));
    }
    let mut observation = fixture
        .trace
        .as_ref()
        .filter(|_| binary == Path::new(CURRENT))
        .map(|trace| trace.observation_replied.subscribe());
    let mut worker = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args(["--json", "worker", "start"])
        .stdin(Stdio::null())
        .stdout(fixture_log(fixture.directory.path(), "worker.log"))
        .stderr(fixture_log(fixture.directory.path(), "worker.stderr.log"))
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let seats = tokio::time::timeout_at(deadline, async {
        loop {
            assert!(
                worker.try_wait().unwrap().is_none(),
                "fixture Worker exited"
            );
            if let Some(observation) = &mut observation {
                tokio::select! {
                    status = worker.wait() => panic!("fixture Worker exited before publishing: {status:?}"),
                    result = observation.changed() => result.expect("fixture observation proxy closed"),
                }
            }
            let view = observe().await;
            let mut seats = Vec::new();
            for (pane, role, member) in [
                (PANE, "lead", "leader"),
                (REVIEW_PANE, "review", "reviewer"),
            ] {
                if let Some(view) = view.as_ref().and_then(|view| view.panes.iter().find(|view| {
                    view.pane.pane_id == pane && accepts(view) && view.binding_revision.is_some()
                })) && let Some(revision) = &view.binding_revision
                {
                    seats.push(SeatAdd {
                        role_id: role.into(),
                        member_id: member.into(),
                        target: SeatTarget {
                            node_id: view.node_id.clone(),
                            pane_id: pane.into(),
                            session_id: view.pane.session.session_id.clone(),
                            binding_revision: revision.clone(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    });
                }
            }
            if seats.len() == 2 {
                return seats;
            }
            if observation.is_none() {
                sleep(Duration::from_millis(50)).await;
            }
        }
    })
    .await
    .expect("real Worker published both fake panes with the required current revisions");
    (worker, seats)
}

#[cfg(feature = "bundled-herdr")]
async fn transfer_fixture_coordinator(fixture: &Fixture) {
    use azami_application::{RunLifecycle, SeatingCommand};
    use azami_formation::{MemberId, RoleId, RunId, SeatBinding, SeatingActor, SeatingChange};

    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(storage);
    let team = RunId(TEAM.into());
    let run = lifecycle.load_run(&team).await.unwrap().unwrap();
    let outgoing = MemberId("leader".into());
    let changes = [SeatingChange::Transfer {
        role: RoleId("lead".into()),
        binding: SeatBinding {
            window_id: None,
            pane_id: "successor-pane".into(),
            session_id: "successor-session".into(),
            ..run.seat_binding(&outgoing).unwrap().clone()
        },
        outgoing,
        successor: MemberId("successor".into()),
        tasks: vec![],
    }];
    lifecycle
        .apply_seating_plan(
            &SeatingCommand {
                run: &team,
                command_id: "fixture-transfer",
                occurred_at: 2,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
            },
            &run.seating_revision(&changes),
            &changes,
            |_| true,
        )
        .await
        .unwrap();
}

#[cfg(feature = "bundled-herdr")]
const MEMBER_DELETE: &[&str] = &["member", "delete", "reviewer", "--team", TEAM];

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn member_delete_rejects_a_proof_after_its_source_seat_changes() {
    let binary = Path::new(CURRENT);
    for change in [
        "server replacement",
        "coordinator transfer",
        "worker revocation",
    ] {
        let (mut fixture, mut worker, herdr) = credential_fixture().await;
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let (arrived, resume) = trace.pause_request(EXECUTE_ENTRY);
        let output = wait_for_paused_seated_command(&fixture, PANE, MEMBER_DELETE, arrived).await;
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY], "{change}");
        match change {
            "server replacement" => {
                stop(&mut worker).await;
                fixture.restart(binary).await;
                worker = start_worker(&fixture, binary, &fixture_worker_client(&fixture))
                    .await
                    .0;
            }
            "coordinator transfer" => transfer_fixture_coordinator(&fixture).await,
            "worker revocation" => {
                let view = fixture_seating_view(&fixture).await.unwrap_or_default();
                let pane = view
                    .panes
                    .iter()
                    .find(|pane| pane.pane.pane_id == PANE)
                    .unwrap();
                assert!(
                    storage
                        .revoke_worker_registration(&pane.node_id)
                        .await
                        .unwrap()
                );
            }
            _ => unreachable!(),
        }
        let before = history(&storage).await;
        fixture.trace.as_ref().unwrap().take();
        resume.send(()).unwrap();
        let result = timeout(Duration::from_secs(5), output)
            .await
            .unwrap()
            .unwrap();
        assert!(
            !result.status.success() && result.stdout.is_empty(),
            "{change}: {result:?}"
        );
        assert_eq!(
            before,
            history(&storage).await,
            "{change}: a stale proof wrote seating Events"
        );
        assert_eq!(
            fixture
                .trace
                .as_ref()
                .unwrap()
                .take()
                .into_iter()
                .filter(|path| matches!(*path, PREPARE_ENTRY | EXECUTE_ENTRY))
                .collect::<Vec<_>>(),
            Vec::<&str>::new(),
            "{change}",
        );
        if change != "worker revocation" {
            stop(&mut worker).await;
        }
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn shared_reads_distinguish_an_unseated_pane_from_a_seat_on_another_team() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_with_database(binary, false, None, true).await;
    let herdr = start_fake_herdr(&fixture.socket);
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    register_worker(&fixture).await;
    let (mut worker, mut seats) = start_worker(&fixture, binary, &operator).await;
    seats.retain(|seat| seat.role_id == "lead");
    let client = fixture_worker_client(&fixture);
    let command = format!("start-4567abcd{}", "a".repeat(24));
    let launch = azami_cli::enrolled_create_source((PANE, SESSION), &command).unwrap();
    client
        .start_run(StartRunRequest {
            team_name: "entry-compat".into(),
            command_id: command.clone(),
            formation_toml:
                "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n"
                    .into(),
            initial_seats: seats,
            worker_create: launch.into(),
            ..Default::default()
        })
        .await
        .unwrap();

    let directory = successful_member(&fixture, binary, REVIEW_PANE, &["team", "list"], None).await;
    let team = format!("run:{command}");
    assert_eq!(directory["result"]["teams"][0]["team_id"], team);
    let summary = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["team", "show", "4567abcd"],
        None,
    )
    .await;
    assert_eq!(summary["actor"]["mode"], "enrolled_node");
    assert_eq!(summary["result"]["team_id"], team);

    let seated =
        successful_member(&fixture, binary, PANE, &["team", "show", "4567abcd"], None).await;
    assert_eq!(seated["result"]["contexts"][0]["result"]["team_id"], team);

    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    for command in [
        &["team", "show"][..],
        &["member", "show", "coordinator"][..],
        &["member", "show", "self"][..],
    ] {
        let selector: &[&str] = if command[0] == "team" {
            &["run:other-team"]
        } else {
            &["--team", "run:other-team"]
        };
        let args = [command, selector].concat();
        for (pane, unseated) in [(REVIEW_PANE, true), (PANE, false)] {
            let (status, report) = fixture.invoke_from(binary, pane, &args, None, false).await;
            let node_lookup = unseated && command.last() != Some(&"self");
            if node_lookup || command[0] == "team" {
                assert_eq!(status.code(), Some(5), "{report}");
                assert_eq!(report["code"], "team_not_found", "{report}");
            } else {
                assert_eq!(status.code(), Some(2), "{report}");
                assert_eq!(report["code"], "member_selection_no_match", "{report}");
                assert_eq!(report["next_commands"][0], "azami member show");
            }
            let message = report["message"].as_str().unwrap();
            assert!(!message.contains("--operator"), "{report}");
            assert!(!message.contains(&team), "{report}");
            let paths = trace.take();
            assert!(
                paths.contains(&"WorkerService/PrepareFormationEntry"),
                "{paths:?}"
            );
            assert!(
                !paths.contains(&"WorkerService/DiscoverMemberSeats"),
                "{paths:?}"
            );
        }
    }
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            PANE,
            &["task", "create", "--summary", "No other seat"],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{refusal}");
    assert_eq!(refusal["code"], "message_destination_unavailable");
    let own_task = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "create",
            "lead",
            "--summary",
            "Explicit self assignment",
        ],
        None,
    )
    .await;
    assert!(own_task["result"]["task_id"].is_string());
    let (status, refusal) = fixture
        .invoke_from(binary, PANE, &["member", "add"], None, false)
        .await;
    assert!(!status.success(), "{refusal}");
    assert_eq!(refusal["code"], "window_selection_ambiguous");
    std::fs::write(fixture.socket.with_file_name("fixture-review-hidden"), "").unwrap();
    let observation = azami_cli::enrolled_create_source((PANE, SESSION), &()).unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            let view = fixture_enrolled_view(&client, &observation).await.unwrap();
            if view
                .panes
                .iter()
                .all(|pane| pane.pane.pane_id != REVIEW_PANE)
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let addition = successful_member(&fixture, binary, PANE, &["member", "add"], None).await;
    assert_eq!(addition["result"]["added"][0]["role_id"], "review");
    let task = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "create", "--summary", "Check the fixture"],
        None,
    )
    .await;
    let inbox = successful_member(&fixture, binary, SUCCESSOR_PANE, &["task", "list"], None).await;
    assert_eq!(
        inbox["result"]["contexts"][0]["result"]["entries"][0]["task_id"],
        task["result"]["task_id"]
    );
    assert!(task["result"]["task_id"].is_string());

    std::fs::remove_file(fixture.socket.with_file_name("fixture-review-hidden")).unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            let view = fixture_enrolled_view(&client, &observation).await.unwrap();
            if view
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == REVIEW_PANE)
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "add", "--new-role", "docs"],
        None,
    )
    .await;
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            PANE,
            &["task", "create", "--summary", "Ambiguous work"],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{refusal}");
    assert_eq!(refusal["code"], "member_selection_ambiguous");
    let message = refusal["message"].as_str().unwrap();
    assert!(
        message.contains("review") && message.contains("docs"),
        "{refusal}"
    );
    assert!(!message.contains("lead"), "{refusal}");
    let tasks = successful_member(&fixture, binary, PANE, &["task", "list"], None).await;
    let tasks = tasks["result"]["contexts"][0]["result"]["entries"]
        .as_array()
        .unwrap();
    assert_eq!(tasks.len(), 2, "{tasks:?}");
    let sent = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["message", "write", "coordinator"],
        Some("Fixture message"),
    )
    .await;
    let id = sent["result"]["command_id"]
        .as_str()
        .expect("recorded Message command");
    let recorded = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["message", "write", "-c", id],
        None,
    )
    .await;
    assert_eq!(
        recorded["result"]["message_id"],
        sent["result"]["message_id"]
    );
    let renamed = successful_member(
        &fixture,
        binary,
        PANE,
        &["team", "rename", "--name", "renamed-from-seat"],
        None,
    )
    .await;
    assert_eq!(renamed["result"]["team_id"], team);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn seated_list_parity_and_authority() {
    check_seated_lists(None).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_seated_list_parity_and_authority() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let database = database.url().to_owned();
    if let Some(baseline) = std::env::var_os("AZAMI_TEST_LIST_BASELINE") {
        let baseline_database =
            azami_storage::test_postgres_url("AZAMI_TEST_MESSAGE_BASELINE_URL").unwrap();
        assert_ne!(database, baseline_database);
        compare_seated_lists(Path::new(&baseline), &baseline_database, &database).await;
    } else {
        check_seated_lists(Some(&database)).await;
    }
}

fn list_commands(team: &str) -> [(&'static str, Vec<&str>); 3] {
    [
        ("team", vec!["team", "list"]),
        ("member", vec!["member", "list", team]),
        ("pane", vec!["pane", "list"]),
    ]
}

async fn prepared_lists(
    origin: &str,
    credential: &SecretString,
    pane: &str,
    session: &str,
    team: &str,
) -> Vec<(
    azami_client::formation_entry::PreparedFormationEntry,
    azami_client::formation_entry::execute_formation_entry_request::Command,
)> {
    use azami_client::{ListActiveTeamsRequest, ListMemberPanesRequest, ReadRunStatusRequest};
    let directory = ListActiveTeamsRequest {
        page_size: 50,
        ..Default::default()
    };
    let mut proofs = Vec::new();
    for (intent, scoped_team, command) in [
        (Intent::TeamList(&directory), "", directory.clone().into()),
        (
            Intent::MemberList,
            team,
            ReadRunStatusRequest {
                run_id: team.into(),
                message_recipients_only: true,
                ..Default::default()
            }
            .into(),
        ),
        (
            Intent::PaneList,
            "",
            ListMemberPanesRequest::default().into(),
        ),
    ] {
        let proof = Client::new(origin, 4_000, Credential::Worker(credential.clone()))
            .unwrap()
            .prepare_formation_entry(PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: scoped_team.into(),
                pane_id: pane.into(),
                session_id: session.into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .await
            .unwrap()
            .unwrap();
        proofs.push((proof, command));
    }
    proofs
}

async fn check_seated_lists(database: Option<&str>) {
    use azami_application::{RunCommand, RunLifecycle, RunPrincipal, SeatingCommand};
    use azami_formation::{MemberId, RoleId, RunId, SeatingActor, SeatingChange};
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    for (kind, args) in list_commands(TEAM) {
        trace.take_requests();
        let value = successful_member(&fixture, binary, PANE, &args, None).await;
        assert_eq!(trace.take_requests(), (1, 2), "{kind}");
        match kind {
            "team" => {
                assert_eq!(
                    value["actor"]["contexts"][0],
                    serde_json::json!({"team_id":TEAM,"member_id":"leader"})
                );
                assert_eq!(value["result"]["teams"][0]["team_id"], TEAM);
            }
            "member" => assert_eq!(
                value["result"]["contexts"][0],
                serde_json::json!({
                    "team_id":TEAM,
                    "message_recipient_ids":["leader","reviewer"],
                    "message_recipients":[
                        {"member_id":"leader","role_id":"lead","window_label":null},
                        {"member_id":"reviewer","role_id":"review","window_label":null}
                    ]
                })
            ),
            "pane" => {
                let context = &value["result"]["contexts"][0];
                assert_eq!(
                    context["actor"],
                    serde_json::json!({"mode":"member","team_id":TEAM,"member_id":"leader"})
                );
                let panes = context["result"]["targets"].as_array().unwrap();
                let mut pane_ids: Vec<_> = panes
                    .iter()
                    .map(|pane| pane["target_id"].as_str().unwrap())
                    .collect();
                pane_ids.sort_unstable();
                assert_eq!(pane_ids, [PANE, REVIEW_PANE, SUCCESSOR_PANE]);
                assert!(
                    panes
                        .iter()
                        .all(|pane| pane.get("session_id").is_none()
                            && pane.get("seating").is_some())
                );
            }
            _ => unreachable!(),
        }
    }
    trace.take_requests();
    let members = successful_member(&fixture, binary, PANE, &["member", "list"], None).await;
    assert_eq!(trace.take_requests(), (1, 2));
    let contexts = members["result"]["contexts"].as_array().unwrap();
    assert_eq!(contexts.len(), 1);
    assert_eq!(
        contexts[0]["actor"],
        serde_json::json!({"mode":"member","team_id":TEAM,"member_id":"leader"})
    );
    let overview = &contexts[0]["result"]["member_overview"];
    assert_eq!(overview["scope"], "run");
    let ids = overview["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["member_id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["leader", "reviewer"]);

    for args in [
        vec!["team", "list", "--page-token", "invalid"],
        vec!["member", "list", "run:unrelated"],
    ] {
        let (exit, value) = fixture.invoke_from(binary, PANE, &args, None, false).await;
        assert!(!exit.success(), "{value}");
        assert!(value.get("result").is_none(), "{value}");
        if args[0] == "team" {
            assert_eq!(value["code"], "invalid_team_directory_cursor");
        }
    }

    let store = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(Arc::clone(&store));
    let worker_target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let saved_worker = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&worker_target)
    .unwrap()
    .unwrap();
    let team = RunId(TEAM.into());
    let old = lifecycle.load_run(&team).await.unwrap().unwrap();
    let leader = MemberId("leader".into());
    let binding = old.seat_binding(&leader).unwrap().clone();
    let review = MemberId("reviewer".into());
    let review_place = old.seat_binding(&review).unwrap().clone();
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let pane = fixture_seating_view(&fixture)
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|entry| entry.pane.pane_id == PANE)
        .unwrap();
    let overlapping =
        fixture_operator::seed_retained_team(
            &fixture.database_url,
            StartRunRequest {
                team_name: "overlapping-list-fixture".into(),
                command_id: "overlapping-list-fixture".into(),
                formation_toml:
                    "version = 1\nid = 'fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                        .into(),
                initial_seats: vec![SeatAdd {
                    role_id: "lead".into(),
                    member_id: "leader".into(),
                    target: SeatTarget {
                        node_id: pane.node_id,
                        pane_id: PANE.into(),
                        session_id: SESSION.into(),
                        binding_revision: pane.binding_revision.unwrap(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .await;
    for args in [
        &["member", "list"][..],
        &["member", "show", "coordinator"],
        &["team", "show"],
    ] {
        let (exit, value) = fixture.invoke_from(binary, PANE, args, None, false).await;
        assert!(!exit.success(), "{value}");
        assert_eq!(value["code"], "member_selection_ambiguous", "{value}");
        assert!(value.get("result").is_none());
    }
    successful_member(&fixture, binary, PANE, &["member", "list", TEAM], None).await;
    let overlapping_projection = lifecycle.load_run(&overlapping).await.unwrap().unwrap();
    let overlapping_lead = MemberId("leader".into());
    let overlapping_principal = RunPrincipal {
        placement_event: None,
        run: overlapping.clone(),
        member: overlapping_lead.clone(),
        role: RoleId("lead".into()),
        binding: overlapping_projection
            .seat_binding(&overlapping_lead)
            .unwrap()
            .clone(),
    };
    lifecycle
        .end_with_entry(
            &RunCommand {
                run: &overlapping,
                command_id: "overlapping-list-end",
                occurred_at: 3,
            },
            &overlapping_principal,
            None,
            None,
        )
        .await
        .unwrap();
    let reseat = async |id, changes: &[SeatingChange]| {
        let run = lifecycle.load_run(&team).await.unwrap().unwrap();
        lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run: &team,
                    command_id: id,
                    occurred_at: 2,
                    actor: &actor,
                },
                &run.seating_revision(changes),
                changes,
                |_| true,
            )
            .await
            .unwrap();
    };
    let denied = async |change,
                        proofs: Vec<(azami_client::formation_entry::PreparedFormationEntry, _)>,
                        team_error| {
        assert_eq!(proofs.len(), 3);
        for ((proof, command), (route, expected)) in proofs.into_iter().zip([
            ("team list", team_error),
            ("member list", "client_member_credential_rejected"),
            ("pane list", "client_member_credential_rejected"),
        ]) {
            let error = proof
                .execute(command)
                .await
                .expect_err("stale seat returned list data");
            assert_eq!(error.code(), expected, "{change}: {route}: {error}");
        }
    };

    let proofs = prepared_lists(&fixture.origin, &saved_worker.secret, PANE, SESSION, TEAM).await;
    let successor = MemberId("successor".into());
    let transfer = |outgoing, successor, binding| SeatingChange::Transfer {
        role: RoleId("lead".into()),
        outgoing,
        successor,
        binding,
        tasks: vec![],
    };
    reseat(
        "list-move",
        &[transfer(
            leader.clone(),
            successor.clone(),
            azami_formation::SeatBinding {
                window_id: None,
                pane_id: "fixture-moved-pane".into(),
                session_id: "fixture-moved-session".into(),
                ..binding.clone()
            },
        )],
    )
    .await;
    denied("seat moved", proofs, "run_actor_required").await;
    reseat(
        "list-return",
        &[transfer(
            successor,
            MemberId("return-leader".into()),
            binding.clone(),
        )],
    )
    .await;

    let proofs = prepared_lists(
        &fixture.origin,
        &saved_worker.secret,
        REVIEW_PANE,
        &review_place.session_id,
        TEAM,
    )
    .await;
    reseat(
        "list-remove",
        &[SeatingChange::Vacate {
            role: RoleId("review".into()),
            member: review,
        }],
    )
    .await;
    denied("seat removed", proofs, "run_actor_required").await;
    let proofs = prepared_lists(&fixture.origin, &saved_worker.secret, PANE, SESSION, TEAM).await;
    let current_team = lifecycle.load_run(&team).await.unwrap().unwrap();
    let return_leader = MemberId("return-leader".into());
    let return_principal = RunPrincipal {
        placement_event: None,
        run: team.clone(),
        member: return_leader.clone(),
        role: RoleId("lead".into()),
        binding: current_team.seat_binding(&return_leader).unwrap().clone(),
    };
    lifecycle
        .end_with_entry(
            &RunCommand {
                run: &team,
                command_id: "list-end",
                occurred_at: 3,
            },
            &return_principal,
            None,
            None,
        )
        .await
        .unwrap();
    denied("Team ended", proofs, "run_actor_required").await;
    for (kind, args) in list_commands(TEAM) {
        let (exit, value) = fixture.invoke_from(binary, PANE, &args, None, false).await;
        match kind {
            "team" => {
                assert!(exit.success(), "{value}");
                assert_eq!(value["actor"]["mode"], "enrolled_node");
                assert_eq!(value["result"]["teams"], serde_json::json!([]));
            }
            "pane" => {
                assert!(exit.success(), "{value}");
                let panes = value["result"]["targets"].as_array().unwrap();
                assert!(!panes.is_empty(), "{value}");
                assert!(
                    panes.iter().all(|pane| pane["node_id"] == binding.node_id),
                    "{value}"
                );
            }
            "member" => {
                assert!(!exit.success() && value.get("result").is_none(), "{value}");
                assert_eq!(value["code"], "team_not_found");
            }
            _ => unreachable!(),
        }
    }

    const NEXT: &str = "run:next-list-fixture";
    let pane = fixture_seating_view(&fixture)
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|entry| entry.pane.pane_id == PANE)
        .unwrap();
    let client = fixture_worker_client(&fixture);
    let launch = azami_cli::enrolled_create_source((PANE, SESSION), &NEXT).unwrap();
    client.start_run(StartRunRequest {
        team_name: "next-list-fixture".into(),
        command_id: "next-list-fixture".into(),
        formation_toml: "version = 1\nid = 'fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n".into(),
        initial_seats: vec![SeatAdd {
            role_id: "lead".into(),
            member_id: "leader".into(),
            target: SeatTarget {
                node_id: pane.node_id.clone(),
                pane_id: PANE.into(),
                session_id: SESSION.into(),
                binding_revision: pane.binding_revision.unwrap(),
                ..Default::default()
            }.into(),
            ..Default::default()
        }],
        worker_create: launch.into(),
        ..Default::default()
    }).await.unwrap();
    let directory = successful_member(&fixture, binary, PANE, &["team", "list"], None).await;
    assert_eq!(directory["result"]["teams"].as_array().unwrap().len(), 1);
    assert_eq!(directory["result"]["teams"][0]["team_id"], NEXT);
    let other_node = format!(
        "node:{}",
        if pane.node_id.ends_with('a') {
            "b".repeat(32)
        } else {
            "a".repeat(32)
        }
    );
    for (node, matches) in [(pane.node_id.as_str(), true), (other_node.as_str(), false)] {
        let teams = successful_member(
            &fixture,
            binary,
            PANE,
            &["team", "list", "--node", node],
            None,
        )
        .await;
        let teams = teams["result"]["teams"].as_array().unwrap();
        if matches {
            assert_eq!(teams.len(), 1);
            assert_eq!(teams[0]["team_id"], NEXT);
        } else {
            assert!(teams.is_empty());
        }
        let panes = successful_member(
            &fixture,
            binary,
            PANE,
            &["pane", "list", "--node", node],
            None,
        )
        .await;
        let panes = panes["result"]["contexts"][0]["result"]["targets"]
            .as_array()
            .unwrap();
        if matches {
            assert!(panes.iter().any(|row| row["target_id"] == PANE));
            assert!(panes.iter().all(|row| row["node_id"] == node));
        } else {
            assert!(panes.is_empty());
        }
    }
    let proofs = prepared_lists(&fixture.origin, &saved_worker.secret, PANE, SESSION, NEXT).await;
    assert!(
        store
            .revoke_worker_registration(&pane.node_id)
            .await
            .unwrap()
    );
    denied("Worker revoked", proofs, "client_authentication_failed").await;
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_recipient_roles_stay_within_the_acting_team() {
    if let Some(baseline) = std::env::var_os("AZAMI_TEST_ROLE_BASELINE") {
        inspect_message_recipient_baseline(Path::new(&baseline)).await;
    }
    check_recipient_roles(None).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_message_recipient_roles_stay_within_the_acting_team() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    check_recipient_roles(Some(url)).await;
}

async fn check_recipient_roles(database: Option<&str>) {
    let binary = Path::new(CURRENT);
    if let Some(url) = database {
        // Exercise recipient routing after initialization, as for the SQLite fixture.
        azami_storage::Storage::open_ledger(url, azami_storage::MigrationMode::Explicit)
            .await
            .expect("fixture Ledger migration");
    }
    let fixture = Fixture::start_with_reader_lifetime(binary, false, database, true, None).await;
    let herdr = start_fake_herdr_with_reviewer(&fixture.socket, "fixture", "named-session");
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    let directory =
        successful_member(&fixture, binary, PANE, &["member", "list", TEAM], None).await;
    assert_eq!(
        directory["result"]["contexts"][0]["message_recipients"][1],
        serde_json::json!({"member_id":"reviewer","role_id":"review","window_label":"duplicate"}),
    );
    for (pane, role, member) in [
        (PANE, "review", "reviewer"),
        (REVIEW_PANE, "lead", "leader"),
    ] {
        let exact = format!("id={member}");
        for selector in [role, member, &exact] {
            let value = successful_member(
                &fixture,
                binary,
                pane,
                &["message", "write", "--team", TEAM, "member", selector],
                Some("A private message routed to the selected seat."),
            )
            .await;
            assert_eq!(value["result"]["recipient_team_id"], TEAM, "{value}");
            assert_eq!(value["result"]["recipient_member_id"], member, "{value}");
        }
        let missing_id = format!("id={role}");
        let (status, value) = fixture
            .invoke_from(
                binary,
                pane,
                &["message", "write", "--team", TEAM, "member", &missing_id],
                Some("An exact Member lookup must not fall back to a Role."),
                false,
            )
            .await;
        assert_eq!(status.code(), Some(5), "{value}");
        assert_eq!(value["code"], "message_destination_unavailable", "{value}");
    }
    for (language, heading) in [("en", "Available recipients"), ("ja", "選べる宛先")] {
        let input = fixture.directory.path().join("missing-role-body");
        std::fs::write(&input, "This must not be recorded.").unwrap();
        let output = fixture_command(fixture.directory.path(), binary)
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", REVIEW_PANE)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
            .args([
                "--lang",
                language,
                "message",
                "write",
                "--team",
                TEAM,
                "member",
                "missing-role",
            ])
            .stdin(std::fs::File::open(input).unwrap())
            .kill_on_drop(true)
            .output()
            .await
            .unwrap();
        let text = std::str::from_utf8(&output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(5), "{text}");
        assert!(
            text.contains(heading) && text.contains("leader | lead"),
            "{text}"
        );
        assert!(!text.contains("reviewer | review"), "{text}");
    }
    let (status, error) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &[
                "message",
                "write",
                "--team",
                "run:another-team",
                "member",
                "lead",
            ],
            Some("This must not cross the Team boundary."),
            false,
        )
        .await;
    assert!(
        !status.success() && !error.to_string().contains("leader | lead"),
        "{error}"
    );

    let member = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "show", "--team", TEAM, "review"],
        None,
    )
    .await;
    assert_eq!(
        member["result"]["contexts"][0]["result"]["member_overview"]["members"][0]["member_id"],
        "reviewer"
    );
    let (status, _) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["member", "show", "--team", TEAM, "lead"],
            None,
            false,
        )
        .await;
    assert!(!status.success());
    let trace = fixture.trace.as_ref().unwrap();
    for selector in [None, Some(TEAM), Some("entry-compat")] {
        trace.take();
        let mut args = vec![
            "task",
            "create",
            "missing-role",
            "--summary",
            "Assign by Role",
            "--acceptance",
            "Finish the fixture task",
            "--command-id",
            "unavailable-recipient",
        ];
        if let Some(team) = selector {
            args.extend(["--team", team]);
        }
        let (status, failure) = fixture.invoke_from(binary, PANE, &args, None, false).await;
        let paths = trace.take();
        assert_eq!(
            paths
                .iter()
                .filter(|path| **path == "WorkerService/PrepareFormationEntry")
                .count(),
            1,
            "{paths:?}"
        );
        assert_eq!(
            paths
                .iter()
                .filter(|path| **path == "WorkerService/ExecuteFormationEntry")
                .count(),
            usize::from(selector != Some("entry-compat")),
            "{paths:?}"
        );
        assert!(
            !paths.contains(&"WorkerService/DiscoverMemberSeats"),
            "{paths:?}"
        );
        assert_eq!(status.code(), Some(5), "{failure}");
        assert_eq!(
            failure["code"], "message_destination_unavailable",
            "{failure}"
        );
        assert_eq!(failure["retry_safe"], false, "{failure}");
        assert_eq!(
            failure["next_commands"],
            serde_json::json!([format!("azami member list '{TEAM}'")])
        );
        assert!(
            failure["message"]
                .as_str()
                .unwrap()
                .contains("reviewer | review"),
            "{failure}"
        );
    }

    let (status, failure) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "read", "deadbeef"],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{failure}");
    assert_eq!(failure["code"], "message_full_id_required", "{failure}");
    assert_eq!(
        failure["next_commands"],
        serde_json::json!([format!(
            "azami message read --team='{TEAM}' --history --json"
        )])
    );

    let task_args = [
        "task",
        "create",
        "review",
        "--summary",
        "Assign by Role",
        "--acceptance",
        "Finish the fixture task",
        "--command-id",
        "role-recipient-task",
    ];
    let scoped = [task_args.as_slice(), &["--team", TEAM]].concat();
    let (status, _) = fixture
        .invoke_from(binary, REVIEW_PANE, &scoped, None, false)
        .await;
    assert!(!status.success());
    let task = successful_member(&fixture, binary, PANE, &scoped, None).await;
    assert_eq!(task["result"]["task_id"], "task:role-recipient-task");
    trace.take();
    let written = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &[
            "task",
            "write",
            "task:role-recipient-task",
            "-k",
            "result",
            "--command-id",
            "role-recipient-report",
        ],
        Some("The fixture Result is complete."),
    )
    .await;
    assert_eq!(
        written["result"]["report_id"],
        "report:role-recipient-report"
    );
    assert_eq!(written["result"]["delivery_stage"], "waiting");
    assert!(written["result"].get("next_commands").is_none());
    let paths = trace.take();
    assert_eq!(
        paths
            .iter()
            .filter(|path| **path == "WorkerService/PrepareFormationEntry")
            .count(),
        1,
        "{paths:?}"
    );
    assert_eq!(
        paths
            .iter()
            .filter(|path| **path == "WorkerService/ExecuteFormationEntry")
            .count(),
        1,
        "{paths:?}"
    );
    assert!(
        !paths.contains(&"FormationService/ListAssignmentReports"),
        "{paths:?}"
    );
    let reconciled = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &[
            "task",
            "write",
            "task:role-recipient-task",
            "-k",
            "result",
            "--command-id",
            "role-recipient-report",
        ],
        Some("The fixture Result is complete."),
    )
    .await;
    assert_eq!(
        reconciled["result"]["report_id"],
        written["result"]["report_id"]
    );
    assert_eq!(reconciled["result"]["delivery_stage"], "not_confirmed");
    assert_eq!(
        reconciled["result"]["next_commands"],
        serde_json::json!([format!(
            "azami task read 'task:role-recipient-task' --team='{TEAM}' --history"
        )])
    );
    let received = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["task", "list", "--team", TEAM],
        None,
    )
    .await;
    assert!(
        received["result"]
            .to_string()
            .contains("task:role-recipient-task"),
        "{received}"
    );
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "cancel",
            "task:role-recipient-task",
            "--team",
            TEAM,
            "--reason",
            "Verify the original Command ID after vacancy",
            "--command-id",
            "cancel-role-recipient-task",
        ],
        None,
    )
    .await;

    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    let (status, error) = fixture
        .invoke_from(
            binary,
            PANE,
            &["message", "write", "--team", TEAM, "member", "review"],
            Some("This must not be sent to a vacant Role."),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{error}");
    assert_eq!(error["code"], "message_destination_unavailable", "{error}");
    assert!(!error.to_string().contains("reviewer | review"), "{error}");
    let recovered = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "create", "--command-id", "role-recipient-task"],
        None,
    )
    .await;
    assert_eq!(recovered["result"]["task_id"], task["result"]["task_id"]);
    let retried = successful_member(&fixture, binary, PANE, &scoped, None).await;
    assert_eq!(retried["result"]["task_id"], task["result"]["task_id"]);
    let mut exact = scoped;
    exact[2] = "id=reviewer";
    let retried = successful_member(&fixture, binary, PANE, &exact, None).await;
    assert_eq!(retried["result"]["task_id"], task["result"]["task_id"]);
    let store = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    assert_eq!(history(&store).await.iter().filter(|row| matches!(
        &row.entry.event.transition,
        azami_formation::RunTransition::IssueTask { task, .. } if task.id.0 == "task:role-recipient-task" && task.member.0 == "reviewer"
    )).count(), 1);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[cfg(feature = "bundled-herdr")]
async fn inspect_message_recipient_baseline(binary: &Path) {
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    for (pane, role, member) in [
        (PANE, "review", "reviewer"),
        (REVIEW_PANE, "lead", "leader"),
    ] {
        let list = successful_member(&fixture, binary, pane, &["member", "list", TEAM], None).await;
        let list = &list["result"]["contexts"][0];
        assert!(
            list["message_recipient_ids"]
                .as_array()
                .unwrap()
                .contains(&member.into())
        );
        assert!(list.get("message_recipients").is_none(), "{list}");
        for target in [role, member] {
            let (message, receipt) = fixture
                .invoke_from(
                    binary,
                    pane,
                    &["message", "write", "--team", TEAM, "member", target],
                    Some("Isolated baseline Message."),
                    false,
                )
                .await;
            let (show, show_json) = fixture
                .invoke_from(
                    binary,
                    pane,
                    &["member", "show", "--team", TEAM, target],
                    None,
                    false,
                )
                .await;
            let (task, task_json) = fixture
                .invoke_from(
                    binary,
                    pane,
                    &[
                        "task",
                        "create",
                        "--team",
                        TEAM,
                        target,
                        "--summary",
                        "Isolated baseline Task",
                        "--acceptance",
                        "Check recipient selection",
                    ],
                    None,
                    false,
                )
                .await;
            println!(
                "baseline {pane} {target}: message={} {:?}, show={} {:?}, task={} {:?}",
                message.success(),
                receipt["code"],
                show.success(),
                show_json["code"],
                task.success(),
                task_json["code"]
            );
            assert_eq!(message.success(), target == member, "{receipt}");
            assert_eq!(
                show.success(),
                pane == PANE && target == member,
                "{show_json}"
            );
            assert_eq!(
                task.success(),
                pane == PANE && target == member,
                "{task_json}"
            );
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn compare_seated_lists(baseline: &Path, baseline_url: &str, candidate_url: &str) {
    let candidate = Path::new(CURRENT);
    let (mut old, mut old_worker, old_herdr) =
        seated_fixture(baseline, Some(baseline_url), None).await;
    let (mut new, mut new_worker, new_herdr) =
        seated_fixture(candidate, Some(candidate_url), None).await;
    let normalize = |mut json: serde_json::Value| {
        for row in json["result"]
            .get_mut("teams")
            .and_then(serde_json::Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            assert!(row["coordinator_node_id"].is_string());
            row["coordinator_node_id"] = "fixture-node".into();
        }
        for context in json["result"]
            .get_mut("contexts")
            .and_then(serde_json::Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            for pane in context
                .get_mut("result")
                .and_then(|result| result.get_mut("panes"))
                .and_then(serde_json::Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                assert!(pane["node_id"].is_string());
                pane["node_id"] = "fixture-node".into();
            }
        }
        json
    };
    for (kind, args) in list_commands(TEAM) {
        for (phase, pairs) in [("warmup", 1), ("aa", 2), ("ab", 5)] {
            for pair in 0..pairs {
                let mut first = None;
                for side in [pair % 2, 1 - pair % 2] {
                    let (fixture, binary) = if phase != "aa" && side == 1 {
                        (&new, candidate)
                    } else {
                        (&old, baseline)
                    };
                    let trace = fixture.trace.as_ref().unwrap();
                    trace.take_requests();
                    let started = std::time::Instant::now();
                    let (exit, json) = fixture.invoke_from(binary, PANE, &args, None, false).await;
                    let elapsed = started.elapsed().as_micros();
                    let (connections, requests) = trace.take_requests();
                    println!(
                        "LIST_SAMPLE {kind} {phase} {pair} {side} {connections} {requests} {elapsed} {}",
                        exit.code().unwrap_or(-1)
                    );
                    assert!(exit.success(), "{json}");
                    if binary == candidate {
                        assert_eq!((connections, requests), (1, 2));
                    } else {
                        assert_eq!((connections, requests), (3, 7));
                    }
                    let json = normalize(json);
                    if let Some(first) = &first {
                        assert_eq!(first, &json, "{kind}");
                    } else {
                        first = Some(json);
                    }
                }
            }
        }
    }
    stop(&mut old_worker).await;
    stop(&mut new_worker).await;
    stop(&mut old.server).await;
    stop(&mut new.server).await;
    old_herdr.abort();
    new_herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn member_delete_retries_transient_preparation_before_execute() {
    for refusal in [READER_UNAVAILABLE, OBSERVATION_UNAVAILABLE] {
        check_seating_refusal(
            PREPARE_ENTRY,
            refusal,
            None,
            &[PREPARE_ENTRY, PREPARE_ENTRY, EXECUTE_ENTRY],
        )
        .await;
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn member_delete_does_not_retry_a_definitive_execute_refusal() {
    check_seating_refusal(
        EXECUTE_ENTRY,
        Refusal {
            status: 403,
            message: "formation_preparation_rejected",
        },
        Some("client_member_credential_rejected"),
        &[PREPARE_ENTRY, EXECUTE_ENTRY],
    )
    .await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_write_recovers_pre_dispatch_gate_and_uncertain_submit() {
    check_message_send(None).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_message_write_recovers_pre_dispatch_gate_and_uncertain_submit() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    if let Some(baseline) = std::env::var_os("AZAMI_TEST_MESSAGE_SEND_BASELINE") {
        let baseline_url =
            azami_storage::test_postgres_url("AZAMI_TEST_MESSAGE_BASELINE_URL").unwrap();
        assert_ne!(url, baseline_url);
        compare_message_sends(Path::new(&baseline), &baseline_url, &url).await;
    } else {
        check_message_send(Some(&url)).await;
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn report_local_lookup_rejects_socket_permission_without_retrying() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local.path().into());
    let _local_worker = fixture.bind_local_terminal();
    let socket = azami_worker::hook_receipts::socket_path_for_runtime(Some(local.path())).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(
        tokio::net::UnixStream::connect(&socket)
            .await
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let (status, failure) = timeout(
        Duration::from_secs(3),
        fixture.invoke_from(binary, REVIEW_PANE, WRITE, Some(REPORT), false),
    )
    .await
    .expect("a socket permission refusal must return before the retry deadline");
    println!("socket permission refusal: {status}: {failure}");
    assert_eq!(status.code(), Some(15), "{failure}");
    assert_eq!(failure["code"], "client_member_credential_rejected");
    assert_eq!(failure["retry_safe"], false);
    assert!(trace.take().is_empty());
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn report_local_lookup_recovers_after_one_attempt_times_out() {
    use azami_worker::{hook_receipts::LocalHookReport, target_resolution::BUDGET};

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local.path().into());
    let listener = fixture.bind_local_terminal();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();

    let ((status, result), (_local_worker, _held)) = tokio::join!(
        fixture.invoke_from(binary, REVIEW_PANE, WRITE, Some(REPORT), false),
        async {
            let (request, held) = listener.receive_hook(BUDGET).await.unwrap();
            assert!(matches!(request, LocalHookReport::ResolveTargets(_)));
            // Leave this request unanswered for its entire socket budget.
            sleep(BUDGET).await;
            (
                receipt_socket::serve_fixture_targets(listener, &fixture.socket),
                held,
            )
        },
    );
    println!("Report after one socket timeout: {status}: {result}");
    assert!(status.success(), "{result}");
    assert_eq!(result["result"]["report_id"], "report:matrix-report");
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);

    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    assert_eq!(
        history(&storage)
            .await
            .iter()
            .filter(|event| event.entry.command_id.as_deref() == Some("matrix-report"))
            .count(),
        1
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn writes_keep_the_local_observation_error_before_execute() {
    let binary = Path::new(CURRENT);
    let close = ["task", "close", "task:matrix-task", "--team", TEAM];
    let message = ["message", "write", "member", "reviewer", "--team", TEAM];
    for (pane, args, body, stall) in [
        (PANE, message.as_slice(), Some(MESSAGE_BODY), false),
        (PANE, message.as_slice(), Some(MESSAGE_BODY), true),
        (REVIEW_PANE, WRITE, Some(REPORT), false),
        (PANE, close.as_slice(), None, false),
        (PANE, MEMBER_DELETE, None, false),
    ] {
        let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let local = tempfile::tempdir_in("/tmp").unwrap();
        fixture.socket = local.path().join("cli-herdr");
        fixture.member_runtime = Some(local.path().into());
        let _local_worker = fixture.publish_local_terminal();
        // Let preparation exhaust its configured budget before the fixture watchdog.
        std::fs::write(
            fixture.directory.path().join("config/azami/config.toml"),
            format!(
                "version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 1200\n[plugins.herdr.worker]\nenabled = true\n",
                fixture.origin
            ),
        )
        .unwrap();
        let local_herdr = start_fake_herdr(&fixture.socket);
        let trace = fixture.trace.as_ref().unwrap();
        let before = history(&storage).await;
        trace.take();
        let (arrived, resume) = trace.pause_request(PREPARE_ENTRY);
        let (status, failure) = {
            let operation = fixture.invoke_from(binary, pane, args, body, false);
            let mut operation = std::pin::pin!(operation);
            let watchdog = tokio::time::Instant::now() + Duration::from_secs(5);
            tokio::select! {
                early = &mut operation => panic!("{args:?} ended before Prepare: {early:?}"),
                reached = tokio::time::timeout_at(watchdog, arrived) => reached.unwrap().unwrap(),
            }
            local_herdr.abort();
            let _ = local_herdr.await;
            let stalled_herdr = if stall {
                std::fs::remove_file(&fixture.socket).unwrap();
                Some(UnixListener::bind(&fixture.socket).unwrap())
            } else {
                None
            };
            resume.send(()).unwrap();
            let _held = if let Some(listener) = &stalled_herdr {
                Some(
                    tokio::time::timeout_at(watchdog, listener.accept())
                        .await
                        .unwrap()
                        .unwrap(),
                )
            } else {
                None
            };
            tokio::time::timeout_at(watchdog, operation).await.unwrap()
        };
        assert_eq!(trace.take(), [PREPARE_ENTRY], "{args:?}");
        assert_eq!(
            status.code(),
            Some(if stall { 7 } else { 8 }),
            "{args:?}: {failure}"
        );
        assert_eq!(failure["retry_safe"], true, "{args:?}: {failure}");
        let next = failure["next_commands"][0].as_str().unwrap();
        if stall {
            assert_eq!(failure["code"], "client_deadline_exceeded");
            assert_eq!(
                failure["diagnostic"]["reason"],
                "member_verification_timed_out"
            );
            assert_eq!(next, "azami member show");
        } else if args == WRITE {
            assert_eq!(
                next,
                "azami task write 'task:matrix-task' --team='run:entry-compat' -k result -c 'matrix-report'"
            );
        } else {
            assert_eq!(next, "azami node show", "{args:?}: {failure}");
        }
        if !stall {
            assert_eq!(failure["code"], "client_unavailable");
            assert_eq!(
                failure["diagnostic"]["observation_stage"],
                "local_observation"
            );
        }
        assert_eq!(history(&storage).await.len(), before.len());
        stop(&mut worker).await;
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_write_lost_repeat_reply_returns_unknown_without_final_lookup() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    let before = history(&storage).await.len();
    trace.take();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 0);
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 1);
    let (exit, outcome) = fixture
        .invoke_from(
            binary,
            PANE,
            &["message", "write", "member", "reviewer", "--team", TEAM],
            Some("Fixture repeat committed before its response was lost"),
            false,
        )
        .await;
    assert_eq!(exit.code(), Some(9), "{outcome}");
    assert_eq!(outcome["code"], "client_outcome_unknown");
    assert_eq!(
        trace.take(),
        [
            PREPARE_ENTRY,
            EXECUTE_ENTRY,
            PREPARE_ENTRY,
            EXECUTE_ENTRY,
            PREPARE_ENTRY,
            EXECUTE_ENTRY,
        ],
    );
    let original = history(&storage).await[before..]
        .iter()
        .find(|entry| {
            matches!(
                entry.entry.event.transition,
                azami_formation::RunTransition::RecordMessage { .. }
            )
        })
        .and_then(|entry| entry.entry.command_id.clone())
        .unwrap();
    let (exit, receipt) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "message",
                "write",
                "--team",
                TEAM,
                "--command-id",
                &original,
            ],
            None,
            false,
        )
        .await;
    assert!(exit.success(), "{receipt}");
    assert_eq!(receipt["result"]["command_id"], original);
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    let entries = history(&storage).await;
    assert_eq!(
        entries[before..]
            .iter()
            .filter(|entry| matches!(
                entry.entry.event.transition,
                azami_formation::RunTransition::RecordMessage { .. }
            ))
            .count(),
        1,
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn check_message_send(database: Option<&str>) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_requests();
    seed_message(&fixture, binary).await;
    assert_eq!(trace.take_requests(), (1, 2));
    for (label, route, refusal, calls) in [
        (
            "prepare-gate",
            PREPARE_ENTRY,
            RpcFault::Refuse(READER_UNAVAILABLE),
            3,
        ),
        (
            "prepare-interrupted",
            PREPARE_ENTRY,
            RpcFault::Interrupted,
            3,
        ),
        (
            "prepare-reply-lost",
            PREPARE_ENTRY,
            RpcFault::LostCommittedReply,
            3,
        ),
        (
            "observation-gate",
            PREPARE_ENTRY,
            RpcFault::Refuse(OBSERVATION_UNAVAILABLE),
            3,
        ),
        (
            "submit-gate",
            EXECUTE_ENTRY,
            RpcFault::Refuse(READER_UNAVAILABLE),
            3,
        ),
        ("submit-pending", EXECUTE_ENTRY, RpcFault::Interrupted, 6),
        (
            "submit-committed",
            EXECUTE_ENTRY,
            RpcFault::LostCommittedReply,
            4,
        ),
    ] {
        let before = history(&storage).await.len();
        trace.take();
        trace.refuse_after(route, refusal, false, 0);
        let (exit, outcome) = fixture
            .invoke_from(
                binary,
                REVIEW_PANE,
                &["message", "write", "coordinator", "--team", TEAM],
                Some(label),
                false,
            )
            .await;
        let entries = history(&storage).await;
        let recorded = entries[before..]
            .iter()
            .filter(|entry| {
                matches!(
                    entry.entry.event.transition,
                    azami_formation::RunTransition::RecordMessage { .. }
                )
            })
            .count();
        let paths = trace.take();
        let rpc_calls = paths.len();
        if label == "observation-gate" {
            assert_eq!(paths, [PREPARE_ENTRY, PREPARE_ENTRY, EXECUTE_ENTRY]);
        }
        if label == "submit-committed" {
            // After losing Submit's response, check the RPC order and
            // verify that the result carries the recorded Command ID.
            assert_eq!(
                paths,
                [PREPARE_ENTRY, EXECUTE_ENTRY, PREPARE_ENTRY, EXECUTE_ENTRY]
            );
            assert_eq!(
                entries[before..]
                    .iter()
                    .find(|entry| matches!(
                        entry.entry.event.transition,
                        azami_formation::RunTransition::RecordMessage { .. }
                    ))
                    .unwrap()
                    .entry
                    .command_id
                    .as_deref()
                    .unwrap(),
                outcome["result"]["command_id"].as_str().unwrap(),
            );
        }
        eprintln!(
            "MESSAGE_SWAP {label} exit={:?} code={} recorded={recorded} rpc={rpc_calls}",
            exit.code(),
            outcome["code"]
        );
        assert!(exit.success(), "{label}: {outcome}");
        assert_eq!(recorded, 1, "{label}");
        assert_eq!(rpc_calls, calls, "{label}");
    }
    let before = history(&storage).await.len();
    trace.take();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 0);
    trace.refuse(
        EXECUTE_ENTRY,
        Refusal {
            status: 412,
            message: "message_outcome_unavailable",
        },
        false,
    );
    let (exit, outcome) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", "coordinator", "--team", TEAM],
            Some("Do not submit again without an open preparation"),
            false,
        )
        .await;
    assert_eq!(exit.code(), Some(9), "{outcome}");
    assert_eq!(
        history(&storage).await[before..]
            .iter()
            .filter(|entry| matches!(
                entry.entry.event.transition,
                azami_formation::RunTransition::RecordMessage { .. }
            ))
            .count(),
        0
    );
    assert_eq!(trace.take().len(), 4);
    let absent = format!("message-write-{}", "0".repeat(64));
    let (exit, lookup) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", "--team", TEAM, "--command-id", &absent],
            None,
            false,
        )
        .await;
    assert_eq!(exit.code(), Some(5), "{lookup}");
    assert_eq!(lookup["code"], "message_not_recorded");
    assert_eq!(lookup["retry_safe"], true);
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);

    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 0);
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 1);
    let (exit, outcome) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", "coordinator", "--team", TEAM],
            Some("Do not submit for a third time"),
            false,
        )
        .await;
    assert_eq!(exit.code(), Some(9), "{outcome}");
    assert_eq!(trace.take().len(), 6);
    assert_eq!(
        history(&storage).await[before..]
            .iter()
            .filter(|entry| matches!(
                entry.entry.event.transition,
                azami_formation::RunTransition::RecordMessage { .. }
            ))
            .count(),
        0
    );
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let local_runtime = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local_runtime.path().into());
    let _local_worker = fixture.publish_local_terminal();
    let destination = ["message", "write", "member", "reviewer", "--team", TEAM];
    let (arrived, resume) = trace.pause_execute();
    let mut sending = seated_json_command(&fixture, PANE, &destination)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    sending
        .stdin
        .take()
        .unwrap()
        .write_all(b"Send across replacement")
        .await
        .unwrap();
    timeout(Duration::from_secs(5), arrived)
        .await
        .unwrap()
        .unwrap();
    stop(&mut worker).await;
    fixture.restart(binary).await;
    (worker, _) = start_worker(&fixture, binary, &operator).await;
    let _ = resume.send(());
    let output = timeout(Duration::from_secs(10), sending.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(output.status.success(), "{output:?}");

    let message = "m".repeat(16 * 1024);
    successful_member(&fixture, binary, PANE, &destination, Some(&message)).await;
    let (exit, refusal) = fixture
        .invoke_from(binary, PANE, &destination, Some(&(message + "m")), false)
        .await;
    assert!(!exit.success());
    assert_eq!(refusal["code"], "invalid_arguments");
    assert!(refusal["message"].as_str().unwrap().contains("16 KiB"));
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let report = "r".repeat(64 * 1024);
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(&report)).await;
    let (exit, refusal) = fixture
        .invoke_from(binary, REVIEW_PANE, WRITE, Some(&(report + "r")), false)
        .await;
    assert!(!exit.success());
    assert_eq!(refusal["code"], "report_body_too_large");
    successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", "--team", TEAM, "task:matrix-task"],
        None,
    )
    .await;
    let trace = fixture.trace.as_ref().unwrap();
    let before = history(&storage).await.len();
    let (arrived, resume) = trace.pause_execute();
    let mut sending = seated_json_command(
        &fixture,
        REVIEW_PANE,
        &["message", "write", "coordinator", "--team", TEAM],
    )
    .stdin(Stdio::piped())
    .spawn()
    .unwrap();
    sending
        .stdin
        .take()
        .unwrap()
        .write_all(b"Revoke this sending seat")
        .await
        .unwrap();
    timeout(Duration::from_secs(5), arrived)
        .await
        .unwrap()
        .unwrap();
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    resume.send(()).unwrap();
    let output = timeout(Duration::from_secs(10), sending.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(output.status.code(), Some(9), "{output:?}");
    assert!(
        !history(&storage).await[before..]
            .iter()
            .any(|entry| matches!(
                entry.entry.event.transition,
                azami_formation::RunTransition::RecordMessage { .. }
            ))
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn member_move_role_swap_is_atomic_and_refuses_unfinished_work() {
    use azami_formation::{MemberId, Run, RunTransition};
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let added = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "add",
            "--team",
            TEAM,
            "--new-role",
            "docs@successor",
        ],
        None,
    )
    .await;
    let docs = added["result"]["added"][0]["member_id"].as_str().unwrap();
    let role_of = |events: &[azami_storage::LedgerEvent], id: &str| {
        let facts: Vec<_> = events.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&facts).unwrap();
        run.member_role(&MemberId(id.into())).unwrap().0.clone()
    };
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_all();
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "move",
            "reviewer",
            docs,
            "--role",
            "docs",
            "--role",
            "review",
            "--team",
            TEAM,
            "--command-id",
            "swap-roles",
        ],
        None,
    )
    .await;
    assert_eq!(
        trace.take(),
        [PREPARE_ENTRY, EXECUTE_ENTRY],
        "Role moves use the shared seating route",
    );
    let moved = history(&storage).await;
    assert_eq!(role_of(&moved, "reviewer"), "docs");
    assert_eq!(role_of(&moved, docs), "review");
    assert_eq!(
        moved
            .iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some("swap-roles")
                    && matches!(
                        row.entry.event.transition,
                        RunTransition::SeatingPlanApplied { entries: 2 }
                    )
            })
            .count(),
        1
    );

    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let before = history(&storage).await;
    let (exit, rejection) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "member",
                "move",
                "reviewer",
                docs,
                "--role",
                "review",
                "--role",
                "docs",
                "--team",
                TEAM,
                "--command-id",
                "swap-blocked-by-work",
            ],
            None,
            false,
        )
        .await;
    assert!(!exit.success(), "{rejection}");
    assert!(
        rejection["code"]
            .as_str()
            .unwrap()
            .starts_with("member_has_open"),
        "{rejection}"
    );
    let after = history(&storage).await;
    assert_eq!(role_of(&after, "reviewer"), role_of(&before, "reviewer"));
    assert_eq!(role_of(&after, docs), role_of(&before, docs));
    assert!(
        !after
            .iter()
            .any(|row| row.entry.command_id.as_deref() == Some("swap-blocked-by-work"))
    );

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn member_add_settles_a_lost_response_and_records_once() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    let add = [
        "member",
        "add",
        "--team",
        TEAM,
        "--new-role",
        "docs@successor",
        "--command-id",
        "add-docs-once",
    ];
    trace.take_all();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let result = successful_member(&fixture, binary, PANE, &add, None).await;
    assert_eq!(result["result"]["command_id"], "add-docs-once");
    assert_eq!(result["result"]["added"][0]["pane_id"], SUCCESSOR_PANE);
    assert_eq!(
        trace
            .take_all()
            .into_iter()
            .filter(|path| matches!(*path, PREPARE_ENTRY | EXECUTE_ENTRY))
            .collect::<Vec<_>>(),
        [PREPARE_ENTRY, EXECUTE_ENTRY, PREPARE_ENTRY],
    );
    let events = history(&storage).await;
    assert_no_formation_notices(&events);
    assert_eq!(
        events
            .iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some("add-docs-once")
                    && matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::RolesAdded { .. }
                    )
            })
            .count(),
        1,
    );

    // The caller can also repeat the same committed intent in a later invocation.
    let same = successful_member(&fixture, binary, PANE, &add, None).await;
    assert_eq!(same, result);
    assert_eq!(history(&storage).await, events);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn unresolved_member_add_guidance_distinguishes_named_and_inferred_windows() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_all();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    trace.refuse(PREPARE_ENTRY, PERMISSION_DENIED, false);
    let args = [
        "member",
        "add",
        "--team",
        TEAM,
        "review@successor",
        "--command-id",
        "add-review-once",
    ];
    let (status, error) = fixture.invoke_from(binary, PANE, &args, None, false).await;
    assert_eq!(status.code(), Some(9), "{error}");
    assert_eq!(error["code"], "client_outcome_unknown");
    assert_eq!(error["retry_safe"], false);
    assert!(error["retry_same_command"].is_null(), "{error}");
    assert_eq!(
        error["next_commands"],
        serde_json::json!([format!("azami team show '{TEAM}'")])
    );
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let before = history(&storage).await;
    assert_no_formation_notices(&before);
    assert_eq!(
        before
            .iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some("add-review-once")
                    && matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::ChangeSeat(_)
                    )
            })
            .count(),
        1,
    );
    let recorded = successful_member(&fixture, binary, PANE, &args, None).await;
    assert_eq!(recorded["result"]["added"][0]["pane_id"], SUCCESSOR_PANE);
    assert_eq!(history(&storage).await, before);

    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    trace.refuse(PREPARE_ENTRY, PERMISSION_DENIED, false);
    let args = ["member", "add", "--team", TEAM, "--new-role", "docs"];
    let (status, error) = fixture.invoke_from(binary, PANE, &args, None, false).await;
    assert_eq!(status.code(), Some(9), "{error}");
    assert_eq!(error["code"], "client_outcome_unknown");
    let prefix = format!("azami member add --team='{TEAM}' --command-id='");
    let command_id = error["retry_same_command"]
        .as_str()
        .and_then(|command| command.strip_prefix(&prefix))
        .and_then(|command| command.strip_suffix("' --new-role='docs'"))
        .unwrap_or_else(|| panic!("missing Command ID in retry guidance: {error}"));
    let recorded_events = history(&storage).await;
    assert_no_formation_notices(&recorded_events);
    let mut repeat = args.to_vec();
    repeat.extend(["--command-id", command_id]);
    let recorded = successful_member(&fixture, binary, PANE, &repeat, None).await;
    assert_eq!(recorded["result"]["added"][0]["pane_id"], REVIEW_PANE);
    assert_eq!(history(&storage).await, recorded_events);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn unknown_report_keeps_the_task_history_command() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, true, 0);
    let (status, error) = fixture
        .invoke_from(binary, REVIEW_PANE, WRITE, Some(REPORT), false)
        .await;
    assert_eq!(status.code(), Some(9), "{error}");
    assert_eq!(error["code"], "client_outcome_unknown");
    assert_eq!(
        error["next_commands"],
        serde_json::json!([format!(
            "azami task read 'task:matrix-task' --team='{TEAM}' --history"
        )]),
    );
    assert_eq!(
        error["retry_same_command"],
        format!("azami task write 'task:matrix-task' --team='{TEAM}' -k result -c 'matrix-report'"),
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_details_are_optional_in_the_cli() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let command_and_notices = |rows: Vec<azami_storage::LedgerEvent>, command: &str| {
        // Delivery progress can advance independently of the retried command.
        rows.into_iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some(command)
                    || matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::RegisterDelivery { .. }
                            | azami_formation::RunTransition::RegisterMessageNotice { .. }
                            | azami_formation::RunTransition::RegisterCancellationNotice { .. }
                    )
            })
            .collect::<Vec<_>>()
    };
    let create = [
        "task",
        "create",
        "reviewer",
        "--team",
        TEAM,
        "--summary",
        "Read the fixture",
        "--command-id",
        "no-criteria",
    ];
    let created = successful_member(&fixture, binary, PANE, &create, None).await;
    assert_eq!(created["result"]["task_id"], "task:no-criteria");
    let lookup = [
        "task",
        "create",
        "--team",
        TEAM,
        "--command-id",
        "no-criteria",
    ];
    let looked_up = successful_member(&fixture, binary, PANE, &lookup, None).await;
    assert_eq!(looked_up["result"]["task_id"], created["result"]["task_id"]);
    let before = command_and_notices(history(&storage).await, "no-criteria");
    let changed = [&create[..], &["--acceptance", "Add a condition later"]].concat();
    let (status, conflict) = fixture
        .invoke_from(binary, PANE, &changed, None, false)
        .await;
    assert_eq!(status.code(), Some(5), "{conflict}");
    assert_eq!(conflict["code"], "ledger_command_conflict");
    assert_eq!(
        command_and_notices(history(&storage).await, "no-criteria"),
        before
    );

    let list = ["task", "list", "--team", TEAM, "--all"];
    let tasks = successful_member(&fixture, binary, REVIEW_PANE, &list, None).await;
    assert!(
        tasks["result"]["contexts"][0]["result"]["entries"]
            .as_array()
            .unwrap_or_else(|| panic!("Task list did not return entries: {tasks}"))
            .iter()
            .any(|entry| {
                entry["task_id"] == "task:no-criteria"
                    && entry["summary"] == "Read the fixture"
                    && entry["acceptance"] == serde_json::json!([])
            })
    );
    let cancel = [
        "task",
        "cancel",
        "task:no-criteria",
        "--team",
        TEAM,
        "--command-id",
        "no-reason",
    ];
    let canceled = successful_member(&fixture, binary, PANE, &cancel, None).await;
    let replayed = successful_member(&fixture, binary, PANE, &cancel, None).await;
    assert_eq!(canceled["result"]["task_id"], replayed["result"]["task_id"]);
    assert_eq!(
        canceled["result"]["command_id"],
        replayed["result"]["command_id"]
    );
    let before = command_and_notices(history(&storage).await, "no-reason");
    let changed = [&cancel[..], &["--reason", "Add a reason later"]].concat();
    let (status, conflict) = fixture
        .invoke_from(binary, PANE, &changed, None, false)
        .await;
    assert_eq!(status.code(), Some(5), "{conflict}");
    assert_eq!(conflict["code"], "ledger_command_conflict");
    assert_eq!(
        command_and_notices(history(&storage).await, "no-reason"),
        before
    );
    let tasks = successful_member(&fixture, binary, REVIEW_PANE, &list, None).await;
    assert!(
        tasks["result"]["contexts"][0]["result"]["entries"]
            .as_array()
            .unwrap_or_else(|| panic!("Task list did not return entries: {tasks}"))
            .iter()
            .any(|entry| {
                entry["task_id"] == "task:no-criteria"
                    && entry["status"] == "canceled"
                    && entry["task_cancellation"]
                        == serde_json::json!({"task_id": "task:no-criteria", "reason": null})
            })
    );

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn closure_refusals_offer_commands_for_the_selected_team_and_task() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let task = "task:matrix-task";
    let inspect = format!("azami team show '{TEAM}'");
    let cancel = format!("azami task cancel '{task}' --team='{TEAM}'");
    for (args, code, next, copy) in [
        (
            &["task", "close", task, "--team", TEAM][..],
            "task_result_required",
            cancel.as_str(),
            "use the suggested task cancel command",
        ),
        (
            &["team", "close", TEAM],
            "team_has_open_tasks",
            inspect.as_str(),
            "azami task cancel",
        ),
        (
            MEMBER_DELETE,
            "member_has_open_tasks",
            inspect.as_str(),
            "azami task close",
        ),
        (
            &["member", "delete", "missing", "--team", TEAM],
            "invalid_arguments",
            inspect.as_str(),
            "No seated Member in this Team matches missing",
        ),
    ] {
        let (status, failure) = fixture.invoke_from(binary, PANE, args, None, false).await;
        assert!(!status.success(), "{failure}");
        assert_eq!(failure["code"], code, "{failure}");
        assert_eq!(
            failure["next_commands"],
            serde_json::json!([next]),
            "{failure}"
        );
        assert!(
            failure["message"].as_str().unwrap().contains(copy),
            "{failure}"
        );
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_close_settles_a_lost_response_and_records_once() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_all();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let result = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "close",
            "task:matrix-task",
            "--team",
            TEAM,
            "--command-id",
            "close-once",
        ],
        None,
    )
    .await;
    assert_eq!(result["result"]["command_id"], "close-once");
    assert_eq!(
        trace.take_all(),
        [PREPARE_ENTRY, EXECUTE_ENTRY, PREPARE_ENTRY, EXECUTE_ENTRY]
    );
    assert_eq!(
        history(&storage)
            .await
            .iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some("close-once")
                    && matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::CloseTask { .. }
                    )
            })
            .count(),
        1,
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn shorter_write_targets_are_unique_and_pinned() {
    check_shorter_write_targets(None).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_shorter_write_targets_are_unique_and_pinned() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_shorter_write_targets(Some(database.url())).await;
}

async fn check_shorter_write_targets(database: Option<&str>) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    let (status, error) = fixture
        .invoke_from(binary, PANE, &["team", "close"], None, false)
        .await;
    assert_eq!(status.code(), Some(2), "{error}");
    assert_eq!(error["code"], "invalid_arguments");

    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let mut progress = WRITE.to_vec();
    progress[6] = "progress";
    successful_member(&fixture, binary, REVIEW_PANE, &progress, Some(REPORT)).await;
    let (status, error) = fixture
        .invoke_from(binary, PANE, &["task", "close"], None, false)
        .await;
    assert!(!status.success(), "{error}");
    assert_eq!(error["code"], "task_selection_no_match");
    for (name, task, summary) in [
        ("ready-a", "task:ready-a", "First ready Task"),
        ("ready-b", "task:ready-b", "Second ready Task"),
    ] {
        let mut create = CREATE.to_vec();
        create[6] = summary;
        *create.last_mut().unwrap() = name;
        successful_member(&fixture, binary, PANE, &create, None).await;
        let mut result = WRITE.to_vec();
        result[4] = task;
        let report_id = format!("report-{name}");
        *result.last_mut().unwrap() = &report_id;
        successful_member(&fixture, binary, REVIEW_PANE, &result, Some(REPORT)).await;
    }
    trace.take_all();
    let (status, error) = fixture
        .invoke_from(binary, PANE, &["task", "close"], None, false)
        .await;
    assert!(!status.success(), "{error}");
    assert_eq!(error["code"], "task_selection_ambiguous");
    for value in [
        "task:ready-a",
        "task:ready-b",
        "First ready Task",
        "Second ready Task",
        "reviewer",
    ] {
        assert!(
            error["message"].as_str().unwrap().contains(value),
            "{error}"
        );
    }
    assert_eq!(trace.take_all(), [PREPARE_ENTRY]);
    successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", "task:ready-b"],
        None,
    )
    .await;
    trace.take_all();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    trace.refuse(PREPARE_ENTRY, PERMISSION_DENIED, false);
    let (status, lost) = fixture
        .invoke_from(binary, PANE, &["task", "close"], None, false)
        .await;
    assert!(!status.success(), "{lost}");
    assert_eq!(lost["code"], "client_outcome_unknown");
    assert_eq!(
        trace.take_all(),
        [PREPARE_ENTRY, EXECUTE_ENTRY, PREPARE_ENTRY]
    );
    let retry_prefix = format!("azami task close 'task:ready-a' --team='{TEAM}' --command-id='");
    let task_command = lost["retry_same_command"]
        .as_str()
        .and_then(|next| next.strip_prefix(&retry_prefix))
        .and_then(|id| id.strip_suffix("'"))
        .unwrap_or_else(|| panic!("missing Task ID and Command ID in retry guidance: {lost}"));
    let mut next_task = CREATE.to_vec();
    next_task[6] = "Next ready Task";
    *next_task.last_mut().unwrap() = "ready-next";
    successful_member(&fixture, binary, PANE, &next_task, None).await;
    let mut next_result = WRITE.to_vec();
    next_result[4] = "task:ready-next";
    *next_result.last_mut().unwrap() = "report-ready-next";
    successful_member(&fixture, binary, REVIEW_PANE, &next_result, Some(REPORT)).await;
    let retry = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", "--command-id", task_command],
        None,
    )
    .await;
    assert_eq!(retry["result"]["task_id"], "task:ready-a");
    trace.take_all();
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            PANE,
            &["task", "close", "--command-id", "unrecorded-close"],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{refusal}");
    assert_eq!(refusal["code"], "task_close_target_id_required");
    assert_eq!(trace.take_all(), [PREPARE_ENTRY]);
    let closing = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", "task:ready-next"],
        None,
    )
    .await;
    assert_eq!(closing["result"]["task_id"], "task:ready-next");
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "cancel",
            "task:matrix-task",
            "--reason",
            "Finished checking Progress",
        ],
        None,
    )
    .await;

    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    let (status, error) = fixture
        .invoke_from(
            binary,
            PANE,
            &["member", "add", "--team", TEAM, "review"],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{error}");
    assert_eq!(error["code"], "window_selection_ambiguous");
    for pane in [REVIEW_PANE, SUCCESSOR_PANE] {
        assert!(error["message"].as_str().unwrap().contains(pane), "{error}");
    }
    let review_added = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "add", "--team", TEAM, "review@successor"],
        None,
    )
    .await;
    let review_member = review_added["result"]["added"][0]["member_id"]
        .as_str()
        .unwrap();
    let review_displayed = azami_formation::ShortReference::from_member_id(review_member)
        .unwrap()
        .to_string();
    let add = ["member", "add", "--team", TEAM, "--new-role", "docs"];
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let added = successful_member(&fixture, binary, PANE, &add, None).await;
    assert_eq!(added["result"]["added"][0]["pane_id"], REVIEW_PANE);
    let command = added["result"]["command_id"].as_str().unwrap();
    let replay = successful_member(
        &fixture,
        binary,
        PANE,
        &[&add[..], &["--command-id", command]].concat(),
        None,
    )
    .await;
    assert_eq!(replay, added);
    let (status, error) = fixture
        .invoke_from(
            binary,
            PANE,
            &["member", "add", "--team", TEAM, "--new-role", "extra"],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{error}");
    assert_eq!(error["code"], "window_selection_no_match");
    let docs = added["result"]["added"][0]["member_id"].as_str().unwrap();
    let displayed = azami_formation::ShortReference::from_member_id(docs)
        .unwrap()
        .to_string();
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member", "move", &displayed, "review", "--role", "review", "--role", "docs", "--team",
            TEAM,
        ],
        None,
    )
    .await;
    let id_short = format!("id={displayed}");
    for rejected in ["missing-member", "id=review", id_short.as_str()] {
        let (status, error) = fixture
            .invoke_from(
                binary,
                PANE,
                &["member", "move", rejected, "--role", "docs", "--team", TEAM],
                None,
                false,
            )
            .await;
        assert_eq!(status.code(), Some(2), "{rejected}: {error}");
        assert_eq!(error["code"], "invalid_arguments", "{rejected}: {error}");
        assert!(
            error["message"].as_str().unwrap().contains(rejected),
            "the failure must name the Member it could not find: {error}"
        );
        assert!(
            error["next_commands"][0]
                .as_str()
                .unwrap()
                .starts_with("azami team show"),
            "the next command must list the seated Members: {error}"
        );
    }
    let exact_docs = format!("id={docs}");
    let exact_review = format!("id={review_member}");
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "move",
            &exact_docs,
            &exact_review,
            "--role",
            "docs",
            "--role",
            "review",
            "--team",
            TEAM,
        ],
        None,
    )
    .await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", &displayed, "--team", TEAM],
        None,
    )
    .await;
    let colliding = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "add",
            "--team",
            TEAM,
            "--new-role",
            &review_displayed,
        ],
        None,
    )
    .await;
    let colliding_id = format!(
        "id={}",
        colliding["result"]["added"][0]["member_id"]
            .as_str()
            .unwrap()
    );
    let (status, ambiguous) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "member",
                "move",
                &review_displayed,
                "--role",
                "docs",
                "--team",
                TEAM,
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2), "{ambiguous}");
    assert_eq!(ambiguous["code"], "invalid_arguments", "{ambiguous}");
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "move",
            &exact_review,
            "--role",
            "docs",
            "--team",
            TEAM,
        ],
        None,
    )
    .await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "move",
            &exact_review,
            "--role",
            "review",
            "--team",
            TEAM,
        ],
        None,
    )
    .await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", &colliding_id, "--team", TEAM],
        None,
    )
    .await;
    let refilled = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "add", "--team", TEAM, "docs"],
        None,
    )
    .await;
    assert_eq!(refilled["result"]["added"][0]["pane_id"], REVIEW_PANE);
    let (status, error) = fixture
        .invoke_from(
            binary,
            PANE,
            &["member", "delete", "id=docs", "--team", TEAM],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{error}");
    let refilled = format!(
        "id={}",
        refilled["result"]["added"][0]["member_id"]
            .as_str()
            .unwrap()
    );
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", &refilled, "--team", TEAM],
        None,
    )
    .await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "add", "--team", TEAM, "docs"],
        None,
    )
    .await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "docs", "--team", TEAM],
        None,
    )
    .await;

    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let (status, lost) = fixture
        .invoke_from(binary, PANE, &["team", "close", TEAM], None, false)
        .await;
    assert!(!status.success(), "{lost}");
    assert_eq!(lost["code"], "client_outcome_unknown");
    let retry_prefix = format!("azami team close '{TEAM}' --command-id='");
    let command = lost["retry_same_command"]
        .as_str()
        .and_then(|next| next.strip_prefix(&retry_prefix))
        .and_then(|id| id.strip_suffix("'"))
        .unwrap_or_else(|| panic!("missing Team ID and Command ID in retry guidance: {lost}"));
    let repeat = successful_member(
        &fixture,
        binary,
        PANE,
        &["team", "close", TEAM, "--command-id", command],
        None,
    )
    .await;
    assert_eq!(repeat["result"]["team_id"], TEAM);
    let created = successful_member(
        &fixture,
        binary,
        PANE,
        &["team", "create", "entry-compat"],
        None,
    )
    .await;
    let replacement = created["result"]["team_id"].as_str().unwrap();
    assert_ne!(replacement, TEAM);
    trace.take_all();
    let replay = successful_member(
        &fixture,
        binary,
        PANE,
        &["team", "close", "entry-compat", "--command-id", command],
        None,
    )
    .await;
    assert_eq!(replay["result"]["team_id"], TEAM);
    trace.take_all();
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "team",
                "close",
                "entry-compat",
                "--command-id",
                "unrecorded-team-close",
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2), "{refusal}");
    assert_eq!(refusal["code"], "team_target_id_required");
    assert_eq!(trace.take_all(), [PREPARE_ENTRY]);
    let closed = successful_member(
        &fixture,
        binary,
        PANE,
        &["team", "close", replacement],
        None,
    )
    .await;
    assert_eq!(closed["result"]["team_id"], replacement);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn team_writes_resolve_references() {
    check_team_write_references(None).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_team_writes_resolve_references() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_team_write_references(Some(database.url())).await;
}

async fn check_team_write_references(database: Option<&str>) {
    use azami_application::{InitialSeating, RunLifecycle, SeatingCommand};
    use azami_formation::{MemberId, RunId, RunStart, SeatingActor, SeatingChange, TeamName};

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    let command = "start-abcdabcd0123456789abcdef01234567";
    let team = format!("run:{command}");
    let colliding = "abcdabcd";
    // The lead's seat has no native route, so the Worker defers its formation notice.
    let (deferral, resume, deferred) = trace.pause_deferral();
    let created = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "create", "named", "--command-id", command],
        None,
    )
    .await;
    assert_eq!(created["result"]["team_id"], team);
    let original_id = RunId(team.clone());
    let duplicate_id = RunId("run:start-abcdabcd0123456789abcdef01234568".into());
    let storage = std::sync::Arc::new(storage);
    let lifecycle = RunLifecycle::new(std::sync::Arc::clone(&storage));
    let original = lifecycle.load_run(&original_id).await.unwrap().unwrap();
    let lead = original.start_facts().definition.coordinator.clone();
    let binding = original
        .seat_binding(original.occupant(&lead).unwrap())
        .unwrap();
    let owner = original.operator_id().unwrap();
    let operator = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    lifecycle
        .start_named_with_admission(
            &SeatingCommand {
                run: &duplicate_id,
                command_id: "colliding-team-name",
                occurred_at: 1,
                actor: &operator,
            },
            InitialSeating {
                start: RunStart {
                    definition: original.start_facts().definition.clone(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.3".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: owner.into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: lead,
                    member: MemberId("lead".into()),
                    binding: binding.clone(),
                }],
            },
            TeamName::parse("colliding-team-name").unwrap(),
            None,
            azami_storage::SeatingAdmission::new(|_| true),
        )
        .await
        .unwrap();
    let duplicate = duplicate_id.0.as_str();
    // That deferral is the last Event the Team creation leaves to the background.
    tokio::time::timeout_at(
        tokio::time::Instant::now() + Duration::from_secs(20),
        async {
            deferral.await.unwrap();
            resume.send(()).unwrap();
            deferred.await.unwrap();
        },
    )
    .await
    .expect("the formation notice's deferral was recorded");
    let original_before = storage.read_run_events(&original_id).await.unwrap();
    let duplicate_before = storage.read_run_events(&duplicate_id).await.unwrap();
    assert!(
        original_before.iter().any(|row| matches!(
            row.entry.event.transition,
            azami_formation::RunTransition::DeferDelivery { .. }
        )),
        "the comparison must start after the formation notice settles"
    );
    for (selector, code) in [
        ("absent-team", "team_name_not_found"),
        (colliding, "team_name_ambiguous"),
    ] {
        for args in [
            vec!["team", "close", selector],
            vec!["team", "rename", selector, "--name", "never-written"],
        ] {
            trace.take_all();
            let (status, refusal) = fixture
                .invoke_from(binary, SUCCESSOR_PANE, &args, None, false)
                .await;
            assert_eq!(status.code(), Some(5), "{refusal}");
            assert_eq!(refusal["code"], code);
            if selector == colliding {
                let message = refusal["message"].as_str().unwrap();
                assert!(
                    message.contains(&team) && message.contains(duplicate),
                    "{refusal}"
                );
            }
            assert_eq!(
                refusal["next_commands"],
                serde_json::json!(["azami member show"])
            );
            assert_eq!(trace.take_all(), [PREPARE_ENTRY]);
        }
    }
    assert_eq!(
        storage.read_run_events(&original_id).await.unwrap(),
        original_before
    );
    assert_eq!(
        storage.read_run_events(&duplicate_id).await.unwrap(),
        duplicate_before
    );
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            PANE,
            &["message", "write", colliding, "--team", TEAM],
            Some("A reply must select one destination Team."),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{refusal}");
    assert_eq!(
        refusal["code"], "message_destination_unavailable",
        "{refusal}"
    );
    assert_eq!(
        refusal["next_commands"],
        serde_json::json!(["azami team list"])
    );

    successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "close", duplicate],
        None,
    )
    .await;
    for (selector, name) in [
        ("named", "by-name"),
        ("ABCDABCD", "by-short"),
        (&team, "by-id"),
    ] {
        let result = successful_member(
            &fixture,
            binary,
            SUCCESSOR_PANE,
            &["team", "rename", selector, "--name", name],
            None,
        )
        .await;
        assert_eq!(result["result"]["team_id"], team);
        assert_eq!(result["result"]["team_name"], name);
    }
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let (status, lost) = fixture
        .invoke_from(
            binary,
            SUCCESSOR_PANE,
            &["team", "close", "by-id"],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{lost}");
    assert_eq!(lost["code"], "client_outcome_unknown");
    let retry = lost["retry_same_command"].as_str().unwrap();
    let command_id = retry
        .rsplit_once("--command-id='")
        .unwrap()
        .1
        .strip_suffix("'")
        .unwrap();
    let closed_events = storage.read_run_events(&original_id).await.unwrap();
    let result = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "close", "ABCDABCD", "--command-id", command_id],
        None,
    )
    .await;
    assert_eq!(result["result"]["team_id"], team);
    assert_eq!(
        storage.read_run_events(&original_id).await.unwrap(),
        closed_events
    );

    let second = "start-dcbaabcd0123456789abcdef01234567";
    successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "create", "close-by-short", "--command-id", second],
        None,
    )
    .await;
    let closed = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "close", "DCBAABCD"],
        None,
    )
    .await;
    assert_eq!(closed["result"]["team_id"], format!("run:{second}"));
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_destination_guidance_and_short_team_address() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let created = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &[
            "team",
            "create",
            "short-address",
            "--command-id",
            "start-abcdabcd0123456789abcdef01234567",
        ],
        None,
    )
    .await;
    let target = created["result"]["team_id"].as_str().unwrap();
    let short = azami_formation::ShortReference::from_team_id(target)
        .unwrap()
        .to_string();
    let uppercase = short.to_uppercase();
    for destination in [&short, &uppercase] {
        let sent = successful_member(
            &fixture,
            binary,
            PANE,
            &["message", "write", destination, "--team", TEAM],
            Some("Fixture Message"),
        )
        .await;
        assert_eq!(sent["result"]["recipient_team_id"], target);
    }

    for source in [None, Some("short-address")] {
        let (pane, destination) = if source.is_some() {
            (SUCCESSOR_PANE, "entry-compat")
        } else {
            (PANE, short.as_str())
        };
        let mut args = vec!["message", "write", destination];
        if let Some(source) = source {
            args.extend(["--team", source]);
        }
        let mut command = fixture.member_command(binary, pane);
        command
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .args(["--lang", "en"])
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"Fixture lookup")
            .await
            .unwrap();
        let output = timeout(Duration::from_secs(10), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let output = String::from_utf8(output.stdout).unwrap();
        let lookup = output.lines().last().unwrap();
        let args = lookup
            .strip_prefix("azami message write ")
            .and_then(|lookup| lookup.strip_suffix(" </dev/null"))
            .unwrap_or_else(|| panic!("{output}"));
        let (scope, reference) = args.split_once("-c ").unwrap();
        let reference = reference.trim_matches('\'');
        assert!(
            azami_formation::ShortReference::parse(reference).is_some(),
            "{lookup}"
        );
        if source.is_some() {
            assert_eq!(scope, format!("--team='{short}' "));
        } else {
            assert!(scope.is_empty(), "{lookup}");
        }
        let mut args = vec!["message", "write", "-c", reference];
        if source.is_some() {
            args.extend(["--team", &short]);
        }
        let recorded = successful_member(&fixture, binary, pane, &args, None).await;
        assert_eq!(
            recorded["result"]["source_team_id"].as_str(),
            Some(if source.is_some() { target } else { TEAM })
        );
        let canonical = recorded["result"]["command_id"].as_str().unwrap();
        assert!(canonical.starts_with(&format!("message-write-{reference}")));
        assert!(
            recorded["result"]["lookup_command"]
                .as_str()
                .unwrap()
                .contains(canonical)
        );
    }

    let outbox = async || {
        successful_member(
            &fixture,
            binary,
            PANE,
            &["message", "list", "--team", TEAM],
            None,
        )
        .await["messages"]
            .as_array()
            .unwrap()
            .len()
    };
    let before = outbox().await;
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            PANE,
            &["message", "write", "missing-team", "--team", TEAM],
            Some("Fixture Message"),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{refusal}");
    assert_eq!(
        refusal["next_commands"],
        serde_json::json!(["azami team list"])
    );
    let next = refusal["next_commands"][0].as_str().unwrap();
    let args = next.split_ascii_whitespace().skip(1).collect::<Vec<_>>();
    successful_member(&fixture, binary, PANE, &args, Some("Fixture Message")).await;
    assert_eq!(outbox().await, before);

    let (status, refusal) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", "invalid team", "--team", TEAM],
            Some("Fixture Message"),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2), "{refusal}");
    assert_eq!(
        refusal["next_commands"],
        serde_json::json!(["azami message write --help"])
    );
    let next = refusal["next_commands"][0].as_str().unwrap();
    let help = seated_json_command(
        &fixture,
        REVIEW_PANE,
        &next.split_ascii_whitespace().skip(1).collect::<Vec<_>>(),
    )
    .output()
    .await
    .unwrap();
    assert!(help.status.success(), "{help:?}");
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage: azami message write"));
    let (status, relay) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", &short, "--team", TEAM],
            Some("Fixture Message"),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{relay}");
    assert_eq!(relay["code"], "message_cross_team_coordinator_required");
    assert_eq!(
        relay["next_commands"],
        serde_json::json!([format!("azami message write coordinator --team='{TEAM}'")])
    );
    let (status, missing) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", "missing-team", "--team", TEAM],
            Some("Fixture Message"),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{missing}");
    assert_eq!(missing, relay);
    assert!(
        missing["message"]
            .as_str()
            .unwrap()
            .contains("Ask your own Team's coordinator to relay your Message.")
    );

    successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "show", &uppercase],
        None,
    )
    .await;
    let closed = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "close", &uppercase],
        None,
    )
    .await;
    assert_eq!(closed["result"]["team_id"], target);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_create_uses_input_not_team_selection_to_choose_lookup() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let lookup = ["task", "create", "--command-id", "matrix-task"];
    let before = history(&storage).await;
    let (rc, missing) = fixture
        .invoke_from(binary, PANE, &lookup, None, false)
        .await;
    assert_eq!(rc.code(), Some(9), "{missing}");
    assert_eq!(missing["code"], "client_outcome_unknown");
    assert_eq!(missing["retry_safe"], false);
    assert!(
        missing["next_commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|next| next.as_str().unwrap().contains("task create --command-id"))
    );
    assert_eq!(trace.take(), [PREPARE_ENTRY]);
    assert_eq!(history(&storage).await.len(), before.len());

    let no_team: Vec<_> = CREATE[..2].iter().chain(&CREATE[4..]).copied().collect();
    let mut exact = no_team.clone();
    exact[2] = "id=reviewer";
    exact.extend(["--team", "entry-compat"]);
    let mut role_as_id = exact.clone();
    role_as_id[2] = "id=review";
    let (rc, error) = fixture
        .invoke_from(binary, PANE, &role_as_id, None, false)
        .await;
    assert_eq!(rc.code(), Some(5), "{error}");
    assert_eq!(error["code"], "message_destination_unavailable", "{error}");
    assert_eq!(history(&storage).await.len(), before.len());

    let inferred = [
        "task",
        "create",
        "--summary",
        "Read the fixture",
        "--acceptance",
        "Give the fixture result",
        "--command-id",
        "matrix-task",
    ];
    let created = successful_member(&fixture, binary, PANE, &inferred, None).await;
    assert_eq!(created["result"]["task_id"], "task:matrix-task");
    let (status, refusal) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["task", "write", "-k", "progress", "-c", "new-report"],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2), "{refusal}");
    assert_eq!(refusal["code"], "missing_target");
    assert_eq!(
        refusal["next_commands"],
        serde_json::json!(["azami task write --help"])
    );
    for args in [&exact, &no_team] {
        let replay = successful_member(&fixture, binary, PANE, args, None).await;
        assert_eq!(replay["result"]["task_id"], created["result"]["task_id"]);
    }

    for team in [None, Some(TEAM), Some("entry-compat")] {
        let mut args = lookup.to_vec();
        if let Some(team) = team {
            args.extend(["--team", team]);
        }
        let found = successful_member(&fixture, binary, PANE, &args, None).await;
        assert_eq!(found["result"]["command_id"], "matrix-task");
        assert_eq!(found["result"]["task_id"], "task:matrix-task");
    }
    for (pane, team) in [(REVIEW_PANE, TEAM), (PANE, "run:elsewhere")] {
        let mut args = lookup.to_vec();
        args.extend(["--team", team]);
        let (rc, error) = fixture.invoke_from(binary, pane, &args, None, false).await;
        assert_eq!(rc.code(), Some(9), "{error}");
        assert_eq!(error["code"], "client_outcome_unknown");
    }

    let mut changed = no_team.clone();
    let summary = changed.iter().position(|arg| *arg == "--summary").unwrap();
    changed[summary + 1] = "Different work";
    let (rc, conflict) = fixture
        .invoke_from(binary, PANE, &changed, None, false)
        .await;
    assert_eq!(rc.code(), Some(5), "{conflict}");
    assert_eq!(conflict["code"], "ledger_command_conflict");

    let mut partial = lookup.to_vec();
    partial.extend(["--member", "reviewer"]);
    let (rc, error) = fixture
        .invoke_from(binary, PANE, &partial, None, false)
        .await;
    assert_eq!(rc.code(), Some(2), "{error}");
    let rows = history(&storage).await;
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                azami_formation::RunTransition::IssueTask { .. }
            ))
            .count(),
        1
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_writes_keep_their_dispatch_and_reconciliation_boundaries() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    for (index, (label, route, refusal, expected)) in [
        (
            "prepare-gate",
            PREPARE_ENTRY,
            RpcFault::Refuse(READER_UNAVAILABLE),
            0,
        ),
        (
            "prepare-interrupted",
            PREPARE_ENTRY,
            RpcFault::Interrupted,
            0,
        ),
        (
            "execute-gate",
            EXECUTE_ENTRY,
            RpcFault::Refuse(READER_UNAVAILABLE),
            0,
        ),
        ("execute-pending", EXECUTE_ENTRY, RpcFault::Interrupted, 0),
        (
            "execute-committed",
            EXECUTE_ENTRY,
            RpcFault::LostCommittedReply,
            0,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for kind in ["create", "progress", "result"] {
            let id = format!("swap-{kind}-{index}");
            let task_id = format!("task:{id}");
            let write_id = format!("report-{id}");
            let mut create = CREATE.to_vec();
            *create.last_mut().unwrap() = &id;
            let mut write = WRITE.to_vec();
            write[4] = &task_id;
            write[6] = kind;
            *write.last_mut().unwrap() = &write_id;
            let (pane, args, body, command_id) = if kind == "create" {
                (PANE, create, None, id.as_str())
            } else {
                successful_member(&fixture, binary, PANE, &create, None).await;
                (REVIEW_PANE, write, Some(REPORT), write_id.as_str())
            };
            trace.take();
            trace.refuse_after(route, refusal, false, 0);
            let (exit, outcome) = fixture.invoke_from(binary, pane, &args, body, false).await;
            let count = history(&storage)
                .await
                .iter()
                .filter(|entry| {
                    entry.entry.command_id.as_deref() == Some(command_id)
                        && matches!(
                            entry.entry.event.transition,
                            azami_formation::RunTransition::IssueTask { .. }
                                | azami_formation::RunTransition::RecordReport { .. }
                        )
                })
                .count();
            eprintln!(
                "TASK_SWAP {kind}/{label} exit={:?} code={} recorded={count}",
                exit.code(),
                outcome["code"]
            );
            assert_eq!(exit.code(), Some(expected), "{kind}/{label}: {outcome}");
            assert_eq!(count, usize::from(expected == 0), "{kind}/{label}");
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn in_flight_message_notice_deferral_reports_a_removed_destination() {
    use azami_formation::{DeliveryDeferralReason, RunTransition};

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    let (reserved, resume, response) = fixture.trace.as_ref().unwrap().pause_deferral();
    let (message, _) = seed_message(&fixture, binary).await;
    timeout(Duration::from_secs(5), reserved)
        .await
        .expect("the Worker reserved the notice and reported that its fixture has no Codex")
        .unwrap();
    successful_member(&fixture, binary, PANE, MEMBER_DELETE, None).await;
    resume.send(()).unwrap();
    let response = timeout(Duration::from_secs(5), response)
        .await
        .expect("the Server classified the in-flight notice deferral")
        .unwrap();
    assert!(
        response.contains("delivery_destination_changed"),
        "{response}"
    );

    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let removed_delivery = format!("delivery:{message}");
    let original_generation = history(&storage)
        .await
        .into_iter()
        .find_map(|row| match row.entry.event.transition {
            RunTransition::ReserveFencedDeliveryOffer {
                delivery,
                generation,
                ..
            } if delivery.0 == removed_delivery => Some(generation),
            _ => None,
        })
        .expect("the withdrawn notice was reserved before the barrier");

    // The remaining seat still receives valid offers on the same Worker
    // connection. This fixture has no eligible native input route.
    const NEXT_COMMAND: &str = "task-after-withdrawn-notice";
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "create",
            "--team",
            TEAM,
            "leader",
            "--summary",
            "Handle the next delivery",
            "--acceptance",
            "Record the outcome",
            "--command-id",
            NEXT_COMMAND,
        ],
        None,
    )
    .await;
    let next_delivery = format!("delivery:{NEXT_COMMAND}");
    timeout(Duration::from_secs(5), async {
        loop {
            assert!(
                worker.try_wait().unwrap().is_none(),
                "the Worker exited after the withdrawn notice was rejected"
            );
            let deferred = history(&storage).await.into_iter().find_map(|row| {
                match row.entry.event.transition {
                    RunTransition::DeferDelivery {
                        delivery,
                        generation,
                        reason,
                    } if delivery.0 == next_delivery => Some((generation, reason)),
                    _ => None,
                }
            });
            if let Some(deferred) = deferred {
                assert_eq!(
                    deferred,
                    (
                        Some(original_generation),
                        DeliveryDeferralReason::NoEligibleNativeRoute,
                    ),
                    "the same Worker generation handled the next valid offer"
                );
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Worker reports the outcome of the next valid delivery");

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_notice_session_change_is_visible_to_the_sender() {
    use azami_application::{RunLifecycle, SeatingCommand};
    use azami_formation::{
        DeliveryId, MemberId, RoleId, Run, RunId, RunTransition, SeatBinding, SeatingActor,
        SeatingChange,
    };

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let session_file = fixture.socket.with_file_name("fixture-review-session");
    let observe = async |session: &str| {
        let expected = serde_json::json!(["fixture", "codex", session]).to_string();
        timeout(Duration::from_secs(12), async {
            loop {
                if fixture_seating_view(&fixture)
                    .await
                    .unwrap_or_default()
                    .panes
                    .iter()
                    .any(|entry| {
                        entry.pane.pane_id == REVIEW_PANE
                            && entry.binding_revision.is_some()
                            && entry.pane.session.session_id == expected
                    })
                {
                    break;
                }
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("Worker publishes the requested fixture session");
    };
    let args = ["message", "write", "member", "reviewer", "--team", TEAM];
    std::fs::write(&session_file, "remote-session").unwrap();
    observe("remote-session").await;
    let sent = successful_member(&fixture, binary, PANE, &args, Some(MESSAGE_BODY)).await;
    let id = sent["result"]["command_id"].as_str().unwrap();
    let notice = DeliveryId(format!(
        "delivery:{}",
        sent["result"]["message_id"].as_str().unwrap()
    ));
    let lookup = ["message", "write", "--team", TEAM, "--command-id", id];
    let read_notice = async || {
        let rows = history(&storage).await;
        let run = Run::replay(
            &rows
                .iter()
                .map(|row| row.entry.event.clone())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        (run.message_notice_attempt(&notice), rows.iter().any(|row| {
            matches!(&row.entry.event.transition, RunTransition::ReserveFencedDeliveryOffer { delivery, .. } if delivery == &notice)
        }))
    };
    let checked = successful_member(&fixture, binary, PANE, &lookup, None).await;
    for result in [&sent["result"], &checked["result"]] {
        assert_eq!(result["notice_status"], "held");
        assert_eq!(result["notice_state"], "binding_changed");
        assert_eq!(result["message_id"], sent["result"]["message_id"]);
        assert!(
            result["notice_next"]
                .as_str()
                .unwrap()
                .contains("azami team show")
        );
        assert_eq!(
            result["lookup_command"],
            format!("azami message write --team='{TEAM}' -c '{id}' </dev/null")
        );
    }
    assert_eq!(read_notice().await, (Some((1, 0)), false));
    std::fs::write(&session_file, REVIEW_SESSION).unwrap();
    observe(REVIEW_SESSION).await;
    timeout(Duration::from_secs(12), async {
        loop {
            let (attempt, reserved) = read_notice().await;
            if let (Some((2.., _)), true) = (attempt, reserved) {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    }).await.expect("the original binding resumes notice offers and the Worker reports the missing native route");
    let retried = successful_member(&fixture, binary, PANE, &lookup, None).await;
    assert_eq!(retried["result"]["notice_state"], "retrying");

    // Moving the Role to the freshly observed session invalidates the old
    // pinned notice even though that pane can receive new work.
    std::fs::write(&session_file, "remote-session").unwrap();
    observe("remote-session").await;
    let held = successful_member(&fixture, binary, PANE, &args, Some(MESSAGE_BODY)).await;
    assert_eq!(held["result"]["notice_state"], "binding_changed");
    let held_id = held["result"]["command_id"].as_str().unwrap();
    let held_lookup = ["message", "write", "--team", TEAM, "--command-id", held_id];
    let held_notice = DeliveryId(format!(
        "delivery:{}",
        held["result"]["message_id"].as_str().unwrap()
    ));
    let lifecycle = RunLifecycle::new(Arc::new(storage));
    let team = RunId(TEAM.into());
    let run = lifecycle.load_run(&team).await.unwrap().unwrap();
    let old = MemberId("reviewer".into());
    let binding = run.seat_binding(&old).unwrap();
    let replacement = SeatBinding {
        window_id: None,
        session_id: r#"["fixture","codex","remote-session"]"#.into(),
        ..binding.clone()
    };
    let changes = [SeatingChange::Transfer {
        role: RoleId("review".into()),
        outgoing: old,
        successor: MemberId("reviewer-returned".into()),
        binding: replacement,
        tasks: vec![],
    }];
    lifecycle
        .apply_seating_plan(
            &SeatingCommand {
                run: &team,
                command_id: "notice-fixture-replace-seat",
                occurred_at: 2,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
            },
            &run.seating_revision(&changes),
            &changes,
            |_| true,
        )
        .await
        .unwrap();
    let rebound = successful_member(&fixture, binary, PANE, &held_lookup, None).await;
    assert_eq!(rebound["result"]["notice_state"], "suppressed");
    assert_eq!(rebound["result"]["notice_status"], "not_delivered");
    assert_eq!(
        rebound["result"]["message_id"],
        held["result"]["message_id"]
    );
    let run = lifecycle.load_run(&team).await.unwrap().unwrap();
    assert!(run.message_notice_destination(&held_notice).is_none());
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_reads_and_lookup_use_shared_entry() {
    check_message_reads(None).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_completion_uses_shared_entry() {
    check_task_completion(None).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_task_completion_uses_shared_entry() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    check_task_completion(Some(&url)).await;
}

async fn check_task_completion(database: Option<&str>) {
    let candidate = Path::new(CURRENT);
    let baseline = std::env::var_os("AZAMI_TEST_TASK_COMPLETION_BASELINE").map(PathBuf::from);
    if let Some(old) = baseline.as_deref() {
        let old_url = database.map(|_| {
            azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_TASK_COMPLETION_BASELINE_URL")
                .unwrap()
        });
        assert!(old_url.is_none() || old_url.as_deref() != database);
        task_completion_samples(old, old, old_url.as_deref(), "old", [0, 1]).await;
    }
    task_completion_samples(candidate, candidate, database, "new", [0, 1]).await;
    if database.is_none()
        && let Some(previous) = std::env::var_os("AZAMI_TEST_RETIREMENT_CLI").map(PathBuf::from)
    {
        task_completion_samples(candidate, &previous, None, "preceding-shared-cli", [0]).await;
    }
}

async fn task_completion_samples(
    server: &Path,
    cli: &Path,
    database: Option<&str>,
    arm: &str,
    samples: impl IntoIterator<Item = usize>,
) {
    let (mut fixture, mut worker, herdr) = seated_fixture(server, database, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    if arm == "preceding-shared-cli" {
        trace.take_all();
        successful_member(&fixture, cli, PANE, &["pane", "list"], None).await;
        assert_eq!(trace.take_all(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    }
    if arm == "new" && database.is_none() {
        trace.take_all();
        trace.take_requests();
        for operation in ["close", "cancel"] {
            let mut args = vec!["task", operation, "task:missing", "--team", "run:unseated"];
            if operation == "cancel" {
                args.extend(["--reason", "Fixture reason"]);
            }
            let (status, error) = fixture.invoke_from(cli, PANE, &args, None, false).await;
            assert!(!status.success(), "{args:?}: {error}");
            assert_eq!(error["code"], "member_selection_no_match");
            assert_eq!(error["actor"]["mode"], "member");
            assert_eq!(trace.take_all(), [PREPARE_ENTRY]);
            trace.take_requests();
        }
    }
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    for sample in samples {
        for operation in ["close", "cancel"] {
            let seed = format!("{operation}-input-{sample}");
            let task = format!("task:{seed}");
            let id = format!("{operation}-command-{sample}");
            let mut create = CREATE.to_vec();
            *create.last_mut().unwrap() = &seed;
            if arm == "old" {
                create.insert(4, "--member");
            }
            successful_member(&fixture, server, PANE, &create, None).await;
            if operation == "close" {
                let mut write = WRITE.to_vec();
                write[4] = &task;
                if arm == "old" {
                    write.insert(4, "--task");
                }
                let report_id = format!("report-{seed}");
                *write.last_mut().unwrap() = &report_id;
                successful_member(&fixture, server, REVIEW_PANE, &write, Some(REPORT)).await;
            }
            let mut args = vec![
                "task",
                operation,
                &task,
                "--team",
                TEAM,
                "--command-id",
                &id,
            ];
            if operation == "cancel" {
                args.extend(["--reason", "The fixture is complete"]);
            }
            trace.take_all();
            trace.take_requests();
            if arm == "new" && database.is_none() && sample == 0 && operation == "close" {
                trace.refuse(
                    EXECUTE_ENTRY,
                    Refusal {
                        status: 412,
                        message: "delivery_input_lease_active",
                    },
                    false,
                );
                let before = history(&storage).await;
                let (status, error) = fixture.invoke_from(cli, PANE, &args, None, false).await;
                assert_eq!(status.code(), Some(5), "{error}");
                assert_eq!(error["code"], "delivery_input_lease_active");
                assert_eq!(error["retry_safe"], true);
                assert!(error.get("abandon_after_unix_ms").is_none());
                assert_eq!(trace.take_all(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
                trace.take_requests();
                assert_eq!(history(&storage).await, before);
            }
            let result = successful_member(&fixture, cli, PANE, &args, None).await;
            let paths = trace.take_all();
            let counts = trace.take_requests();
            assert_eq!(result["result"]["task_id"], task);
            assert_eq!(result["result"]["command_id"], id);
            if operation == "cancel" {
                assert_eq!(result["result"]["notice"]["task_id"], task);
            }
            if arm != "old" {
                assert_eq!(paths, [PREPARE_ENTRY, EXECUTE_ENTRY]);
                assert_eq!(counts, (1, 2));
                let retry = successful_member(&fixture, cli, PANE, &args, None).await;
                assert_eq!(retry["result"]["task_id"], task);
                assert_eq!(retry["result"]["command_id"], id);
            } else {
                assert!(paths.contains(&EXCHANGE_CREDENTIAL));
                assert!(paths.contains(&if operation == "close" {
                    "FormationService/CloseAssignment"
                } else {
                    "FormationService/CancelAssignment"
                }));
            }
            let committed = history(&storage)
                .await
                .into_iter()
                .filter(|event| {
                    event.entry.command_id.as_deref() == Some(id.as_str())
                        && matches!(
                            (operation, &event.entry.event.transition),
                            ("close", azami_formation::RunTransition::CloseTask { .. })
                                | ("cancel", azami_formation::RunTransition::CancelTask { .. })
                        )
                })
                .count();
            assert_eq!(committed, 1);
            println!(
                "COMPLETION_SAMPLE,{},{arm},{sample},{operation},{},{},{},{}",
                if database.is_some() {
                    "postgres"
                } else {
                    "sqlite"
                },
                counts.0,
                counts.1,
                result["result"]["notice"]["state"].as_str().unwrap_or("-"),
                paths.join("|"),
            );
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn explicit_coordinator_messages_use_shared_entry() {
    check_explicit_coordinator_messages(None).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_explicit_coordinator_messages_use_shared_entry() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    check_explicit_coordinator_messages(Some(&url)).await;
}

async fn check_explicit_coordinator_messages(database: Option<&str>) {
    use secrecy::ExposeSecret as _;

    const DESTINATION: &str = "run:announcement-peer";
    const TEXT: &str = "Fixture maintenance announcement";
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let pane = fixture_seating_view(&fixture)
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|entry| entry.pane.pane_id == REVIEW_PANE)
        .unwrap();
    let node = pane.node_id.clone();
    fixture_operator::seed_retained_team(
        &fixture.database_url,
        StartRunRequest {
            team_name: "all-coordinators".into(),
            command_id: "announcement-peer".into(),
            formation_toml:
                "version = 1\nid = 'peer'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n".into(),
            initial_seats: vec![SeatAdd {
                role_id: "lead".into(),
                member_id: "peer".into(),
                target: SeatTarget {
                    node_id: node,
                    pane_id: REVIEW_PANE.into(),
                    session_id: pane.pane.session.session_id.clone(),
                    window_id: pane.pane.window_id.clone(),
                    binding_revision: pane.binding_revision.unwrap(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    for args in [["task", "read"], ["message", "read"]] {
        let (status, failure) = fixture
            .invoke_from(binary, REVIEW_PANE, &args, None, false)
            .await;
        assert_eq!(status.code(), Some(2), "{failure}");
        assert_eq!(failure["code"], "member_selection_ambiguous");
        let message = failure["message"].as_str().unwrap();
        assert!(
            message.contains(TEAM) && message.contains(DESTINATION),
            "{failure}"
        );
    }
    let trace = fixture.trace.as_ref().unwrap();
    let args = ["message", "write", "all-coordinators", "--team", TEAM];
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    history_after(&storage, "Task delivery recovery recorded", |events| {
        events.iter().any(|row| {
            matches!(
                &row.entry.event.transition,
                azami_formation::RunTransition::RecordDeliveryRecovery { delivery, .. }
                    if delivery.0 == "delivery:matrix-task"
            )
        })
    })
    .await;
    // Keep the initial Message's acknowledgement in flight while checking that
    // rejected commands do not append Events to either Team.
    let (reserved, resume, response) = trace.pause_deferral();
    drop(response);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    {
        trace.take();
        trace.take_requests();
        let (status, result) = fixture
            .invoke_from(binary, PANE, &args, Some(TEXT), false)
            .await;
        assert!(status.success(), "{result}");
        let counts = trace.take_requests();
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
        assert_eq!(counts, (1, 2));
        let result = &result["result"];
        assert_eq!(result["recipient_team_id"], DESTINATION);
        let id = result["command_id"].as_str().unwrap();
        let lookup = ["message", "write", "--command-id", id, "--team", TEAM];
        let (status, receipt) = fixture
            .invoke_from(binary, PANE, &lookup, None, false)
            .await;
        assert!(status.success(), "{receipt}");
        assert_eq!(receipt["result"]["recipient_team_id"], DESTINATION);
        let message = format!("message:{id}");
        let value = successful_member(
            &fixture,
            binary,
            REVIEW_PANE,
            &["message", "read", &message, "--team", DESTINATION],
            None,
        )
        .await;
        assert_eq!(value["result"]["messages"][0]["body"], TEXT);
    }
    tokio::time::timeout_at(deadline, reserved)
        .await
        .expect("the Message's deferral reached the proxy")
        .unwrap();
    let before = history(&storage).await;
    let destination_id = azami_formation::RunId(DESTINATION.into());
    let before_destination = storage.read_run_events(&destination_id).await.unwrap();
    for flag in ["--all", "--all-coordinators", "--operator"] {
        trace.take();
        let (status, rejected) = fixture
            .invoke_from(
                binary,
                PANE,
                &["message", "write", flag, "--team", TEAM],
                Some(TEXT),
                false,
            )
            .await;
        assert_eq!(status.code(), Some(2), "{rejected}");
        assert_eq!(rejected["code"], "invalid_arguments");
        assert!(trace.take().is_empty());
    }
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let worker_secret = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap()
    .secret;
    assert_eq!(
        legacy_announcement(
            &fixture.origin,
            TEXT.as_bytes(),
            worker_secret.expose_secret(),
            false
        )
        .await,
        400
    );
    assert!(matches!(
        legacy_announcement(&fixture.origin, TEXT.as_bytes(), OPERATOR, true).await,
        400 | 401 | 403
    ));
    assert_eq!(history(&storage).await, before);
    assert_eq!(
        storage.read_run_events(&destination_id).await.unwrap(),
        before_destination
    );
    resume.send(()).unwrap();
    for (fault, calls) in [
        (RpcFault::Interrupted, 6),
        (RpcFault::LostCommittedReply, 4),
    ] {
        trace.take();
        trace.refuse_after(EXECUTE_ENTRY, fault, false, 0);
        let (status, result) = fixture
            .invoke_from(binary, PANE, &args, Some(TEXT), false)
            .await;
        assert!(status.success(), "{result}");
        assert_eq!(result["result"]["recipient_team_id"], DESTINATION);
        assert_eq!(trace.take().len(), calls, "{result}");
    }
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 0);
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 1);
    let (status, result) = fixture
        .invoke_from(binary, PANE, &args, Some(TEXT), false)
        .await;
    assert!(!status.success(), "{result}");
    assert_eq!(result["code"], "client_outcome_unknown");
    let next = result["next_commands"][0].as_str().unwrap();
    let id = next
        .strip_prefix("azami message write --team='run:entry-compat' -c '")
        .and_then(|command| command.strip_suffix("' </dev/null"))
        .expect("the unknown outcome must preserve the original Command ID");
    assert!(id.starts_with("message-write-"));
    assert_eq!(trace.take().len(), 6, "{result}");
    let (status, lookup) = fixture
        .invoke_from(
            binary,
            PANE,
            &["message", "write", "--team", TEAM, "--command-id", id],
            None,
            false,
        )
        .await;
    assert!(!status.success(), "{lookup}");
    assert_eq!(lookup["code"], "message_outcome_pending");

    // The coordinator is still recorded in the ledger, but the live pane
    // now belongs to another session. Only the explicit send may wait for it.
    let changed = fixture.socket.with_file_name("fixture-review-session");
    let observe_review = async |session: &str| {
        let expected = serde_json::json!(["fixture", "codex", session]).to_string();
        timeout(Duration::from_secs(10), async {
            loop {
                let view = fixture_seating_view(&fixture).await.unwrap_or_default();
                if view.panes.iter().any(|pane| {
                    pane.pane.pane_id == REVIEW_PANE
                        && pane.binding_revision.is_some()
                        && pane.pane.session.session_id == expected
                }) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("Worker publishes the new review session");
    };
    std::fs::write(&changed, "replacement-review-session").unwrap();
    observe_review("replacement-review-session").await;
    let explicit = successful_member(
        &fixture,
        binary,
        PANE,
        &["message", "write", DESTINATION, "--team", TEAM],
        Some(TEXT),
    )
    .await;
    assert_eq!(explicit["result"]["recipient_team_id"], DESTINATION);
    std::fs::remove_file(&changed).unwrap();
    observe_review(REVIEW_SESSION).await;
    // Let the real Server seal a refused preparation before losing its reply.
    // Closing a pinned recipient after Prepare gives a deterministic refusal.
    let count_messages = async || {
        let mut count = 0;
        for team in [TEAM, DESTINATION] {
            count += storage
                .read_run_events(&azami_formation::RunId(team.into()))
                .await
                .unwrap()
                .iter()
                .filter(|row| {
                    matches!(
                        row.entry.event.transition,
                        azami_formation::RunTransition::RecordOperatorMessage { .. }
                            | azami_formation::RunTransition::RecordMessage { .. }
                    )
                })
                .count();
        }
        count
    };
    let before = count_messages().await;
    trace.take();
    let (arrived, resume) = trace.pause_execute();
    let close = async {
        timeout(Duration::from_secs(5), arrived)
            .await
            .unwrap()
            .unwrap();
        let (closed, result) = fixture
            .invoke_from(
                binary,
                REVIEW_PANE,
                &[
                    "team",
                    "close",
                    DESTINATION,
                    "--command-id",
                    "announcement-peer-close",
                ],
                None,
                false,
            )
            .await;
        assert!(closed.success(), "{result}");
        assert_eq!(
            count_messages().await,
            before + 1,
            "only the closing Team's notice was recorded"
        );
        trace.take();
        trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedRefusal, false, 0);
        resume.send(()).unwrap();
    };
    let ((status, result), ()) = tokio::join!(
        fixture.invoke_from(binary, PANE, &args, Some(TEXT), false),
        close,
    );
    assert!(!status.success(), "{result}");
    assert_eq!(status.code(), Some(5), "{result}");
    assert_eq!(result["code"], "message_not_recorded");
    assert_eq!(result["retry_safe"], true);
    let original_id = timeout(Duration::from_secs(2), async {
        loop {
            if let Some(id) = trace.refused_command.lock().unwrap().take() {
                break id;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        result["next_commands"],
        serde_json::json!(["azami message write --help"])
    );
    assert_eq!(
        trace.take(),
        [PREPARE_ENTRY, EXECUTE_ENTRY],
        "lookup only, no resubmission"
    );
    let (status, lookup) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "message",
                "write",
                "--team",
                TEAM,
                "--command-id",
                &original_id,
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(5), "{lookup}");
    assert_eq!(lookup["code"], "message_not_recorded");
    assert_eq!(lookup["retry_safe"], true);
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    assert_eq!(count_messages().await, before + 1);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[cfg(target_os = "macos")]
#[path = "fixtures/claude_pty_peer.rs"]
mod claude_pty_peer;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[allow(dead_code)]
#[path = "support/pairing_terminal.rs"]
mod fixture_terminal;
#[cfg(target_os = "macos")]
#[path = "fixtures/stock_claude.rs"]
mod stock_claude;

#[cfg(all(target_os = "macos", feature = "bundled-herdr"))]
#[path = "shared_entry_compat/native_seat_acceptance.rs"]
mod native_seat_acceptance;

async fn legacy_announcement(origin: &str, body: &[u8], bearer: &str, operator: bool) -> u16 {
    use azami_client::team_messages::PrepareTeamMessage;
    use buffa::Message as _;
    use sha2::{Digest as _, Sha256};

    let digest: [u8; 32] = Sha256::digest(body).into();
    let intent = Intent::MessageWrite(digest);
    let mut message = PrepareTeamMessage {
        body_sha256: digest.to_vec(),
        ..Default::default()
    }
    .encode_to_vec();
    message.extend([0x90, 0x01, 1]);
    let mut bytes = PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        payload_digest: intent.payload_digest().to_vec(),
        message_write: PrepareTeamMessage::decode_from_slice(&message)
            .unwrap()
            .into(),
        team_id: TEAM.into(),
        pane_id: PANE.into(),
        session_id: SESSION.into(),
        ..Default::default()
    }
    .encode_to_vec();
    // The former operator_message field was bool tag 23.
    if operator {
        bytes.extend([0xb8, 0x01, 1]);
    }
    let address = origin.strip_prefix("http://").unwrap();
    timeout(Duration::from_secs(4), async {
        let stream = TcpStream::connect(address).await.unwrap();
        let mut stream = BufReader::new(stream);
        let header = format!(
            "POST /azami.v1.{PREPARE_ENTRY} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/proto\r\nConnect-Protocol-Version: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()
        );
        stream.write_all(header.as_bytes()).await.unwrap();
        stream.write_all(&bytes).await.unwrap();
        let mut status = String::new();
        stream.read_line(&mut status).await.unwrap();
        status.split_whitespace().nth(1).unwrap().parse().unwrap()
    }).await.expect("response to the retired announcement request")
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_message_reads_and_lookup_use_shared_entry() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    if let Some(baseline) = std::env::var_os("AZAMI_TEST_MESSAGE_BASELINE") {
        let baseline_url =
            azami_storage::test_postgres_url("AZAMI_TEST_MESSAGE_BASELINE_URL").unwrap();
        assert_ne!(url, baseline_url, "use two independent databases");
        compare_message_reads(Path::new(&baseline), &baseline_url, &url).await;
    } else {
        check_message_reads(Some(&url)).await;
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn team_mutations_use_shared_entry() {
    check_team_mutations(None).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_team_mutations_use_shared_entry() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    check_team_mutations(Some(&url)).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn team_mutations_render_member_context_on_the_terminal() {
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let expected = format!("Member: leader | Team: {TEAM}\n");
    for operation in ["rename", "close"] {
        let mut args = vec!["team", operation, TEAM, "--command-id", operation];
        if operation == "rename" {
            args.extend(["--name", "fixture-renamed"]);
        }
        let output = fixture_command(fixture.directory.path(), Path::new(CURRENT))
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", PANE)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
            .args(["--lang", "en"])
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.starts_with(expected.as_bytes()), "{output:?}");
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn team_mutations_reject_a_transferred_coordinator_before_and_after_prepare() {
    let binary = Path::new(CURRENT);
    for (operation, no_seat) in [
        ("rename", "seat_binding_changed"),
        ("close", "member_selection_no_match"),
    ] {
        let (mut fixture, mut worker, herdr) = credential_fixture().await;
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let mut args = vec!["team", operation, TEAM, "--command-id", operation];
        if operation == "rename" {
            args.extend(["--name", "fixture-renamed"]);
        }

        let (arrived, resume) = trace.pause_execute();
        let child = seated_json_command(&fixture, PANE, &args).spawn().unwrap();
        timeout(Duration::from_secs(5), arrived)
            .await
            .unwrap()
            .unwrap();
        transfer_fixture_coordinator(&fixture).await;
        let after_transfer = history(&storage).await;
        resume.send(()).unwrap();
        let output = timeout(Duration::from_secs(10), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        assert!(!output.status.success(), "{operation}: {output:?}");
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["actor"]["mode"], "member", "{operation}: {error}");
        assert_eq!(error["actor"]["team_id"], TEAM, "{operation}: {error}");
        assert_eq!(
            error["actor"]["member_id"], "leader",
            "{operation}: {error}"
        );
        assert_eq!(
            error["actor"]["selection"], "selected",
            "{operation}: {error}"
        );
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
        assert_eq!(history(&storage).await, after_transfer);

        let (status, error) = fixture.invoke_from(binary, PANE, &args, None, false).await;
        assert!(!status.success(), "{operation}: {error}");
        assert_eq!(error["code"], no_seat, "{operation}: {error}");
        assert_eq!(
            error["actor"],
            serde_json::json!({"mode": "member"}),
            "{operation}: {error}"
        );
        assert_eq!(trace.take(), [PREPARE_ENTRY]);
        assert_eq!(history(&storage).await, after_transfer);
        stop(&mut worker).await;
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

async fn check_team_mutations(database: Option<&str>) {
    let candidate = Path::new(CURRENT);
    let baseline = std::env::var_os("AZAMI_TEST_TEAM_MUTATION_BASELINE").map(PathBuf::from);
    let previous = if let Some(old) = baseline.as_deref() {
        let old_database = database.map(|_| {
            azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_TEAM_MUTATION_BASELINE_URL")
                .unwrap()
        });
        assert!(old_database.is_none() || old_database.as_deref() != database);
        Some(team_mutation_samples(old, old, old_database.as_deref(), "old", 2).await)
    } else {
        None
    };
    let current = team_mutation_samples(candidate, candidate, database, "new", 2).await;
    if let Some(previous) = previous {
        assert_eq!(current, previous);
    }
    if database.is_none()
        && let Some(previous) = std::env::var_os("AZAMI_TEST_RETIREMENT_CLI").map(PathBuf::from)
    {
        let mixed =
            team_mutation_samples(candidate, &previous, None, "preceding-shared-cli", 1).await;
        assert_eq!(mixed.as_slice(), &current[..2]);
    }
}

async fn team_mutation_samples(
    server: &Path,
    cli: &Path,
    database: Option<&str>,
    arm: &str,
    samples: usize,
) -> Vec<serde_json::Value> {
    let mut results = Vec::new();
    let mut fixture = Fixture::start_with_database(server, false, database, true).await;
    let herdr = start_fake_herdr(&fixture.socket);
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    register_worker(&fixture).await;
    let (mut worker, seats) = start_worker(&fixture, server, &operator).await;
    let trace = fixture.trace.as_ref().unwrap();
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();

    for sample in 0..samples {
        let seed = format!("team-mutation-{sample}");
        let team = azami_formation::RunId(azami_client::start_run_id(&seed));
        let name = format!("renamed-mutation-{sample}");
        let mut request = StartRunRequest {
                        team_name: seed.clone(),
                        command_id: seed,
                        formation_toml: "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
                        initial_seats: seats.clone(),
                        ..Default::default()
        };
        if server == Path::new(CURRENT) {
            request.worker_create = Some(
                azami_cli::enrolled_create_source((PANE, SESSION), &request.command_id).unwrap(),
            )
            .into();
            fixture_worker_client(&fixture)
                .start_run(request)
                .await
                .unwrap();
        } else {
            operator.start_run(request).await.unwrap();
        }

        for (operation, legacy_rpc) in [
            ("rename", "FormationService/RenameTeam"),
            ("close", "FormationService/EndRun"),
        ] {
            let id = format!("team-mutation-{operation}-{sample}");
            let mut args = vec!["team", operation];
            if arm != "new" {
                args.push("--team");
            }
            args.extend([team.0.as_str(), "--command-id", &id]);
            if operation == "rename" {
                args.extend(["--name", &name]);
            }
            trace.take_all();
            trace.take_requests();
            let result = successful_member(&fixture, cli, PANE, &args, None).await;
            let paths = trace.take_all();
            let counts = trace.take_requests();
            assert_eq!(
                result["actor"],
                serde_json::json!({"mode": "member", "team_id": team.0, "member_id": "leader"})
            );
            assert_eq!(result["result"]["team_id"], team.0);
            assert_eq!(result["result"]["command_id"], id);
            if operation == "rename" {
                assert_eq!(result["result"]["team_name"], name);
            }
            if arm != "old" {
                assert_eq!(paths, [PREPARE_ENTRY, EXECUTE_ENTRY]);
                assert_eq!(counts, (1, 2));
                if operation == "rename" {
                    let retry = successful_member(&fixture, cli, PANE, &args, None).await;
                    assert_eq!(retry, result);
                }
            } else {
                assert!(paths.contains(&EXCHANGE_CREDENTIAL));
                assert!(paths.contains(&legacy_rpc));
            }
            let entries = storage.read_run_events(&team).await.unwrap();
            let committed = entries.iter().filter(|event| {
                event.entry.command_id.as_deref() == Some(id.as_str())
                    && matches!(
                        (operation, &event.entry.event.transition),
                        ("rename", azami_formation::RunTransition::TeamRenamed { .. })
                            | ("close", azami_formation::RunTransition::End)
                    )
            });
            assert_eq!(committed.count(), 1);
            results.push(result);
            println!(
                "TEAM_MUTATION_SAMPLE,{},{arm},{sample},{operation},{},{},{}",
                if database.is_some() {
                    "postgres"
                } else {
                    "sqlite"
                },
                counts.0,
                counts.1,
                paths.join("|"),
            );
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    results
}

async fn compare_message_sends(baseline: &Path, baseline_url: &str, candidate_url: &str) {
    let candidate = Path::new(CURRENT);
    let (mut old, mut old_worker, old_herdr) =
        seated_fixture(baseline, Some(baseline_url), None).await;
    let (mut new, mut new_worker, new_herdr) =
        seated_fixture(candidate, Some(candidate_url), None).await;
    let args = ["message", "write", "member", "reviewer", "--team", TEAM];
    let mut ids = std::collections::HashSet::new();
    for (phase, pairs) in [("warmup", 1), ("aa", 2), ("ab", 3)] {
        for pair in 0..pairs {
            for side in [pair % 2, 1 - pair % 2] {
                let (fixture, binary, expected) = if phase != "aa" && side == 1 {
                    (&new, candidate, (1, 2))
                } else {
                    (&old, baseline, (4, 7))
                };
                let trace = fixture.trace.as_ref().unwrap();
                trace.take_requests();
                let started = std::time::Instant::now();
                let (exit, json) = fixture
                    .invoke_from(binary, PANE, &args, Some(MESSAGE_BODY), false)
                    .await;
                let elapsed = started.elapsed().as_micros();
                let (connections, requests) = trace.take_requests();
                println!(
                    "SEND_SAMPLE {phase} {pair} {side} {connections} {requests} {elapsed} {}",
                    exit.code().unwrap_or(-1)
                );
                assert!(exit.success(), "{json}");
                assert_eq!((connections, requests), expected);
                let receipt = &json["result"];
                assert!(ids.insert(receipt["command_id"].as_str().unwrap().to_owned()));
                assert_eq!(receipt["source_team_id"], TEAM);
                assert_eq!(receipt["recipient_team_id"], TEAM);
                assert_eq!(receipt["source_member_id"], "leader");
                assert_eq!(receipt["recipient_member_id"], "reviewer");
                assert_eq!(receipt["notice_state"], "pending");
            }
        }
    }
    for (fixture, sent) in [(&old, 8), (&new, 4)] {
        let storage = azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap();
        assert_eq!(
            history(&storage)
                .await
                .iter()
                .filter(|event| matches!(
                    event.entry.event.transition,
                    azami_formation::RunTransition::RecordMessage { .. }
                ))
                .count(),
            sent
        );
    }
    stop(&mut old_worker).await;
    stop(&mut new_worker).await;
    stop(&mut old.server).await;
    stop(&mut new.server).await;
    old_herdr.abort();
    new_herdr.abort();
}

async fn compare_message_reads(baseline: &Path, baseline_url: &str, candidate_url: &str) {
    let candidate = Path::new(CURRENT);
    let (mut old, mut old_worker, old_herdr) =
        seated_fixture(baseline, Some(baseline_url), None).await;
    let (mut new, mut new_worker, new_herdr) =
        seated_fixture(candidate, Some(candidate_url), None).await;
    let old_message = seed_message(&old, baseline).await;
    let new_message = seed_message(&new, candidate).await;
    for (phase, pairs) in [("warmup", 3), ("aa", 12), ("ab", 12)] {
        for pair in 0..pairs {
            for case in ["inbox", "exact", "lookup"] {
                let mut notice = None;
                for side in [pair % 2, 1 - pair % 2] {
                    let (fixture, binary, (message, command), expected) =
                        if phase != "aa" && side == 1 {
                            (&new, candidate, &new_message, (1, 2))
                        } else {
                            (&old, baseline, &old_message, (3, 6))
                        };
                    let (pane, mut args) = match case {
                        "inbox" => (REVIEW_PANE, vec!["message", "read", "--team", TEAM]),
                        "exact" => (
                            REVIEW_PANE,
                            vec!["message", "read", message, "--team", TEAM],
                        ),
                        _ => (
                            PANE,
                            vec!["message", "write", "--team", TEAM, "--command-id", command],
                        ),
                    };
                    if case == "inbox" && binary == candidate {
                        args.push("--history");
                    }
                    let trace = fixture.trace.as_ref().unwrap();
                    trace.take_requests();
                    let started = std::time::Instant::now();
                    let (status, result) =
                        fixture.invoke_from(binary, pane, &args, None, false).await;
                    let elapsed = started.elapsed().as_micros();
                    let (connections, requests) = trace.take_requests();
                    println!(
                        "MESSAGE_SAMPLE {phase} {pair} {case} {side} {connections} {requests} {elapsed} {}",
                        status.code().unwrap_or(-1)
                    );
                    assert!(status.success(), "{case}: {status}: {result}");
                    assert_eq!((connections, requests), expected);
                    assert_message_read(&result, pane, message, command);
                    if case == "lookup" {
                        let state = result["result"]["notice_state"].as_str().unwrap();
                        if let Some(previous) = notice.replace(state.to_owned()) {
                            assert_eq!(
                                state, previous,
                                "fixture notice state changed within a pair"
                            );
                        }
                    }
                }
            }
        }
    }
    stop(&mut old_worker).await;
    stop(&mut new_worker).await;
    stop(&mut old.server).await;
    stop(&mut new.server).await;
    old_herdr.abort();
    new_herdr.abort();
}

const MESSAGE_BODY: &str = "Synthetic Message for the reader";

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn sqlite_retired_announcement_keeps_message_history() {
    retired_announcement_keeps_message_history(None).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_retired_announcement_keeps_message_history() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    retired_announcement_keeps_message_history(Some(database.url())).await;
}

async fn retired_announcement_keeps_message_history(database: Option<&str>) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let pane = fixture_seating_view(&fixture)
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|entry| entry.pane.pane_id == REVIEW_PANE)
        .unwrap();
    let mut history = Vec::new();
    for name in ["announcement-first", "announcement-second"] {
        let team = fixture_operator::seed_retained_team(
            &fixture.database_url,
            StartRunRequest {
                team_name: name.into(),
                command_id: name.into(),
                formation_toml:
                    "version = 1\nid = 'peer'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                        .into(),
                initial_seats: vec![SeatAdd {
                    role_id: "lead".into(),
                    member_id: "peer".into(),
                    target: SeatTarget {
                        node_id: pane.node_id.clone(),
                        pane_id: REVIEW_PANE.into(),
                        session_id: pane.pane.session.session_id.clone(),
                        window_id: pane.pane.window_id.clone(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .await;
        let sent = successful_member(
            &fixture,
            binary,
            PANE,
            &["message", "write", name, "--team", TEAM],
            Some(MESSAGE_BODY),
        )
        .await;
        let command = sent["result"]["command_id"].as_str().unwrap().to_owned();
        history.push((team.0, command));
    }
    let [(root_team, root_command), (child_team, child_command)] = history.try_into().unwrap();
    let (operator_message, operator_command) = seed_message(&fixture, binary).await;
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    azami_storage::test_fixtures::restore_fixture_announcement(
        &storage,
        &root_command,
        &child_command,
        &operator_command,
    )
    .await
    .unwrap();
    drop(storage);
    fixture.start_server(binary).await;
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let (mut worker, _) = start_worker(&fixture, binary, &operator).await;
    let local_runtime = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local_runtime.path().into());
    let _local_worker = fixture.publish_local_terminal();

    for (team, command) in [(&root_team, &root_command), (&child_team, &child_command)] {
        let message = format!("message:{command}");
        let read = successful_member(
            &fixture,
            binary,
            REVIEW_PANE,
            &["message", "read", &message, "--team", team],
            None,
        )
        .await;
        let messages = read["result"]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1, "{read}");
        assert_eq!(messages[0]["message_id"], message);
        assert_eq!(messages[0]["body"], MESSAGE_BODY);
        assert_eq!(messages[0]["source_team_id"], TEAM);
        assert_eq!(messages[0]["recipient_team_id"], team.as_str());
        let reference = &command.strip_prefix("message-write-").unwrap()[..8];
        for id in [command.as_str(), reference] {
            let (status, failure) = fixture
                .invoke_from(
                    binary,
                    PANE,
                    &["message", "write", "--team", TEAM, "-c", id],
                    None,
                    false,
                )
                .await;
            assert_eq!(status.code(), Some(5), "{failure}");
            assert_eq!(failure["code"], "message_not_found", "{failure}");
        }
    }
    let sent = successful_member(
        &fixture,
        binary,
        PANE,
        &["message", "list", "--team", TEAM],
        None,
    )
    .await;
    let messages = sent["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{sent}");
    assert_eq!(
        messages[0]["message_id"],
        format!("message:{child_command}")
    );
    assert_eq!(messages[1]["message_id"], format!("message:{root_command}"));

    let read = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["message", "read", &operator_message, "--team", TEAM],
        None,
    )
    .await;
    let message = &read["result"]["messages"][0];
    assert_eq!(message["message_id"], operator_message);
    assert_eq!(message["body"], MESSAGE_BODY);
    assert_eq!(message["source_mode"], "operator");
    assert!(message.get("source_member_id").is_none(), "{read}");
    let mut command = fixture.member_command(binary, REVIEW_PANE);
    let output = timeout(
        Duration::from_secs(10),
        command
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .args(["--lang", "en", "message", "read", "--team", TEAM])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let reference = azami_formation::ShortReference::from_message_id(&operator_message).unwrap();
    let attribution = format!("{reference}  Operator");
    assert!(text.lines().any(|line| line == attribution), "{text}");
    assert!(!text.contains("From "), "{text}");

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn seed_message(fixture: &Fixture, binary: &Path) -> (String, String) {
    let sent = successful_member(
        fixture,
        binary,
        PANE,
        &["message", "write", "member", "reviewer", "--team", TEAM],
        Some(MESSAGE_BODY),
    )
    .await;
    (
        sent["result"]["message_id"].as_str().unwrap().to_owned(),
        sent["result"]["command_id"].as_str().unwrap().to_owned(),
    )
}

fn seated_json_command(fixture: &Fixture, pane: &str, args: &[&str]) -> Command {
    let mut command = fixture.member_command(Path::new(CURRENT), pane);
    command
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .args(["--lang", "en", "--json"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

#[test]
#[cfg(feature = "bundled-herdr")]
fn herdr_registration_replacement_leaves_open_readers_intact() {
    use std::fs;

    let config = tempfile::tempdir().unwrap();
    let registry = config.path().join("herdr/plugins.json");
    fs::create_dir(registry.parent().unwrap()).unwrap();
    fs::write(&registry, "[]").unwrap();
    let prior = fs::File::open(&registry).unwrap();

    herdr_registration::register(config.path());

    assert_eq!(
        serde_json::from_reader::<_, serde_json::Value>(prior).unwrap(),
        serde_json::json!([])
    );
    let published: serde_json::Value =
        serde_json::from_slice(&fs::read(registry).unwrap()).unwrap();
    assert_eq!(published[0]["plugin_id"], "azami");
    assert_eq!(published[0]["enabled"], true);
}

async fn check_message_reads(database: Option<&str>) {
    use azami_formation::RunTransition;

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let empty = successful_member(&fixture, binary, REVIEW_PANE, &["message", "read"], None).await;
    assert_eq!(empty["result"]["messages"], serde_json::json!([]));
    assert!(empty["result"]["next_page_token"].is_null());
    let (message, command) = seed_message(&fixture, binary).await;
    let inbox = ["message", "read", "--team", TEAM, "--history"];
    let exact = ["message", "read", &message, "--team", TEAM];
    let lookup = ["message", "write", "--team", TEAM, "-c", &command];
    let before = history(&storage).await;
    let trace = fixture.trace.as_ref().unwrap();
    for (pane, args) in [
        (REVIEW_PANE, inbox.as_slice()),
        (REVIEW_PANE, &exact),
        (PANE, &lookup),
    ] {
        trace.take();
        trace.take_requests();
        let result = successful_member(&fixture, binary, pane, args, None).await;
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
        assert_eq!(trace.take_requests(), (1, 2));
        assert_message_read(&result, pane, &message, &command);
    }
    for (route, fault) in [
        (PREPARE_ENTRY, RpcFault::Refuse(READER_UNAVAILABLE)),
        (EXECUTE_ENTRY, RpcFault::Refuse(READER_UNAVAILABLE)),
        (EXECUTE_ENTRY, RpcFault::Interrupted),
    ] {
        trace.take();
        trace.refuse_after(route, fault, false, 0);
        let result = successful_member(&fixture, binary, PANE, &lookup, None).await;
        assert_message_read(&result, PANE, &message, &command);
        let paths = trace.take();
        assert_eq!(
            paths.iter().filter(|path| **path == route).count(),
            2,
            "{paths:?}"
        );
    }

    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let local_runtime = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local_runtime.path().into());
    let _local_worker = fixture.publish_local_terminal();
    for (pane, args) in [(REVIEW_PANE, exact.as_slice()), (PANE, lookup.as_slice())] {
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let (arrived, resume) = trace.pause_execute();
        let output = wait_for_paused_seated_command(&fixture, pane, args, arrived).await;
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
        stop(&mut worker).await;
        fixture.restart(binary).await;
        (worker, _) = start_worker(&fixture, binary, &operator).await;
        let _ = resume.send(());
        let output = timeout(Duration::from_secs(10), output)
            .await
            .unwrap()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        let result = serde_json::from_slice(&output.stdout).unwrap();
        assert_message_read(&result, pane, &message, &command);
        assert!(
            fixture
                .trace
                .as_ref()
                .unwrap()
                .take()
                .contains(&PREPARE_ENTRY)
        );
    }
    // The offer scanner can independently reserve or defer the existing notice
    // as the Worker reconnects. A read must not register another notice or Message.
    let command_history = |events: Vec<azami_storage::LedgerEvent>| {
        events
            .into_iter()
            .filter(|event| {
                !matches!(
                    event.entry.event.transition,
                    RunTransition::ReserveFencedDeliveryOffer { .. }
                        | RunTransition::RetryMessageNotice { .. }
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        command_history(history(&storage).await),
        command_history(before)
    );

    check_latest_message(&fixture, binary).await;

    let trace = fixture.trace.as_ref().unwrap();
    let (arrived, resume) = trace.pause_execute();
    let output = wait_for_paused_seated_command(&fixture, REVIEW_PANE, &exact, arrived).await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    resume.send(()).unwrap();
    let output = timeout(Duration::from_secs(10), output)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(output.status.code(), Some(6), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains(MESSAGE_BODY));
    stop(&mut worker).await;
    if database.is_some() {
        // Hold the real PostgreSQL writer lock until the child has exited.
        azami_storage::test_fixtures::with_fixture_writer_lock(&storage, stop(&mut fixture.server))
            .await
            .unwrap();
    } else {
        stop(&mut fixture.server).await;
    }
    herdr.abort();
}

async fn check_latest_message(fixture: &Fixture, binary: &Path) {
    let (oldest, _) = seed_message(fixture, binary).await;
    for _ in 0..19 {
        seed_message(fixture, binary).await;
    }
    let (latest, _) = seed_message(fixture, binary).await;
    let read = ["message", "read"];
    let exact = ["message", "read", &oldest, "--team", TEAM];
    let result = successful_member(fixture, binary, REVIEW_PANE, &exact, None).await;
    assert_eq!(result["result"]["messages"][0]["message_id"], oldest);

    let failed = seated_json_command(fixture, REVIEW_PANE, &read)
        .stdout(Stdio::from(std::fs::File::open("/dev/null").unwrap()))
        .spawn()
        .unwrap()
        .wait_with_output()
        .await
        .unwrap();
    assert_eq!(failed.status.code(), Some(74), "{failed:?}");
    let error: serde_json::Value = serde_json::from_slice(&failed.stderr).unwrap();
    assert_eq!(error["code"], "output_failed");

    let trace = fixture.trace.as_ref().unwrap();
    for _ in 0..2 {
        trace.take();
        let value = successful_member(fixture, binary, REVIEW_PANE, &read, None).await;
        let messages = value["result"]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["message_id"], latest);
        assert_eq!(messages[0]["body"], MESSAGE_BODY);
        assert!(value["result"]["next_page_token"].is_null());
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    }
    assert!(
        !fixture
            .directory
            .path()
            .join("home/.local/state/azami/message-read")
            .exists()
    );

    let history = ["message", "read", "--history"];
    let first = successful_member(fixture, binary, REVIEW_PANE, &history, None).await;
    let messages = first["result"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 20);
    assert_eq!(messages[0]["message_id"], latest);
    assert!(
        messages
            .iter()
            .all(|message| message["message_id"] != oldest)
    );
    let token = first["result"]["next_page_token"].as_str().unwrap();
    let next = ["message", "read", "--page-token", token];
    let older = successful_member(fixture, binary, REVIEW_PANE, &next, None).await;
    assert_eq!(older["result"]["messages"][0]["message_id"], oldest);
    let repeated = successful_member(fixture, binary, REVIEW_PANE, &next, None).await;
    assert_eq!(older, repeated);

    let (newer, _) = seed_message(fixture, binary).await;
    let value = successful_member(fixture, binary, REVIEW_PANE, &read, None).await;
    assert_eq!(value["result"]["messages"][0]["message_id"], newer);
}

async fn wait_for_paused_seated_command(
    fixture: &Fixture,
    pane: &str,
    args: &[&str],
    arrived: tokio::sync::oneshot::Receiver<()>,
) -> impl Future<Output = std::io::Result<std::process::Output>> + use<> {
    let mut output = Box::pin(
        seated_json_command(fixture, pane, args)
            .spawn()
            .unwrap()
            .wait_with_output(),
    );
    tokio::select! {
        ready = timeout(Duration::from_secs(5), arrived) => ready.unwrap().unwrap(),
        result = &mut output => panic!("CLI exited before the proxy pause: {result:?}"),
    }
    output
}

#[cfg(feature = "bundled-herdr")]
async fn wait_for_worker_observation_gap(fixture: &Fixture, pane: &str) {
    // The caller's command is paused. Isolate these setup probes from its RPC trace.
    let paths = &fixture.trace.as_ref().unwrap().paths;
    let command_paths = paths.lock().unwrap().len();
    timeout(Duration::from_secs(5), async {
        loop {
            if fixture_seating_view(fixture).await.is_none_or(|picker| {
                !picker
                    .panes
                    .iter()
                    .any(|entry| entry.pane.pane_id == pane && entry.binding_revision.is_some())
            }) {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("Server still has the old Worker's observation");
    let probes = paths.lock().unwrap().split_off(command_paths);
    assert!(
        probes
            .iter()
            .all(|path| [HANDSHAKE, PREPARE_ENTRY].contains(path)),
        "{probes:?}"
    );
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn prepared_message_reads_and_lookup_finish_while_the_worker_is_disconnected() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let (message, command) = seed_message(&fixture, binary).await;

    for (pane, args) in [
        (
            REVIEW_PANE,
            &["message", "read", &message, "--team", TEAM][..],
        ),
        (
            PANE,
            &["message", "write", "--team", TEAM, "--command-id", &command][..],
        ),
    ] {
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let (arrived, resume) = trace.pause_execute();
        let output = wait_for_paused_seated_command(&fixture, pane, args, arrived).await;
        stop(&mut worker).await;
        wait_for_worker_observation_gap(&fixture, pane).await;
        resume.send(()).unwrap();
        let output = timeout(Duration::from_secs(10), output)
            .await
            .unwrap()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        let result = serde_json::from_slice(&output.stdout).unwrap();
        assert_message_read(&result, pane, &message, &command);
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
        (worker, _) = start_worker(&fixture, binary, &operator).await;
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn unauthorized_prepared_operations_are_refused_during_worker_replacement() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let (_, command) = seed_message(&fixture, binary).await;

    for (args, expected_code) in [
        (&["team", "list"][..], "team_actor_required"),
        (
            &["member", "move", "leader", REVIEW_PANE, "--team", TEAM][..],
            "team_actor_required",
        ),
        (
            &["message", "write", "--team", TEAM, "--command-id", &command][..],
            "message_outcome_unavailable",
        ),
    ] {
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let before = usize::from(args.starts_with(&["member", "move"]));
        let (arrived, resume) = trace.pause_request_after(EXECUTE_ENTRY, before);
        let output = wait_for_paused_seated_command(&fixture, REVIEW_PANE, args, arrived).await;
        stop(&mut worker).await;
        wait_for_worker_observation_gap(&fixture, REVIEW_PANE).await;
        resume.send(()).unwrap();
        let output = timeout(Duration::from_secs(3), output)
            .await
            .unwrap()
            .unwrap();
        assert!(!output.status.success(), "{args:?}: {output:?}");
        let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(failure["code"], expected_code, "{args:?}: {failure}");
        assert_eq!(failure["retry_safe"], false, "{args:?}: {failure}");
        assert_eq!(
            trace.take(),
            [PREPARE_ENTRY, EXECUTE_ENTRY].repeat(1 + before),
            "{args:?}"
        );
        (worker, _) = start_worker(&fixture, binary, &operator).await;
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn a_known_session_change_refuses_message_reads_and_lookups_before_searching() {
    use azami_client::formation_entry::execute_formation_entry_request::Command as WireCommand;
    use azami_client::team_messages::{
        LookupTeamMessage, ReadTeamMessage, TeamMessageRequest, team_message_request::Action,
    };

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let (message, command) = seed_message(&fixture, binary).await;
    let foreign = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["message", "write", "member", "leader", "--team", TEAM],
        Some(MESSAGE_BODY),
    )
    .await;
    let foreign_command = foreign["result"]["command_id"].as_str().unwrap();
    let private = successful_member(
        &fixture,
        binary,
        PANE,
        &["message", "write", "member", "leader", "--team", TEAM],
        Some(MESSAGE_BODY),
    )
    .await;
    let private_message = private["result"]["message_id"].as_str().unwrap();
    let missing_command = format!("message-write-{}", "0".repeat(64));
    let missing_message = format!("message:{missing_command}");

    let mut panes: Vec<_> = fixture_seating_view(&fixture)
        .await
        .unwrap_or_default()
        .panes
        .into_iter()
        .filter_map(|entry| entry.pane.into_option())
        .collect();
    stop(&mut worker).await;
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap()
    .secret;
    let worker = Client::new(&fixture.origin, 4_000, Credential::Worker(credential)).unwrap();
    let connection = worker
        .clone()
        .connect_observing_worker(WorkerHandshake {
            heartbeat_interval_ms: 500,
            ..Default::default()
        })
        .await
        .unwrap();
    let publish = |sequence, panes| {
        connection.report_observations(
            sequence,
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes,
                ..Default::default()
            })),
        )
    };
    assert_eq!(
        publish(1, panes.clone()).await.unwrap(),
        azami_client::WorkerObservationOutcome::Accepted
    );
    let read = |id: &str| {
        Action::Read(Box::new(ReadTeamMessage {
            message_id: id.into(),
            ..Default::default()
        }))
    };
    let lookup = |id: &str| {
        Action::Lookup(Box::new(LookupTeamMessage {
            command_id: id.into(),
            ..Default::default()
        }))
    };
    let mut prepared = Vec::new();
    for (pane_id, action) in [
        (REVIEW_PANE, read(&message)),
        (REVIEW_PANE, read(&missing_message)),
        (REVIEW_PANE, read(private_message)),
        (PANE, lookup(&command)),
        (PANE, lookup(&missing_command)),
        (PANE, lookup(foreign_command)),
    ] {
        let pane = panes.iter().find(|pane| pane.pane_id == pane_id).unwrap();
        let request = TeamMessageRequest {
            action: Some(action),
            ..Default::default()
        };
        let intent = Intent::MessageRead(&request);
        let proof = worker
            .clone()
            .prepare_formation_entry(PrepareFormationEntryRequest {
                pane_id: pane.pane_id.clone(),
                session_id: pane.session.session_id.clone(),
                route: i32::from(intent.route() as u8).into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..member_show_preparation()
            })
            .await
            .unwrap()
            .unwrap();
        prepared.push((proof, WireCommand::ReadMessage(Box::new(request))));
    }

    for pane in &mut panes {
        let mut session = pane.session.as_option().unwrap().clone();
        session.session_id = format!(r#"["fixture","codex","replacement-{}"]"#, pane.pane_id);
        pane.session = session.into();
    }
    assert_eq!(
        publish(2, panes).await.unwrap(),
        azami_client::WorkerObservationOutcome::Accepted
    );
    for (proof, command) in prepared {
        let error = proof.execute(command).await.unwrap_err();
        assert_eq!(error.code(), "message_source_seat_required", "{error:?}");
    }
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn move_rejects_an_unseated_target_during_worker_replacement() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    let (arrived, resume) = trace.pause_request_after(EXECUTE_ENTRY, 1);
    let command = ["member", "move", "reviewer", REVIEW_PANE, "--team", TEAM];
    let output = wait_for_paused_seated_command(&fixture, PANE, &command, arrived).await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    stop(&mut worker).await;
    wait_for_worker_observation_gap(&fixture, PANE).await;
    resume.send(()).unwrap();
    let output = timeout(Duration::from_secs(3), output)
        .await
        .unwrap()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    let failure: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(failure["code"], "target_session_ineligible", "{failure}");
    assert_eq!(failure["retry_safe"], false, "{failure}");

    (worker, _) = start_worker(&fixture, binary, &operator).await;
    let (status, failure) = fixture
        .invoke_from(binary, PANE, &command, None, false)
        .await;
    assert!(!status.success(), "{failure}");
    assert_eq!(
        failure["code"], "member_rebind_target_not_found",
        "{failure}"
    );
    assert_eq!(failure["retry_safe"], false, "{failure}");
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

fn assert_message_read(result: &serde_json::Value, pane: &str, message: &str, command: &str) {
    let metadata = if pane == PANE {
        assert_eq!(result["result"]["message_id"], message);
        assert_eq!(result["result"]["command_id"], command);
        assert!(result["result"].get("body").is_none());
        &result["result"]
    } else {
        let messages = result["result"]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1, "{result}");
        assert_eq!(messages[0]["message_id"], message);
        assert_eq!(messages[0]["body"], MESSAGE_BODY);
        &messages[0]
    };
    assert_eq!(metadata["source_team_id"], TEAM);
    assert_eq!(metadata["recipient_team_id"], TEAM);
    assert_eq!(metadata["source_member_id"], "leader");
    assert_eq!(metadata["recipient_member_id"], "reviewer");
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn typed_seating_preparation_unavailability_retains_its_reason_at_the_deadline() {
    let binary = Path::new(CURRENT);
    for (refusal, code, reason) in [
        (
            READER_UNAVAILABLE,
            "client_ledger_reader_deadline_exceeded",
            None,
        ),
        (
            OBSERVATION_UNAVAILABLE,
            "client_unavailable",
            Some("member_observation_unavailable"),
        ),
    ] {
        let (mut fixture, mut worker, herdr) = credential_fixture().await;
        std::fs::write(
            fixture.directory.path().join("config/azami/config.toml"),
            format!(
                "version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 500\n[plugins.herdr.worker]\nenabled = true\n",
                fixture.origin
            ),
        )
        .unwrap();
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        trace.refuse(PREPARE_ENTRY, refusal, true);
        let (_, report) = fixture
            .invoke_from(binary, PANE, MEMBER_DELETE, None, false)
            .await;
        let attempts = trace
            .take()
            .into_iter()
            .filter(|path| *path != "WorkerService/DiscoverMemberSeats")
            .collect::<Vec<_>>();
        assert_eq!(report["code"], code, "{report}");
        assert_eq!(report["diagnostic"]["reason"].as_str(), reason, "{report}");
        assert!(
            attempts.len() > 1 && attempts.iter().all(|path| *path == PREPARE_ENTRY),
            "{attempts:?}"
        );
        stop(&mut worker).await;
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

#[cfg(feature = "bundled-herdr")]
async fn check_seating_refusal(
    route: &'static str,
    refusal: Refusal,
    expected_rejection: Option<&str>,
    expected: &[&str],
) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    trace.refuse(route, refusal, false);
    let (status, report) = fixture
        .invoke_from(binary, PANE, MEMBER_DELETE, None, false)
        .await;
    let paths = trace.take();
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    if let Some(code) = expected_rejection {
        assert!(!status.success(), "{report}");
        assert_eq!(report["code"], code, "{report}");
    } else {
        assert!(status.success(), "{status}: {report}; {paths:?}");
        assert!(report["result"].to_string().contains(TEAM), "{report}");
    }
    let attempts: Vec<_> = paths
        .into_iter()
        .filter(|path| *path != DISCOVER_SEATS)
        .collect();
    assert_eq!(attempts, expected);
}

#[cfg(feature = "bundled-herdr")]
async fn credential_fixture() -> (Fixture, Child, tokio::task::JoinHandle<()>) {
    credential_fixture_with_lifetime(None).await
}

#[cfg(feature = "bundled-herdr")]
async fn credential_fixture_with_lifetime(
    reader_lifetime_ms: Option<u64>,
) -> (Fixture, Child, tokio::task::JoinHandle<()>) {
    seated_fixture(Path::new(CURRENT), None, reader_lifetime_ms).await
}

fn install_recovery_fixture_tls(path: &Path, config: &Path, address: SocketAddr) -> String {
    use rcgen::{
        BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair, KeyUsagePurpose,
    };
    use std::io::Write as _;

    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let key = KeyPair::generate().unwrap();
    let issuer = CertifiedIssuer::self_signed(params, key).unwrap();
    let leaf = CertificateParams::new(vec![address.ip().to_string()]).unwrap();
    let key = KeyPair::generate().unwrap();
    let certificate = leaf.signed_by(&key, &issuer).unwrap();
    let path = path.canonicalize().unwrap();
    let cert = path.join("server.pem");
    let private_key = path.join("server.key");
    let ca = path.join("ca.pem");
    std::fs::write(&cert, certificate.pem()).unwrap();
    std::fs::write(&private_key, key.serialize_pem()).unwrap();
    std::fs::write(&ca, issuer.pem()).unwrap();
    let origin = format!("https://{address}");
    let runtime = path.join("admin");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&runtime)
        .unwrap();
    writeln!(
        std::fs::OpenOptions::new().append(true).open(config).unwrap(),
        "tls_cert = {cert:?}\ntls_key = {private_key:?}\n[enrollment_admin]\nruntime_directory = {runtime:?}\nhttps_origin = {origin:?}\nbootstrap_sha256 = {:?}",
        "12".repeat(32),
    )
    .unwrap();
    origin
}

async fn seated_fixture(
    binary: &Path,
    database: Option<&str>,
    reader_lifetime_ms: Option<u64>,
) -> (Fixture, Child, tokio::task::JoinHandle<()>) {
    let fixture =
        Fixture::start_with_reader_lifetime(binary, false, database, true, reader_lifetime_ms)
            .await;
    let herdr = start_fake_herdr(&fixture.socket);
    seat_fixture(fixture, binary, herdr).await
}

fn with_fixture_ca(fixture: &Fixture, client: Client) -> Client {
    if fixture.origin.starts_with("https://") {
        let pem = std::fs::read(fixture.directory.path().join("ca.pem")).unwrap();
        client
            .with_private_ca(azami_client::CaCertificates::from_pem(&pem).unwrap())
            .unwrap()
    } else {
        client
    }
}

async fn seat_fixture(
    fixture: Fixture,
    binary: &Path,
    herdr: tokio::task::JoinHandle<()>,
) -> (Fixture, Child, tokio::task::JoinHandle<()>) {
    let enrollment = register_worker(&fixture).await;
    if fixture.listeners.is_some() && binary == Path::new(CURRENT) {
        let worker = seat_enrolled_fixture(&fixture, binary, enrollment).await;
        return (fixture, worker, herdr);
    }
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let operator = with_fixture_ca(&fixture, operator);
    let (worker, seats) = start_worker(&fixture, binary, &operator).await;
    start_fixture_team(&operator, seats).await;
    (fixture, worker, herdr)
}

async fn seat_enrolled_fixture(
    fixture: &Fixture,
    binary: &Path,
    enrollment: enrolled_worker::EnrolledWorker,
) -> Child {
    let client = with_fixture_ca(
        fixture,
        Client::new(
            &fixture.origin,
            4_000,
            Credential::Worker(enrollment.credential),
        )
        .unwrap(),
    );
    let leader = std::fs::read_to_string(fixture.socket.with_file_name("fixture-leader-session"))
        .unwrap_or_else(|_| "fixture-session".into());
    let session = serde_json::json!(["fixture", "codex", leader]).to_string();
    let launch = azami_cli::enrolled_create_source((PANE, &session), &"entry-compat").unwrap();
    let (worker, seats) = start_worker_with_view(
        fixture,
        binary,
        |_| true,
        async || fixture_enrolled_view(&client, &launch).await,
    )
    .await;
    start_fixture_team_with(&client, seats, Some(launch)).await;
    worker
}

async fn fixture_enrolled_view(
    worker: &Client,
    launch: &azami_client::WorkerCreateSource,
) -> Option<azami_client::ReadPickerViewResponse> {
    match azami_cli::read_enrolled_panes(worker, launch).await {
        Ok(view) => Some(view),
        Err(azami_client::ClientError::MemberBinding(
            azami_client::MemberBindingFailure::ObservationUnavailable(_),
        )) => None,
        Err(error) => panic!("reading enrolled fixture panes: {error:?}"),
    }
}

async fn start_fixture_team(operator: &Client, seats: Vec<SeatAdd>) {
    start_fixture_team_with(operator, seats, None).await
}

async fn start_fixture_team_with(
    client: &Client,
    seats: Vec<SeatAdd>,
    launch: Option<azami_client::WorkerCreateSource>,
) {
    client
        .start_run(StartRunRequest {
            team_name: "entry-compat".into(),
            command_id: "entry-compat".into(),
            formation_toml: "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
            initial_seats: seats,
            worker_create: launch.into(),
            ..Default::default()
        })
        .await
        .unwrap();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn worker_display_name_follows_an_existing_seat() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    let config = fixture.directory.path().join("config/azami/worker.toml");
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap()
    .secret;
    let client = Client::new(&fixture.origin, 4_000, Credential::Worker(credential)).unwrap();
    let view = async || {
        use azami_client::formation_entry::{Intent, PrepareFormationEntryRequest};
        let intent = Intent::MemberSeating(br#"[2,[],[],[]]"#);
        match client
            .clone()
            .prepare_formation_entry(PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: TEAM.into(),
                pane_id: PANE.into(),
                session_id: SESSION.into(),
                command_id: "display-name-fixture".into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .await
        {
            Ok(prepared) => prepared.and_then(|value| value.scope.seating_view.into_option()),
            Err(ClientError::MemberBinding(
                azami_client::MemberBindingFailure::ObservationUnavailable(_),
            )) => None,
            Err(error) => panic!("seated fixture inventory: {error:?}"),
        }
    };
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let show_args = ["team", "show", TEAM];
    let before = successful_member(&fixture, binary, PANE, &show_args, None).await;
    let leader = |value: &serde_json::Value| {
        value["result"]["contexts"][0]["result"]["member_overview"]["members"][0]["seat"].clone()
    };
    let original_seat = leader(&before);
    assert!(original_seat.get("node_display_name").is_none());
    let preceding = std::env::var_os("AZAMI_TEST_COMPAT_DEVELOP").map(PathBuf::from);
    let mut cases = vec![
        (binary, "display_name = 'build-box'", Some("build-box")),
        (binary, "display_name = 42", Some("build-box")),
        (
            binary,
            r#"display_name = "build\u0000box""#,
            Some("build-box"),
        ),
        (binary, "", Some("build-box")),
        (binary, "display_name = ''", None),
    ];
    if let Some(old) = preceding.as_deref() {
        cases.insert(1, (old, "display_name = 'build-box'", Some("build-box")));
    }
    for (worker_binary, setting, name) in cases {
        let previous = view()
            .await
            .unwrap()
            .panes
            .into_iter()
            .find(|pane| pane.pane.pane_id == PANE)
            .unwrap();
        stop(&mut worker).await;
        if name.is_some() && setting == "display_name = 42" {
            let names = storage
                .worker_display_names(std::slice::from_ref(&previous.node_id))
                .await
                .unwrap();
            assert_eq!(
                names.get(&previous.node_id).map(String::as_str),
                Some("build-box")
            );
        }
        std::fs::write(&config, format!("[worker]\n{setting}\n")).unwrap();
        (worker, _) = start_worker_with_view(
            &fixture,
            worker_binary,
            |view| {
                view.pane.pane_id != previous.pane.pane_id
                    || (view.node_id == previous.node_id
                        && view.pane.session.session_id == previous.pane.session.session_id
                        && view.binding_revision != previous.binding_revision)
            },
            async || view().await,
        )
        .await;
        for args in [
            &show_args[..],
            &["member", "show"][..],
            &["member", "list"][..],
        ] {
            let status = successful_member(&fixture, binary, PANE, args, None).await;
            let mut seat = leader(&status);
            assert_eq!(
                seat.as_object_mut()
                    .unwrap()
                    .remove("node_display_name")
                    .as_ref()
                    .and_then(serde_json::Value::as_str),
                name
            );
            assert_eq!(seat, original_seat, "{args:?}");
        }
        if worker_binary != binary {
            let old_cli = successful_member(&fixture, worker_binary, PANE, &show_args, None).await;
            assert_eq!(leader(&old_cli), original_seat);
            successful_member(
                &fixture,
                binary,
                PANE,
                &[
                    "task",
                    "create",
                    "--team",
                    TEAM,
                    "reviewer",
                    "--summary",
                    "Read the compatibility fixture",
                    "--acceptance",
                    "Return the fixture result",
                    "--command-id",
                    "display-name-old-worker",
                ],
                None,
            )
            .await;
        }
        if worker_binary == binary && setting == "display_name = 'build-box'" {
            let own = successful_member(&fixture, binary, REVIEW_PANE, &show_args, None).await;
            let rows = own["result"]["contexts"][0]["result"]["member_overview"]["members"]
                .as_array()
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["member_id"], "reviewer");
            assert_eq!(rows[0]["seat"]["node_display_name"], "build-box");
            successful_member(&fixture, binary, PANE, CREATE, None).await;
            successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
            let reports = successful_member(&fixture, binary, PANE, READ, None).await;
            assert!(reports.to_string().contains(REPORT));
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();

    if let Some(old) = preceding {
        let (mut fixture, mut worker, herdr) = seated_fixture(&old, None, None).await;
        std::fs::write(
            fixture.directory.path().join("config/azami/worker.toml"),
            "[worker]\ndisplay_name = 'build-box'\n",
        )
        .unwrap();
        let operator = Client::new(
            &fixture.origin,
            4_000,
            Credential::Client(SecretString::from(OPERATOR)),
        )
        .unwrap();
        let previous = operator
            .read_picker_view(azami_client::ReadPickerViewRequest::default())
            .await
            .unwrap()
            .panes
            .into_iter()
            .find(|pane| pane.pane.pane_id == PANE)
            .unwrap();
        stop(&mut worker).await;
        (worker, _) = start_worker_after(&fixture, binary, &operator, Some(&previous)).await;
        let status = successful_member(&fixture, binary, PANE, &show_args, None).await;
        assert!(leader(&status).get("node_display_name").is_none());
        successful_member(&fixture, binary, PANE, CREATE, None).await;
        successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
        let reports = successful_member(&fixture, binary, PANE, READ, None).await;
        assert!(reports.to_string().contains(REPORT));
        stop(&mut worker).await;
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn pending_wait_renews_reader_twice_and_prints_one_result() {
    check_wait_reader_renewal(false).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn pending_wait_refuses_a_seat_changed_after_renewal() {
    check_wait_reader_renewal(true).await;
}

#[cfg(feature = "bundled-herdr")]
async fn check_wait_reader_renewal(change_seat: bool) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture_with_lifetime(Some(700)).await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &[
            "task",
            "write",
            "--team",
            TEAM,
            "task:matrix-task",
            "--kind",
            "progress",
        ],
        Some("Progress already seen by the waiter"),
    )
    .await;
    let existing = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "wait",
            "task:matrix-task",
            "--team",
            TEAM,
            "--progress",
            "--timeout",
            "3",
        ],
        None,
    )
    .await;
    let after = existing["result"]["next_cursor"].as_str().unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let wait = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("HERDR_PANE_ID", PANE)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args([
            "--lang",
            "en",
            "--json",
            "task",
            "wait",
            "task:matrix-task",
            "--team",
            TEAM,
            "--progress",
            "--after",
            after,
            "--timeout",
            "12",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut wait = std::pin::pin!(wait.wait_with_output());
    // Empty long polls reach two reader deadlines without a matched Report.
    tokio::select! {
        result = &mut wait => panic!("wait exited before two renewals: {:?}", result.unwrap()),
        () = trace.wait_for_calls_within(PREPARE_ENTRY, 3, Duration::from_secs(8)) => {}
    }
    if change_seat {
        use azami_application::{RunLifecycle, SeatingCommand};
        use azami_formation::{
            MemberId, RoleId, Run, RunId, SeatBinding, SeatingActor, SeatingChange,
        };

        let storage = Arc::new(
            azami_storage::Storage::connect(&fixture.database_url)
                .await
                .unwrap(),
        );
        let run_id = RunId(TEAM.into());
        let records = history(&storage).await;
        let events = records
            .into_iter()
            .map(|record| record.entry.event)
            .collect::<Vec<_>>();
        let run = Run::replay(&events).unwrap();
        let outgoing = MemberId("leader".into());
        let changes = [SeatingChange::Transfer {
            role: RoleId("lead".into()),
            binding: SeatBinding {
                window_id: None,
                pane_id: "successor-pane".into(),
                session_id: "successor-session".into(),
                ..run.seat_binding(&outgoing).unwrap().clone()
            },
            outgoing,
            successor: MemberId("second-leader".into()),
            tasks: Vec::new(),
        }];
        RunLifecycle::new(storage)
            .apply_seating_plan(
                &SeatingCommand {
                    run: &run_id,
                    command_id: "change-seat-at-renewal",
                    occurred_at: 2,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                },
                &run.seating_revision(&changes),
                &changes,
                |_| true,
            )
            .await
            .unwrap();
    } else {
        successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    }
    let output = timeout(Duration::from_secs(3), wait)
        .await
        .unwrap()
        .unwrap();
    if change_seat {
        assert!(
            matches!(output.status.code(), Some(2 | 6 | 15)),
            "{output:?}"
        );
        assert!(output.stdout.is_empty(), "{output:?}");
        let denial: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert!(
            matches!(
                denial["code"].as_str(),
                Some(
                    "member_selection_no_match"
                        | "team_actor_required"
                        | "client_member_credential_rejected"
                )
            ),
            "{denial}"
        );
        assert_eq!(denial["next_cursor"].as_str(), Some(after));
        assert!(
            denial["next_commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|command| {
                    command.as_str().is_some_and(|command| {
                        command.starts_with("azami task wait ") && command.contains("--after=")
                    })
                }),
            "{denial}"
        );
    } else {
        assert!(output.status.success(), "{output:?}");
        let result = String::from_utf8(output.stdout).unwrap();
        assert_eq!(result.matches(REPORT).count(), 1);
        let result: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(result["result"]["report_id"], "report:matrix-report");
        assert_eq!(result["result"]["body"], REPORT);
        assert_eq!(result["result"]["observed_progress"], serde_json::json!([]));
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn prepared_wait_reader_denies_body_after_team_ends() {
    use azami_client::formation_entry::{
        ReadWaitReportBatch, WaitReportVisit, wait_report_visit_result::Outcome,
    };

    let binary = Path::new(CURRENT);
    let (fixture, mut worker, herdr) = credential_fixture().await;
    const TASK: &str = "task:matrix-task";
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", TASK, "--team", TEAM],
        None,
    )
    .await;

    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap();
    let client = Client::new(
        &fixture.origin,
        4_000,
        Credential::Worker(credential.secret),
    )
    .unwrap();
    let tasks = vec![TASK.into()];
    let intent = Intent::TaskWait { tasks: &tasks };
    let reader = client
        .prepare_formation_entry(PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: TEAM.into(),
            pane_id: PANE.into(),
            session_id: SESSION.into(),
            payload_digest: intent.payload_digest().to_vec(),
            target_ids: tasks,
            ..Default::default()
        })
        .await
        .unwrap()
        .unwrap()
        .start_report_reader(None, None)
        .await
        .unwrap();
    let azami_client::formation_entry::ReportWaitStart::Reader(reader, None) = reader else {
        panic!("explicit wait did not open a reader");
    };
    let batch = reader
        .read_wait(
            ReadWaitReportBatch {
                team_id: TEAM.into(),
                visits: vec![WaitReportVisit {
                    task_id: TASK.into(),
                    ..Default::default()
                }],
                ..Default::default()
            }
            .into(),
            tokio::time::Instant::now() + Duration::from_secs(4),
        )
        .await
        .unwrap();
    let azami_client::formation_entry::execute_formation_entry_response::Result::WaitBatch(batch) =
        batch
    else {
        panic!("expected a wait batch");
    };
    let Some(Outcome::Page(page)) = &batch.visits[0].outcome else {
        panic!("expected the committed Report metadata");
    };
    assert_eq!(page.reports[0].report_id, "report:matrix-report");
    assert_eq!(page.reports[0].body, None);

    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "team",
            "close",
            TEAM,
            "--command-id",
            "end-before-wait-body",
        ],
        None,
    )
    .await;
    let error = reader
        .read(azami_client::ListAssignmentReportsRequest {
            run_id: TEAM.into(),
            assignment_id: TASK.into(),
            page_size: 1,
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "run_actor_required");
    assert_eq!(error.exit_code(), 6);
    stop(&mut worker).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn pending_result_wait_survives_worker_observation_gap_and_server_replacement() {
    check_wait_replacement(false).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn pending_open_wait_survives_worker_observation_gap_and_server_replacement() {
    check_wait_replacement(true).await;
}

#[cfg(feature = "bundled-herdr")]
async fn check_wait_replacement(all_open: bool) {
    use tokio::time::{Instant, timeout_at};

    const WAIT_SECONDS: u64 = 15;
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let cursor = if all_open {
        let mut progress = WRITE.to_vec();
        progress[6] = "progress";
        *progress.last_mut().unwrap() = "before-replacement";
        successful_member(
            &fixture,
            binary,
            REVIEW_PANE,
            &progress,
            Some("Already seen"),
        )
        .await;
        let reply = successful_member(
            &fixture,
            binary,
            PANE,
            &["task", "wait", "--team", TEAM, "--progress"],
            None,
        )
        .await;
        Some(
            reply["result"]["next_cursor"]
                .as_str()
                .filter(|cursor| !cursor.is_empty())
                .expect("all-open wait returned a continuation cursor")
                .to_owned(),
        )
    } else {
        None
    };
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let mut args = vec!["--json", "task", "wait"];
    if !all_open {
        args.push("task:matrix-task");
    }
    let wait_seconds = WAIT_SECONDS.to_string();
    args.extend(["--team", TEAM, "--timeout", &wait_seconds]);
    if let Some(cursor) = &cursor {
        args.extend(["--progress", "--after", cursor]);
    }
    let (opening, release_opening) = trace.pause_execute();
    let deadline = Instant::now() + Duration::from_secs(WAIT_SECONDS);
    let stage_deadline = |seconds| deadline.min(Instant::now() + Duration::from_secs(seconds));
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.member_runtime = Some(local.path().into());
    let _local_worker = fixture.publish_local_terminal();
    let wait = fixture
        .member_command(binary, PANE)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut wait = std::pin::pin!(wait.wait_with_output());
    timeout_at(stage_deadline(5), opening)
        .await
        .expect("wait did not open its Report Reader")
        .expect("proxy dropped the Report Reader opening");
    let (reading, mut release_reading) = trace.pause_execute();
    release_opening.send(()).unwrap();
    timeout_at(stage_deadline(5), reading)
        .await
        .expect("wait did not use its cached Report Reader")
        .expect("proxy dropped the first cached read");
    if all_open {
        // Keep the issued Reader in the same Server, but replace its Worker
        // generation before the first continuation reaches the Server.
        let previous = timeout_at(deadline, fixture_seating_view(&fixture))
            .await
            .expect("timed out reading the coordinator binding before Worker shutdown")
            .unwrap()
            .panes
            .into_iter()
            .find(|pane| {
                pane.pane.pane_id == PANE
                    && pane.pane.session.session_id == SESSION
                    && pane.binding_revision.is_some()
            })
            .expect("coordinator has a current binding before Worker shutdown");
        timeout_at(deadline, stop(&mut worker))
            .await
            .expect("timed out stopping the original Worker");
        (worker, _) = timeout_at(
            deadline,
            start_worker_after(&fixture, binary, &operator, Some(&previous)),
        )
        .await
        .expect("timed out waiting for the replacement Worker on the original Server");
        trace.take();
        let (continued, release_continued) = trace.pause_execute();
        release_reading.send(()).unwrap();
        timeout_at(stage_deadline(10), continued)
            .await
            .expect("cached Report Reader did not continue after the Worker reconnected")
            .expect("proxy dropped the read after the Worker reconnected");
        assert_eq!(trace.take(), [EXECUTE_ENTRY]);
        release_reading = release_continued;
    }
    timeout_at(deadline, stop(&mut worker))
        .await
        .expect("timed out stopping the Worker for the observation gap");
    let (gap, release_gap) = trace.pause_execute();
    release_reading.send(()).unwrap();
    timeout_at(stage_deadline(10), gap)
        .await
        .expect("cached Report Reader did not continue during the observation gap")
        .expect("proxy dropped the read during the observation gap");

    // Arm the Prepare before releasing the held read. Requests may reach the
    // inherited listener while the current Server is draining.
    let (prepare, release_prepare) = trace.pause_request(PREPARE_ENTRY);
    release_gap.send(()).unwrap();
    let replace = async {
        timeout_at(deadline, stop(&mut fixture.server))
            .await
            .expect("timed out stopping the original Server");
        fixture.server = timeout_at(
            deadline,
            Fixture::spawn(
                fixture.directory.path(),
                binary,
                false,
                fixture.health,
                fixture.listeners.as_ref(),
            ),
        )
        .await
        .expect("timed out waiting for the replacement Server to become ready");
        timeout_at(stage_deadline(5), prepare)
            .await
            .expect("wait did not send another Prepare across Server replacement")
            .expect("proxy dropped the Prepare across Server replacement");
        release_prepare.send(()).unwrap();
    };
    tokio::select! {
        result = &mut wait => panic!("task wait exited before Prepare across Server replacement: {:?}", result.unwrap()),
        () = replace => {}
    }
    let (mut worker, _) = timeout_at(deadline, start_worker(&fixture, binary, &operator))
        .await
        .expect("timed out waiting for the replacement Worker to publish");
    timeout_at(
        deadline,
        successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)),
    )
    .await
    .expect("timed out publishing the Result after Server replacement");
    let result = timeout_at(stage_deadline(10), wait)
        .await
        .expect("task wait did not return the Result after the replacement Worker published")
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["result"]["report_id"], "report:matrix-report");
    assert_eq!(report["result"]["body"], REPORT);

    trace.take();
    let (status, denial) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "task",
                "wait",
                "task:unavailable-to-the-member",
                "--team",
                TEAM,
                "--timeout",
                "3",
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(6), "{denial}");
    assert_eq!(denial["failed_task_id"], "task:unavailable-to-the-member");
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY, EXECUTE_ENTRY]);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn pending_open_wait_refuses_a_closed_team_without_repreparing() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let (initial, release_initial) = trace.pause_execute();
    let (status, failure) = {
        let args = ["task", "wait", "--team", TEAM, "--timeout", "8"];
        let wait = fixture.invoke_from(binary, PANE, &args, None, false);
        let mut wait = std::pin::pin!(wait);
        tokio::select! {
            result = &mut wait => panic!("wait exited before opening its Reader: {result:?}"),
            reached = initial => reached.unwrap(),
        }
        let (held, release_held) = trace.pause_execute();
        release_initial.send(()).unwrap();
        tokio::select! {
            result = &mut wait => panic!("wait exited before the held read: {result:?}"),
            reached = held => reached.unwrap(),
        }
        successful_member(
            &fixture,
            binary,
            PANE,
            &[
                "team",
                "close",
                TEAM,
                "--command-id",
                "end-before-held-open-wait",
            ],
            None,
        )
        .await;
        trace.take();
        release_held.send(()).unwrap();
        timeout(Duration::from_secs(3), &mut wait).await.unwrap()
    };
    assert_eq!(status.code(), Some(6), "{failure}");
    assert_eq!(failure["code"], "team_actor_required");
    assert_eq!(failure["retry_safe"], false);
    assert!(
        trace.take().is_empty(),
        "authorization failure triggered another RPC"
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_follows_reports_and_preserves_continuation() {
    check_open_task_wait(None).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_explains_when_home_prevents_saving() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, None, None).await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;

    let root = fixture.directory.path();
    std::fs::set_permissions(root.join("home"), std::fs::Permissions::from_mode(0o777)).unwrap();
    let wait = ["task", "wait", "--team", TEAM, "--timeout", "1"];
    let output = seated_json_command(&fixture, PANE, &wait)
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"]["report_id"], "report:matrix-report");
    let cursor = report["result"]["next_cursor"].as_str().unwrap();
    let notice = std::str::from_utf8(&output.stderr).unwrap();
    assert_eq!(notice.lines().count(), 1, "{notice}");
    assert!(notice.contains("Could not save the Report position"));
    assert!(notice.contains("--after") && notice.contains("XDG_STATE_HOME"));
    assert!(!root.join("home/.local/state/azami/open-task-wait").exists());

    let output = fixture_command(root, binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("HERDR_PANE_ID", PANE)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args(["--lang", "ja"])
        .args(wait)
        .stdin(Stdio::null())
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        std::str::from_utf8(&output.stdout)
            .unwrap()
            .contains("--after")
    );
    let notice = std::str::from_utf8(&output.stderr).unwrap();
    assert_eq!(notice.lines().count(), 1, "{notice}");
    assert!(notice.contains("報告の位置を保存できませんでした"));
    assert!(notice.contains("--after") && notice.contains("XDG_STATE_HOME"));

    let resumed = seated_json_command(&fixture, PANE, &wait)
        .args(["--after", cursor])
        .output()
        .await
        .unwrap();
    assert_eq!(resumed.status.code(), Some(7));
    let diagnostic: serde_json::Value = serde_json::from_slice(&resumed.stderr).unwrap();
    assert_eq!(diagnostic["next_cursor"], cursor);

    let state = root.canonicalize().unwrap().join("alternate-state");
    let output = seated_json_command(&fixture, PANE, &wait)
        .env("XDG_STATE_HOME", &state)
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(
        std::fs::read_dir(state.join("azami/open-task-wait"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            .count(),
        1
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_open_task_wait_follows_reports_and_preserves_continuation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    check_open_task_wait(Some(&url)).await;
}

fn wait_checkpoint_files(fixture: &Fixture) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(
        fixture
            .directory
            .path()
            .join("home/.local/state/azami/open-task-wait"),
    )
    .unwrap()
    .map(|entry| entry.unwrap().path())
    .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
    .collect()
}

async fn check_open_task_wait(database: Option<&str>) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let wait = ["task", "wait", "--team", TEAM, "--timeout", "1"];

    let (status, empty) = fixture.invoke_from(binary, PANE, &wait, None, false).await;
    assert_eq!(status.code(), Some(7), "{empty}");
    assert!(
        empty["message"]
            .as_str()
            .unwrap()
            .contains("no readable open Tasks")
    );
    assert_eq!(
        empty["next_commands"][1],
        "azami --json task list --team='run:entry-compat'"
    );

    let (status, refused) = fixture
        .invoke_from(binary, REVIEW_PANE, &wait, None, false)
        .await;
    assert_eq!(status.code(), Some(6), "{refused}");
    assert_eq!(refused["code"], "team_actor_required");
    assert_eq!(refused["next_commands"][0], "azami task wait --help");

    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let (initial, release_initial) = trace.pause_execute();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    let (status, first) = {
        let pending = fixture.invoke_from(
            binary,
            PANE,
            &["task", "wait", "--team", TEAM, "--timeout", "8"],
            None,
            false,
        );
        let mut pending = std::pin::pin!(pending);
        tokio::select! {
            result = &mut pending => panic!("open wait returned before its first read: {result:?}"),
            arrived = tokio::time::timeout_at(deadline, initial) => {
                arrived.expect("open wait did not reach the initial read").unwrap();
            }
        }
        let (held, release_held) = trace.pause_execute();
        release_initial.send(()).unwrap();
        tokio::select! {
            result = &mut pending => panic!("open wait returned before its held read: {result:?}"),
            arrived = tokio::time::timeout_at(deadline, held) => {
                arrived.expect("open wait did not reach the held read").unwrap();
            }
        }
        // The first snapshot was empty and the held read has not subscribed yet.
        tokio::time::timeout_at(deadline, async {
            successful_member(&fixture, binary, PANE, CREATE, None).await;
            let mut progress = WRITE.to_vec();
            progress[6] = "progress";
            progress[8] = "matrix-progress";
            successful_member(
                &fixture,
                binary,
                REVIEW_PANE,
                &progress,
                Some("Review started."),
            )
            .await;
            successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
        })
        .await
        .expect("Task and Reports did not commit while the read was held");
        trace.take();
        release_held.send(()).unwrap();
        tokio::time::timeout_at(deadline, pending)
            .await
            .expect("the held read did not return the committed Result")
    };
    assert!(
        trace.take().is_empty(),
        "the held read needed another request"
    );
    assert!(status.success(), "{first}");
    let first = &first["result"];
    assert_eq!(first["body"], REPORT);
    assert!(first.get("unconfirmed_task_ids").is_none());
    assert_eq!(
        first["next_commands"][0],
        "azami task close 'task:matrix-task' --team='run:entry-compat'"
    );
    let latest = successful_member(&fixture, binary, REVIEW_PANE, &["task", "read"], None).await;
    let reports = latest["result"]["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0]["report_id"], "report:matrix-report");
    let latest_explicit = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "read", "task:matrix-task", "--team", TEAM],
        None,
    )
    .await;
    assert_eq!(
        latest_explicit["result"]["reports"],
        latest["result"]["reports"]
    );
    let history = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["task", "read", "--history"],
        None,
    )
    .await;
    let reports = history["result"]["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["report_id"], "report:matrix-progress");
    assert_eq!(reports[1]["report_id"], "report:matrix-report");

    let cursor = first["next_cursor"].as_str().unwrap();
    let resume = [
        "task",
        "wait",
        "--team",
        TEAM,
        "--timeout",
        "1",
        "--after",
        cursor,
    ];
    let (status, exhausted) = fixture
        .invoke_from(binary, PANE, &resume, None, false)
        .await;
    assert_eq!(status.code(), Some(7), "{exhausted}");
    assert!(
        exhausted["message"]
            .as_str()
            .unwrap()
            .contains("found open Tasks")
    );
    assert_eq!(exhausted["next_cursor"], cursor);
    assert!(
        exhausted["next_commands"][0]
            .as_str()
            .unwrap()
            .contains(cursor)
    );

    for index in 0..15 {
        let id = format!("no-report-{index}");
        let mut create = CREATE.to_vec();
        *create.last_mut().unwrap() = &id;
        successful_member(&fixture, binary, PANE, &create, None).await;
    }
    let (status, ambiguity) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["task", "read", "--team", TEAM],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2), "{ambiguity}");
    assert_eq!(ambiguity["code"], "task_selection_ambiguous");
    let candidates = ambiguity["message"].as_str().unwrap();
    assert!(candidates.contains("task:matrix-task") && candidates.contains("task:no-report-0"));
    assert!(!candidates.contains("task:no-report-9"));
    let mut create = CREATE.to_vec();
    *create.last_mut().unwrap() = "other-task";
    successful_member(&fixture, binary, PANE, &create, None).await;
    let mut report = WRITE.to_vec();
    report[4] = "task:other-task";
    *report.last_mut().unwrap() = "other-report";
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &report,
        Some("Review found a failure."),
    )
    .await;
    trace.take();
    let next = successful_member(&fixture, binary, PANE, &resume, None).await;
    assert_eq!(next["result"]["report_id"], "report:other-report");
    assert_eq!(next["result"]["body"], "Review found a failure.");
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);

    // This result is already read using an explicit cursor but remains unread
    // by the local continuation. A failed stdout must not consume it.
    let failed_output = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("HERDR_PANE_ID", PANE)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args(["--json"])
        .args(wait)
        .stdin(Stdio::null())
        .stdout(Stdio::from(std::fs::File::open("/dev/null").unwrap()))
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
        .wait_with_output()
        .await
        .unwrap();
    assert_eq!(failed_output.status.code(), Some(74));
    let failure: serde_json::Value = serde_json::from_slice(&failed_output.stderr).unwrap();
    assert_eq!(failure["code"], "output_failed");
    let [results_position]: [std::path::PathBuf; 1] =
        wait_checkpoint_files(&fixture).try_into().unwrap();
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .open(results_position.with_extension("lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let output = seated_json_command(&fixture, PANE, &wait)
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let notice = std::str::from_utf8(&output.stderr).unwrap();
    assert_eq!(notice.lines().count(), 1, "{notice}");
    assert!(notice.contains("Could not save the Report position"));
    let unsaved: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(unsaved["result"]["report_id"], "report:other-report");
    assert!(
        unsaved["result"]["next_commands"][1]
            .as_str()
            .unwrap()
            .contains("--after")
    );
    drop(lock);

    let remembered = successful_member(&fixture, binary, PANE, &wait, None).await;
    assert_eq!(remembered["result"]["report_id"], "report:other-report");
    assert!(
        remembered["result"]["next_commands"][1]
            .as_str()
            .unwrap()
            .contains("--after")
    );

    let (status, exhausted) = fixture.invoke_from(binary, PANE, &wait, None, false).await;
    assert_eq!(status.code(), Some(7), "{exhausted}");
    let mut progress = wait.to_vec();
    progress.push("-p");
    let other_filter = successful_member(&fixture, binary, PANE, &progress, None).await;
    assert_eq!(
        other_filter["result"]["report_id"],
        "report:matrix-progress"
    );
    let progress_position = wait_checkpoint_files(&fixture)
        .into_iter()
        .find(|path| path != &results_position)
        .unwrap();
    std::fs::copy(&results_position, progress_position).unwrap();
    let repeated = successful_member(&fixture, binary, PANE, &progress, None).await;
    assert_eq!(repeated["result"]["report_id"], "report:matrix-progress");
    let mut replay = wait.to_vec();
    replay.push("--after=0");
    let first_again = successful_member(&fixture, binary, PANE, &replay, None).await;
    assert_eq!(first_again["result"]["report_id"], "report:matrix-report");
    let explicit = [
        "task",
        "wait",
        "task:matrix-task",
        "--team",
        TEAM,
        "--timeout",
        "1",
        "--progress",
        "--after",
        "0",
    ];
    let replayed = successful_member(&fixture, binary, PANE, &explicit, None).await;
    assert_eq!(replayed["result"]["report_id"], "report:matrix-progress");
    let mut resume_explicit = explicit;
    *resume_explicit.last_mut().unwrap() = replayed["result"]["next_cursor"].as_str().unwrap();
    let resumed = successful_member(&fixture, binary, PANE, &resume_explicit, None).await;
    assert_eq!(resumed["result"]["report_id"], "report:matrix-report");
    let (status, exhausted) = fixture.invoke_from(binary, PANE, &wait, None, false).await;
    assert_eq!(status.code(), Some(7), "{exhausted}");

    let (status, wrong_mode) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "task",
                "wait",
                "task:matrix-task",
                "--team",
                TEAM,
                "--after",
                cursor,
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2), "{wrong_mode}");
    assert!(
        wrong_mode["message"]
            .as_str()
            .unwrap()
            .contains("wait mode")
    );
    // Same numeric position with different history must not skip any Report.
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&results_position).unwrap()).unwrap();
    assert_eq!(value["sequence"], remembered["result"]["sequence"]);
    value["history_proof"] = serde_json::to_value([0u8; 32]).unwrap();
    std::fs::write(results_position, serde_json::to_vec(&value).unwrap()).unwrap();
    let repeated = successful_member(&fixture, binary, PANE, &wait, None).await;
    assert_eq!(repeated["result"]["report_id"], "report:matrix-report");
    successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", "task:matrix-task", "--team", TEAM],
        None,
    )
    .await;
    let remaining = successful_member(&fixture, binary, PANE, &wait, None).await;
    assert_eq!(remaining["result"]["report_id"], "report:other-report");

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn successful_member(
    fixture: &Fixture,
    cli: &Path,
    pane: &str,
    command: &[&str],
    body: Option<&str>,
) -> serde_json::Value {
    let (status, json) = fixture.invoke_from(cli, pane, command, body, false).await;
    assert!(status.success(), "{command:?}: {status}: {json}");
    json
}

async fn history(storage: &azami_storage::Storage) -> Vec<azami_storage::LedgerEvent> {
    storage
        .read_run_events(&azami_formation::RunId(TEAM.into()))
        .await
        .unwrap()
}

async fn history_after(
    storage: &azami_storage::Storage,
    milestone: &str,
    reached: impl Fn(&[azami_storage::LedgerEvent]) -> bool,
) -> Vec<azami_storage::LedgerEvent> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    tokio::time::timeout_at(deadline, async {
        loop {
            let events = history(storage).await;
            if reached(&events) {
                return events;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {milestone} before comparing Ledger Events"))
}

#[cfg(feature = "bundled-herdr")]
fn assert_no_formation_notices(events: &[azami_storage::LedgerEvent]) {
    let recipients: Vec<_> = events
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            azami_formation::RunTransition::RegisterMessageNotice {
                member, delivery, ..
            } if delivery.0.starts_with("delivery:message:formation-notice:") => Some(member),
            _ => None,
        })
        .collect();
    assert!(
        recipients.is_empty(),
        "Direct CLI add queued notices for {recipients:?}"
    );
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_writes_never_send_a_direct_rpc_after_unimplemented_prepare() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let task_writes = async || {
        use azami_formation::RunTransition;
        history(&storage)
            .await
            .into_iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::IssueTask { .. } | RunTransition::RecordReport { .. }
                )
            })
            .collect::<Vec<_>>()
    };
    let before = task_writes().await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    for (pane, arguments, input) in [(PANE, CREATE, None), (REVIEW_PANE, WRITE, Some(REPORT))] {
        trace.refuse(
            PREPARE_ENTRY,
            Refusal {
                status: 501,
                message: "fixture Prepare unavailable",
            },
            false,
        );
        let (status, diagnostic) = fixture
            .invoke_from(binary, pane, arguments, input, false)
            .await;
        assert_eq!(status.code(), Some(13), "{diagnostic}");
        assert_eq!(diagnostic["code"], "client_protocol_incompatible");
        assert_eq!(trace.take(), [PREPARE_ENTRY]);
    }
    assert_eq!(task_writes().await, before);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_wait_never_opens_a_standalone_reader_after_unimplemented_prepare() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    for args in [
        &[
            "task",
            "wait",
            "task:matrix-task",
            "--team",
            TEAM,
            "--timeout",
            "2",
        ][..],
        &["task", "wait", "--team", TEAM, "--timeout", "2"],
    ] {
        trace.refuse(
            PREPARE_ENTRY,
            Refusal {
                status: 501,
                message: "fixture Prepare unavailable",
            },
            false,
        );
        let (status, report) = fixture.invoke_from(binary, PANE, args, None, false).await;
        assert_eq!(status.code(), Some(13), "{report}");
        assert_eq!(report["code"], "client_protocol_incompatible", "{report}");
        assert_eq!(trace.take(), [PREPARE_ENTRY]);
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_wait_preserves_deadline_exceeded_returned_by_a_preparation_rpc() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    for (route, expected) in [
        (PREPARE_ENTRY, &[PREPARE_ENTRY][..]),
        (EXECUTE_ENTRY, &[PREPARE_ENTRY, EXECUTE_ENTRY][..]),
    ] {
        trace.refuse(
            route,
            Refusal {
                status: 504,
                message: "fixture remote deadline exceeded",
            },
            false,
        );
        let (status, report) = fixture
            .invoke_from(
                binary,
                PANE,
                &[
                    "task",
                    "wait",
                    "task:matrix-task",
                    "--team",
                    TEAM,
                    "--timeout",
                    "2",
                ],
                None,
                false,
            )
            .await;
        assert_eq!(status.code(), Some(7), "{report}");
        assert_eq!(
            report["code"], "client_deadline_exceeded",
            "{route}: {report}"
        );
        assert!(!report["retry_safe"].as_bool().unwrap());
        assert_eq!(trace.take(), expected);
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn explicit_task_wait_timeout_keeps_task_list_options() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;

    let output = fixture
        .member_command(binary, PANE)
        .args([
            "--lang",
            "en",
            "task",
            "wait",
            "task:matrix-task",
            "--timeout",
            "1",
        ])
        .output()
        .await
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(7), "{stderr}");
    assert!(
        stderr
            .lines()
            .any(|line| line.trim() == "azami task list"
                || line.trim().ends_with(": azami task list")),
        "{stderr}"
    );

    let (status, report) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "task",
                "wait",
                "task:matrix-task",
                "--team",
                TEAM,
                "--timeout",
                "1",
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(7), "{report}");
    assert_eq!(report["code"], "task_wait_timeout", "{report}");
    assert_eq!(
        report["next_commands"][1],
        format!("azami --json task list --team='{TEAM}'"),
        "{report}"
    );

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_timeout_before_first_snapshot_keeps_scope_unknown() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let (arrived, release) = trace.pause_execute();
    let wait = fixture.invoke_from(
        binary,
        PANE,
        &["task", "wait", "--team", TEAM, "--timeout", "1"],
        None,
        false,
    );
    let mut wait = Box::pin(wait);
    tokio::select! {
        result = &mut wait => panic!("wait returned before Execute: {result:?}"),
        result = arrived => result.unwrap(),
    }
    let (status, diagnostic) = timeout(Duration::from_secs(3), &mut wait).await.unwrap();
    drop(wait);
    assert_eq!(status.code(), Some(7), "{diagnostic}");
    assert_eq!(diagnostic["code"], "task_wait_timeout");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("before the open Tasks could be checked")
    );
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    let _ = release.send(());
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_rechecks_scope_after_candidate_selection() {
    for change in ["close", "cancel", "transfer", "assignee"] {
        check_open_wait_body_race(change).await;
    }
}

#[cfg(feature = "bundled-herdr")]
async fn check_open_wait_body_race(change: &'static str) {
    use azami_application::{RunLifecycle, RunPrincipal, SeatingCommand};
    use azami_formation::{MemberId, RoleId, Run, RunId, SeatingActor, SeatingChange};
    use azami_storage::{LedgerError, MemberEntryQuery, MemberReadScope, Storage};
    use secrecy::ExposeSecret as _;
    use sha2::{Digest as _, Sha256};
    use std::sync::atomic::{AtomicBool, Ordering};

    let binary = Path::new(CURRENT);
    let database = tempfile::tempdir().unwrap();
    let path = database.path().join("wait-race.sqlite");
    azami_storage::test_fixtures::create_concurrent_sqlite_fixture(&path)
        .await
        .unwrap();
    let url = format!("sqlite://{}", path.display());
    // Exercise the Task wait race without including startup migrations.
    Storage::open_ledger(&url, azami_storage::MigrationMode::Explicit)
        .await
        .expect("fixture Ledger migration");
    let (fixture, mut worker, herdr) = seated_fixture(binary, Some(&url), None).await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let storage = Arc::new(Storage::connect(&fixture.database_url).await.unwrap());
    let team = RunId(TEAM.into());
    let events = history(&storage)
        .await
        .into_iter()
        .map(|record| record.entry.event)
        .collect::<Vec<_>>();
    let run = Run::replay(&events).unwrap();
    let member = MemberId("leader".into());
    let binding = run.seat_binding(&member).unwrap().clone();
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap();
    let digest: [u8; 32] = Sha256::digest(credential.secret.expose_secret()).into();
    let origin = fixture.origin.clone();
    let worker_identity = (origin.as_str(), &digest);
    let placement = storage
        .with_member_entry(
            MemberEntryQuery {
                binding: &binding,
                team: Some(&team),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            worker_identity,
            |mut placements| Ok(placements.pop().unwrap()),
        )
        .await
        .unwrap();
    let principal = RunPrincipal {
        placement_event: None,
        run: team.clone(),
        member: member.clone(),
        role: placement.seat.role.clone(),
        binding: binding.clone(),
    };
    let writer = RunLifecycle::new(Arc::clone(&storage));
    let lifecycle = RunLifecycle::new(storage);
    let before_body = AtomicBool::new(true);
    let (request_write, write_requested) = tokio::sync::oneshot::channel();
    let request_write = Mutex::new(Some(request_write));
    let (written, write_finished) = std::sync::mpsc::channel();
    let write_finished = Mutex::new(write_finished);
    let scope = MemberReadScope {
        credential: worker_identity,
        placement: &placement,
        binding: &binding,
        confirm_live: &|| {
            if before_body.swap(false, Ordering::SeqCst) {
                request_write
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .send(())
                    .unwrap();
                tokio::task::block_in_place(|| {
                    write_finished
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(8))
                        .map_err(|_| LedgerError::Read)
                })?;
            }
            Ok(())
        },
        proof_access: None,
    };
    // The writer runs independently while the first authorized snapshot is paused.
    let writer_team = team.clone();
    let successor_binding = azami_formation::SeatBinding {
        window_id: None,
        pane_id: SUCCESSOR_PANE.into(),
        session_id: r#"["fixture","codex","successor-session"]"#.into(),
        ..binding.clone()
    };
    let write = tokio::spawn(async move {
        write_requested.await.unwrap();
        if matches!(change, "transfer" | "assignee") {
            let assignee = change == "assignee";
            let changes = [SeatingChange::Transfer {
                role: RoleId(if assignee { "review" } else { "lead" }.into()),
                binding: successor_binding,
                outgoing: if assignee {
                    MemberId("reviewer".into())
                } else {
                    member
                },
                successor: MemberId("successor".into()),
                tasks: if assignee {
                    vec![azami_formation::TaskId("task:matrix-task".into())]
                } else {
                    Vec::new()
                },
            }];
            writer
                .apply_seating_plan(
                    &SeatingCommand {
                        run: &writer_team,
                        command_id: "replace-coordinator-during-open-wait",
                        occurred_at: 2,
                        actor: &SeatingActor::Operator {
                            operator_id: "operator".into(),
                        },
                    },
                    &run.seating_revision(&changes),
                    &changes,
                    |_| true,
                )
                .await
                .unwrap();
        } else {
            let mut args = vec!["task", change, "task:matrix-task", "--team", TEAM];
            if change == "cancel" {
                args.extend([
                    "--reason",
                    "Candidate cancelled",
                    "--command-id",
                    "cancel-candidate",
                ]);
            }
            successful_member(&fixture, binary, PANE, &args, None).await;
        }
        written.send(()).unwrap();
        fixture
    });
    let result = lifecycle
        .read_open_task_wait(&principal, &team, 0, false, None, scope)
        .await;
    let mut fixture = write.await.unwrap();
    if change == "transfer" {
        assert!(
            matches!(
                result,
                Err(azami_application::ReadRunError::Load(
                    azami_application::LoadRunError::Ledger(LedgerError::SeatBindingChanged)
                ))
            ),
            "the displaced actor was not rejected as a changed binding"
        );
        let next = successful_member(
            &fixture,
            binary,
            SUCCESSOR_PANE,
            &["task", "wait", "--team", TEAM],
            None,
        )
        .await;
        assert_eq!(next["result"]["body"], REPORT);
    } else if change == "assignee" {
        assert_eq!(
            result.unwrap().matched.unwrap().1.body.as_deref(),
            Some(REPORT)
        );
    } else {
        let snapshot = result.unwrap();
        assert!(!snapshot.has_open_tasks);
        assert!(
            snapshot.matched.is_none(),
            "a closed or canceled Task returned a Report"
        );
        if change == "cancel" {
            let tasks = successful_member(
                &fixture,
                binary,
                REVIEW_PANE,
                &["task", "list", "--team", TEAM, "--all"],
                None,
            )
            .await;
            assert!(tasks.to_string().contains("Candidate cancelled"), "{tasks}");
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_recovers_a_report_committed_without_a_wake() {
    use azami_application::{RunCommand, RunLifecycle, RunPrincipal};
    use azami_formation::{MemberId, ReportId, ReportKind, RoleId, Run, RunId, TaskId};

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let events = history(&storage)
        .await
        .into_iter()
        .map(|record| record.entry.event)
        .collect::<Vec<_>>();
    let run = Run::replay(&events).unwrap();
    let team = RunId(TEAM.into());
    let member = MemberId("reviewer".into());
    let principal = RunPrincipal {
        placement_event: None,
        run: team.clone(),
        role: RoleId("review".into()),
        binding: run.seat_binding(&member).unwrap().clone(),
        member,
    };

    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let wait = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("HERDR_PANE_ID", PANE)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args(["--json", "task", "wait", "--team", TEAM, "--timeout", "12"])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let mut wait = std::pin::pin!(wait);
    tokio::select! {
        result = &mut wait => panic!("wait returned before the hold: {result:?}"),
        () = trace.wait_for_calls_within(EXECUTE_ENTRY, 3, Duration::from_secs(8)) => {}
    }
    // Commit through Application, bypassing the responding Server's wake sender.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    RunLifecycle::new(storage)
        .report_with_notification(
            &RunCommand {
                run: &team,
                command_id: "report-without-wake",
                occurred_at: i64::try_from(now.as_millis()).unwrap(),
            },
            &principal,
            &TaskId("task:matrix-task".into()),
            ReportId("report:without-wake".into()),
            ReportKind::Result,
            REPORT,
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    let output = timeout(Duration::from_secs(8), wait)
        .await
        .unwrap()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"]["report_id"], "report:without-wake");
    assert_eq!(report["result"]["body"], REPORT);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_matches_with_the_reader_registry_full() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let observations = fixture_seating_view(&fixture).await.unwrap();
    stop(&mut worker).await;
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .append(true)
        .open(fixture.directory.path().join("server.toml"))
        .unwrap()
        .write_all(b"formation_entry_capacity = 1\n")
        .unwrap();
    fixture.restart(binary).await;
    let (mut worker, _) = start_worker_with_view(
        &fixture,
        binary,
        |_| true,
        async || {
            // Worker's observation ACK is the readiness signal. Opening another
            // seating preparation here would reserve the slot under test.
            Some(observations.clone())
        },
    )
    .await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;

    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap();
    let tasks = vec!["task:matrix-task".to_owned()];
    let intent = Intent::TaskWait { tasks: &tasks };
    let preparation = PrepareFormationEntryRequest {
        version: 1,
        route: i32::from(intent.route() as u8).into(),
        team_id: TEAM.into(),
        pane_id: PANE.into(),
        session_id: SESSION.into(),
        payload_digest: intent.payload_digest().to_vec(),
        target_ids: tasks,
        ..Default::default()
    };
    let prepare = || {
        Client::new(
            &fixture.origin,
            700,
            Credential::Worker(credential.secret.clone()),
        )
        .unwrap()
        .prepare_formation_entry(preparation.clone())
    };
    let reader = prepare()
        .await
        .unwrap()
        .unwrap()
        .start_report_reader(None, None)
        .await
        .unwrap();
    assert!(matches!(
        prepare()
            .await
            .unwrap()
            .unwrap()
            .start_report_reader(None, None)
            .await,
        Err(ClientError::Unavailable | ClientError::DeadlineExceeded)
    ));
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let report = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "wait", "--team", TEAM, "--timeout", "3"],
        None,
    )
    .await;
    assert_eq!(report["result"]["body"], REPORT);
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    assert!(matches!(
        reader,
        azami_client::formation_entry::ReportWaitStart::Reader(_, None)
    ));
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_reprepares_after_its_initial_unary_budget() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    std::fs::write(
        fixture.directory.path().join("config/azami/config.toml"),
        format!(
            "version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 600\n[plugins.herdr.worker]\nenabled = true\n",
            fixture.origin
        ),
    )
    .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let (arrived, release) = trace.pause_execute();
    let (status, report) = {
        let wait = fixture.invoke_from(
            binary,
            PANE,
            &["task", "wait", "--team", TEAM, "--timeout", "4"],
            None,
            false,
        );
        let mut wait = std::pin::pin!(wait);
        tokio::select! {
            result = &mut wait => panic!("wait returned before Execute: {result:?}"),
            result = arrived => result.unwrap(),
        }
        let result = wait.await;
        let _ = release.send(());
        result
    };
    assert!(status.success(), "{report}");
    assert_eq!(report["result"]["body"], REPORT);
    assert_eq!(
        trace.take(),
        [PREPARE_ENTRY, EXECUTE_ENTRY, PREPARE_ENTRY, EXECUTE_ENTRY]
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_interrupts_a_hold() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let child = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("HERDR_PANE_ID", PANE)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args(["--json", "task", "wait", "--team", TEAM, "--timeout", "20"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let pid = child.id().unwrap().to_string();
    trace.wait_for_calls(EXECUTE_ENTRY, 2).await;
    assert!(
        Command::new("/bin/kill")
            .args(["-INT", &pid])
            .status()
            .await
            .unwrap()
            .success()
    );
    let output = timeout(Duration::from_secs(3), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    assert!(output.stdout.is_empty());
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "task_wait_interrupted");
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn open_task_wait_keeps_large_and_expired_report_matches() {
    use azami_application::{RunCommand, RunLifecycle, RunPrincipal};
    use azami_formation::{MemberId, ReportId, ReportKind, RoleId, Run, RunId, TaskId};

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let team = RunId(TEAM.into());
    let member = MemberId("reviewer".into());
    let events = history(&storage)
        .await
        .into_iter()
        .map(|record| record.entry.event)
        .collect::<Vec<_>>();
    let run = Run::replay(&events).unwrap();
    RunLifecycle::new(storage)
        .report_with_notification(
            &RunCommand {
                run: &team,
                command_id: "expired-wait-body",
                occurred_at: 2,
            },
            &RunPrincipal {
                placement_event: None,
                run: team.clone(),
                role: RoleId("review".into()),
                binding: run.seat_binding(&member).unwrap().clone(),
                member,
            },
            &TaskId("task:matrix-task".into()),
            ReportId("report:expired-wait-body".into()),
            ReportKind::Result,
            REPORT,
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    let wait = ["task", "wait", "--team", TEAM, "--timeout", "3"];
    let expired = successful_member(&fixture, binary, PANE, &wait, None).await;
    assert_eq!(expired["result"]["report_id"], "report:expired-wait-body");
    assert!(expired["result"]["body"].is_null());
    assert!(expired["result"]["body_read_command"].is_null());
    let marker = expired["result"]["next_cursor"].as_str().unwrap();
    let body = "\\".repeat(40 * 1024);
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(&body)).await;
    let oversized = successful_member(&fixture, binary, PANE, &wait, None).await;
    assert_eq!(oversized["result"]["report_id"], "report:matrix-report");
    assert!(oversized["result"]["body"].is_null());
    assert!(
        oversized["result"]["body_read_command"]
            .as_str()
            .unwrap()
            .contains("azami task read 'task:matrix-task'")
    );
    assert_ne!(oversized["result"]["next_cursor"], marker);
    let (status, exhausted) = fixture
        .invoke_from(
            binary,
            PANE,
            &["task", "wait", "--team", TEAM, "--timeout", "1"],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(7), "{exhausted}");
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn sqlite_enrolled_window_moves_coordinator() {
    check_coordinator_recovery(None, false).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_enrolled_window_moves_coordinator() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    check_coordinator_recovery(Some(&url), false).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn sqlite_revoked_coordinator_node_can_be_replaced_and_team_closed() {
    check_coordinator_recovery(None, true).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_revoked_coordinator_node_can_be_replaced_and_team_closed() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_coordinator_recovery(Some(database.url()), true).await;
}

async fn check_coordinator_recovery(database: Option<&str>, revoke_source: bool) {
    use azami_formation::RunTransition;
    use azami_protocol::azami::v1::MoveCoordinatorRequest;

    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start_before_spawn(
        binary,
        false,
        database,
        !revoke_source,
        None,
        revoke_source,
        |_, _| {},
    )
    .await;
    let herdr = start_fake_herdr(&fixture.socket);
    let formation = "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n";
    let worker_credential = || {
        let target = azami_config::CredentialTarget::new(
            &fixture.origin,
            azami_config::CredentialScope::Worker,
        )
        .unwrap();
        let credential = azami_config::CredentialStore::new(
            Some(fixture.directory.path().join("data/azami/credentials")),
            azami_config::OsKeyring,
        )
        .resolve(&target)
        .unwrap()
        .unwrap()
        .secret;
        with_fixture_ca(
            &fixture,
            Client::new(&fixture.origin, 4_000, Credential::Worker(credential)).unwrap(),
        )
    };
    let worker_config = fixture.directory.path().join("config/azami/worker.toml");
    if revoke_source {
        std::fs::write(
            &worker_config,
            "[worker]\ndisplay_name = 'retired-workstation'\n",
        )
        .unwrap();
    }
    register_worker(&fixture).await;
    let old_client = worker_credential();
    let old_launch =
        azami_cli::enrolled_create_source((PANE, SESSION), &"coordinator-recovery-fixture")
            .unwrap();
    let (mut source, mut seats) = start_worker_with_view(
        &fixture,
        binary,
        |_| true,
        async || fixture_enrolled_view(&old_client, &old_launch).await,
    )
    .await;
    let panes = fixture_enrolled_view(&old_client, &old_launch)
        .await
        .unwrap()
        .panes;
    let coordinator = if revoke_source { "-leader" } else { "leader" };
    let source_seat = seats
        .iter_mut()
        .find(|seat| seat.role_id == "lead")
        .unwrap();
    source_seat.member_id = coordinator.into();
    let source_node = source_seat.target.node_id.clone();
    old_client
        .start_run(StartRunRequest {
            team_name: "entry-compat".into(),
            command_id: "entry-compat".into(),
            formation_toml: formation.into(),
            worker_create: old_launch.into(),
            initial_seats: seats,
            ..Default::default()
        })
        .await
        .unwrap();
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let sent = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["message", "write", "coordinator", "--team", TEAM],
        Some(MESSAGE_BODY),
    )
    .await;
    let message = sent["result"]["message_id"].as_str().unwrap();
    stop(&mut source).await;
    if revoke_source {
        std::fs::write(
            &worker_config,
            "[worker]\ndisplay_name = 'replacement-workstation'\n",
        )
        .unwrap();
    }
    register_worker(&fixture).await;
    std::fs::write(
        fixture.socket.with_file_name("fixture-leader-session"),
        "coordinator-new",
    )
    .unwrap();
    let destination_client = worker_credential();
    let destination_session =
        serde_json::json!(["fixture", "codex", "coordinator-new"]).to_string();
    let launch =
        azami_cli::enrolled_create_source((PANE, &destination_session), &"recovery-destination")
            .unwrap();
    let (mut destination, _) = start_worker_with_view(
        &fixture,
        binary,
        |view| view.node_id != source_node,
        async || fixture_enrolled_view(&destination_client, &launch).await,
    )
    .await;
    let command = ["member", "move", "--team", TEAM, "--", coordinator];
    let invoke = || fixture.invoke_from(binary, PANE, &command, None, false);
    let before = history(&storage).await;
    let (status, _) = fixture
        .invoke_from(
            binary,
            PANE,
            &["server", "member", "move", TEAM, "leader"],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(2));
    let (status, error) = invoke().await;
    assert_eq!(status.code(), Some(5), "{error}");
    assert_eq!(error["code"], "coordinator_recovery_ineligible");
    assert_eq!(history(&storage).await, before);

    let recovery = if revoke_source {
        let config = fixture.directory.path().join("server.toml");
        let config = config.to_str().unwrap();
        let (status, inventory) = fixture
            .invoke_from(
                binary,
                PANE,
                &["server", "--config", config, "node", "list"],
                None,
                false,
            )
            .await;
        assert!(status.success(), "{inventory}");
        let node = inventory["result"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["display_name"] == "retired-workstation")
            .unwrap();
        let node_id = node["id"].as_str().unwrap();
        assert_eq!(node_id, source_node);
        let [team] = node["coordinator_teams"].as_array().unwrap().as_slice() else {
            panic!("expected one coordinator seat: {node}");
        };
        assert_eq!(team["team_name"], "entry-compat");
        assert_eq!(team["member_id"], coordinator);
        assert_eq!(node["state"], "active");
        assert_eq!(inventory["next_commands"], serde_json::json!([]));
        // Close the local administrative connection without receiving its
        // response. The next list request is handled after the revocation.
        let stream =
            tokio::net::UnixStream::connect(fixture.directory.path().join("admin/enrollment.sock"))
                .await
                .unwrap();
        let mut stream = BufReader::new(stream);
        let mut identity = String::new();
        timeout(Duration::from_secs(5), stream.read_line(&mut identity))
            .await
            .unwrap()
            .unwrap();
        let identity: serde_json::Value = serde_json::from_str(&identity).unwrap();
        let request = serde_json::json!({
            "identity": identity,
            "request": azami_server::enrollment_admin::Request::RevokeWorker { node_id: node_id.into() },
        });
        stream
            .write_all(format!("{request}\n").as_bytes())
            .await
            .unwrap();
        drop(stream);
        let (status, after) = fixture
            .invoke_from(
                binary,
                PANE,
                &["server", "--config", config, "node", "list"],
                None,
                false,
            )
            .await;
        assert!(status.success(), "{after}");
        let revoked = after["result"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == node_id)
            .unwrap();
        assert_eq!(revoked["state"], "revoked_recovery_pending");
        assert_eq!(revoked["coordinator_teams"], node["coordinator_teams"]);
        assert!(
            old_client
                .connect_observing_worker(WorkerHandshake::default())
                .await
                .is_err()
        );
        assert_eq!(history(&storage).await, before);
        let [next] = after["next_commands"].as_array().unwrap().as_slice() else {
            panic!("expected one recovery command: {after}");
        };
        Some((
            next.as_str().unwrap().to_owned(),
            team["run_id"].as_str().unwrap().to_owned(),
        ))
    } else {
        let source = old_client
            .connect_observing_worker(WorkerHandshake {
                heartbeat_interval_ms: 500,
                ..Default::default()
            })
            .await
            .unwrap();
        let publish = async |sequence, panes| {
            assert_eq!(
                source
                    .report_observations(
                        sequence,
                        WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                            panes,
                            ..Default::default()
                        })),
                    )
                    .await
                    .unwrap(),
                azami_client::WorkerObservationOutcome::Accepted
            );
        };
        let source_panes: Vec<_> = panes
            .into_iter()
            .map(|row| row.pane.into_option().unwrap())
            .collect();
        publish(1, source_panes.clone()).await;
        let (status, error) = invoke().await;
        assert_eq!(status.code(), Some(5), "{error}");
        assert_eq!(error["code"], "coordinator_recovery_ineligible");
        assert_eq!(history(&storage).await, before);

        let mut hidden = source_panes.clone();
        hidden
            .iter_mut()
            .find(|pane| pane.pane_id == PANE)
            .unwrap()
            .session = None.into();
        publish(2, hidden).await;
        let (status, error) = invoke().await;
        assert_eq!(status.code(), Some(5), "{error}");
        assert_eq!(history(&storage).await, before);

        let mut relocated = source_panes.clone();
        relocated
            .iter_mut()
            .find(|pane| pane.pane_id == PANE)
            .unwrap()
            .pane_id = "source-other-pane".into();
        publish(3, relocated).await;
        let (status, error) = invoke().await;
        assert_eq!(status.code(), Some(5), "{error}");
        assert_eq!(history(&storage).await, before);

        let mut ended = source_panes;
        ended.retain(|pane| pane.pane_id != PANE);
        publish(4, ended).await;
        None
    };
    let request = MoveCoordinatorRequest {
        team_id: TEAM.into(),
        member_id: coordinator.into(),
        pane_id: PANE.into(),
        session_id: destination_session,
        command_id: "coordinator-move".into(),
        ..Default::default()
    };
    let (status, error) = fixture
        .invoke_from(
            binary,
            PANE,
            &["member", "move", "reviewer", "--team", TEAM],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(6), "{error}");
    assert!(old_client.move_coordinator(request.clone()).await.is_err());
    assert_eq!(history(&storage).await, before);

    let result = if let Some((next, _)) = &recovery {
        let mut shell = fixture.member_command(Path::new("/bin/sh"), PANE);
        let script =
            format!("binary=$1\nazami() {{ \"$binary\" --lang en --json \"$@\"; }}\n{next}");
        let output = timeout(
            Duration::from_secs(10),
            shell
                .env_remove(azami_config::CLIENT_TOKEN_ENV)
                .args(["-c", &script, "recovery-fixture"])
                .arg(binary)
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Some(serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap())
    } else {
        let trace = fixture.trace.as_ref().unwrap();
        trace.refuse_after(MOVE_COORDINATOR, RpcFault::LostCommittedReply, false, 0);
        assert!(
            destination_client
                .move_coordinator(request.clone())
                .await
                .is_err()
        );
        None
    };
    let stored = history(&storage).await;
    assert!(stored.iter().any(|row| matches!(
        &row.entry.event.transition,
        RunTransition::MemberRebound { destination, administrator_recovery: true, .. }
            if destination.node_id != source_node && destination.pane_id == PANE && row.schema_version == 3
    )));
    let command_id = result
        .as_ref()
        .map_or(request.command_id.as_str(), |result| {
            result["result"]["command_id"].as_str().unwrap()
        });
    assert_eq!(
        stored[before.len()..]
            .iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some(command_id)
                    && matches!(
                        row.entry.event.transition,
                        RunTransition::MemberRebound {
                            administrator_recovery: true,
                            ..
                        }
                    )
            })
            .count(),
        1
    );
    let lookup = [
        "member",
        "move",
        "--team",
        TEAM,
        "--command-id",
        command_id,
        "--",
        coordinator,
    ];
    let (status, recorded) = fixture
        .invoke_from(binary, PANE, &lookup, None, false)
        .await;
    assert!(status.success(), "{recorded}");
    assert_eq!(recorded["result"]["restored"]["member"], coordinator);
    if let Some(result) = result {
        assert_eq!(recorded["result"], result["result"]);
    }
    assert!(
        old_client
            .move_coordinator(MoveCoordinatorRequest {
                command_id: "old-authority-after-recovery".into(),
                ..request.clone()
            })
            .await
            .is_err()
    );
    assert!(
        destination_client
            .move_coordinator(MoveCoordinatorRequest {
                pane_id: REVIEW_PANE.into(),
                lookup: true,
                ..request
            })
            .await
            .is_err()
    );
    assert_eq!(history(&storage).await, stored);

    let tasks = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "read", "task:matrix-task", "--team", TEAM],
        None,
    )
    .await;
    assert!(tasks.to_string().contains(REPORT), "{tasks}");
    let inbox = successful_member(
        &fixture,
        binary,
        PANE,
        &["message", "read", message, "--team", TEAM],
        None,
    )
    .await;
    assert_eq!(inbox["result"]["messages"][0]["body"], MESSAGE_BODY);
    if let Some((_, run_id)) = &recovery {
        let config = fixture.directory.path().join("server.toml");
        let (status, after) = fixture
            .invoke_from(
                binary,
                PANE,
                &[
                    "server",
                    "--config",
                    config.to_str().unwrap(),
                    "node",
                    "list",
                ],
                None,
                false,
            )
            .await;
        assert!(status.success(), "{after}");
        assert!(
            after["result"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|entry| entry["id"] != source_node)
        );
        assert_eq!(after["next_commands"], serde_json::json!([]));
        successful_member(
            &fixture,
            binary,
            PANE,
            &["task", "close", "task:matrix-task", "--team", run_id],
            None,
        )
        .await;
        successful_member(&fixture, binary, PANE, &["team", "close", run_id], None).await;
        assert!(
            history(&storage)
                .await
                .iter()
                .any(|event| matches!(event.entry.event.transition, RunTransition::End))
        );
    }
    stop(&mut destination).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn sqlite_member_rebind_retains_tasks_and_private_messages() {
    check_member_rebind(None).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_member_rebind_retains_tasks_and_private_messages() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    check_member_rebind(Some(&url)).await;
}

async fn check_member_rebind(database: Option<&str>) {
    use azami_formation::RunTransition;

    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    history_after(&storage, "Task delivery recovery recorded", |events| {
        events.iter().any(|row| {
            matches!(
                &row.entry.event.transition,
                RunTransition::RecordDeliveryRecovery { delivery, .. }
                    if delivery.0 == "delivery:matrix-task"
            )
        })
    })
    .await;
    let (reserved, resume, response) = fixture.trace.as_ref().unwrap().pause_deferral();
    drop(response);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let (message, _) = seed_message(&fixture, binary).await;
    let read = ["message", "read", &message, "--team", TEAM];
    assert!(
        successful_member(&fixture, binary, REVIEW_PANE, &read, None)
            .await
            .to_string()
            .contains(MESSAGE_BODY)
    );
    let command = ["member", "move", "review", SUCCESSOR_PANE, "--team", TEAM];
    tokio::time::timeout_at(deadline, reserved)
        .await
        .expect("the Message's deferral reached the proxy")
        .unwrap();
    let before = history(&storage).await;
    let (status, live) = fixture
        .invoke_from(binary, PANE, &command, None, false)
        .await;
    assert!(!status.success(), "{live}");
    assert_eq!(live["code"], "target_session_ineligible");
    let named = ["member", "move", "review", "successor", "--team", TEAM];
    let (status, live) = fixture.invoke_from(binary, PANE, &named, None, false).await;
    assert_eq!(status.code(), Some(5), "{live}");
    assert_eq!(live["code"], "target_session_ineligible");
    assert_eq!(history(&storage).await, before);
    resume.send(()).unwrap();
    let (_, missing) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "member",
                "move",
                "missing-member",
                SUCCESSOR_PANE,
                "--team",
                TEAM,
            ],
            None,
            false,
        )
        .await;
    assert_eq!(missing["code"], "member_rebind_target_not_found");
    assert_eq!(missing["retry_safe"], false);
    assert!(
        missing["message"]
            .as_str()
            .unwrap()
            .contains("No seated Member")
    );
    let denied = fixture
        .invoke_from(binary, REVIEW_PANE, &command, None, false)
        .await;
    assert_eq!(denied.0.code(), Some(6));

    let legacy_successor = fixture_seating_view(&fixture)
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|view| view.pane.pane_id == SUCCESSOR_PANE)
        .unwrap();
    assert!(legacy_successor.pane.window_id.is_none());
    let legacy_team = fixture_operator::seed_retained_team(
        &fixture.database_url,
        StartRunRequest {
            team_name: "legacy-shared-target".into(),
            command_id: "legacy-shared-target".into(),
            formation_toml:
                "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                    .into(),
            initial_seats: vec![SeatAdd {
                role_id: "lead".into(),
                member_id: "legacy-leader".into(),
                target: SeatTarget {
                    node_id: legacy_successor.node_id.clone(),
                    pane_id: SUCCESSOR_PANE.into(),
                    session_id: legacy_successor.pane.session.session_id.clone(),
                    binding_revision: legacy_successor.binding_revision.unwrap(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .await;
    let legacy_seats = storage.direct_seats_for_team(&legacy_team).await.unwrap();
    assert!(legacy_seats["legacy-leader"].2.is_none());

    stop(&mut worker).await;
    herdr.abort();
    let _ = herdr.await;
    std::fs::remove_file(&fixture.socket).unwrap();
    std::fs::write(
        fixture.socket.with_file_name("native-delivery-windows"),
        b"",
    )
    .unwrap();
    let replacement =
        start_fake_herdr_with_reviewer(&fixture.socket, "fixture", "review-replacement");
    let (mut worker, mut seats) = start_worker(&fixture, binary, &operator).await;
    let (observed, observations) = timeout(Duration::from_secs(5), async {
        loop {
            let view = fixture_seating_view(&fixture).await.unwrap_or_default();
            if let Some(current) = view.panes.iter().find(|view| {
                view.pane.pane_id == REVIEW_PANE
                    && view.binding_revision.is_some()
                    && view.pane.session.session_id.contains("review-replacement")
            }) {
                return (current.clone(), view.panes);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let successor = observations
        .iter()
        .find(|view| view.pane.pane_id == SUCCESSOR_PANE)
        .unwrap();
    assert_ne!(
        successor.pane.session.session_id,
        legacy_successor.pane.session.session_id
    );
    let successor_window = successor
        .pane
        .window_id
        .clone()
        .expect("the replacement Worker observes the new seat window");
    for seat in &mut seats {
        let current = observations
            .iter()
            .find(|current| current.pane.pane_id == seat.target.pane_id)
            .unwrap();
        seat.target = SeatTarget {
            node_id: current.node_id.clone(),
            pane_id: current.pane.pane_id.clone(),
            session_id: current.pane.session.session_id.clone(),
            binding_revision: current.binding_revision.clone().unwrap(),
            window_id: current.pane.window_id.clone(),
            ..Default::default()
        }
        .into();
    }

    let wrong = fixture
        .invoke_from(
            binary,
            PANE,
            &["member", "move", "leader", SUCCESSOR_PANE, "--team", TEAM],
            None,
            false,
        )
        .await;
    assert!(!wrong.0.success(), "{}", wrong.1);
    seats[1].target = SeatTarget {
        node_id: successor.node_id.clone(),
        pane_id: successor.pane.pane_id.clone(),
        session_id: successor.pane.session.session_id.clone(),
        binding_revision: successor.binding_revision.clone().unwrap(),
        window_id: successor.pane.window_id.clone(),
        ..Default::default()
    }
    .into();
    let other_team = fixture_operator::seed_retained_team(&fixture.database_url, StartRunRequest {
        team_name: "rebind-reference-scope".into(),
        command_id: "rebind-reference-scope".into(),
        formation_toml: "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: seats,
        ..Default::default()
    }).await;
    let source_before = history(&storage).await;
    let other_before = storage.read_run_events(&other_team).await.unwrap();
    let wrong_team = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "member",
                "move",
                "reviewer",
                SUCCESSOR_PANE,
                "--team",
                &other_team.0,
            ],
            None,
            false,
        )
        .await;
    assert!(!wrong_team.0.success(), "{}", wrong_team.1);
    assert_eq!(wrong_team.1["code"], "member_selection_no_match");
    assert_eq!(history(&storage).await, source_before);
    assert_eq!(
        storage.read_run_events(&other_team).await.unwrap(),
        other_before
    );
    seed_rebind_admission(&storage, "fixture-non-submission", true).await;
    seed_rebind_admission(&storage, "fixture-unresolved", false).await;
    let apply = ["member", "move", "review", "successor", "--team", TEAM];
    stop(&mut worker).await;
    let (mut worker, _) = start_worker_after(&fixture, binary, &operator, Some(&observed)).await;
    let before = history(&storage).await;
    for selector in ["absent-pane", "duplicate"] {
        let mut command = apply;
        command[3] = selector;
        let (status, refused) = fixture
            .invoke_from(binary, PANE, &command, None, false)
            .await;
        assert_eq!(status.code(), Some(2), "{refused}");
        assert_eq!(refused["code"], "invalid_arguments");
        assert!(
            refused["message"]
                .as_str()
                .unwrap()
                .contains("azami pane list")
        );
        assert!(
            !refused["next_commands"]
                .to_string()
                .contains("--command-id")
        );
    }
    assert_eq!(history(&storage).await, before);

    let trace = fixture.trace.as_ref().unwrap();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::Interrupted, false, 1);
    let failed = fixture.invoke_from(binary, PANE, &apply, None, false).await;
    assert!(!failed.0.success(), "{}", failed.1);
    let missing_id = "move-with-no-recorded-result";
    let inspect_for = |id| {
        [
            "member",
            "move",
            "reviewer",
            SUCCESSOR_PANE,
            "--team",
            TEAM,
            "--command-id",
            id,
        ]
    };
    let absent = fixture
        .invoke_from(binary, PANE, &inspect_for(missing_id), None, false)
        .await;
    assert!(!absent.0.success(), "{}", absent.1);
    assert_eq!(history(&storage).await, before);

    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 1);
    let lost = fixture.invoke_from(binary, PANE, &apply, None, false).await;
    assert!(!lost.0.success(), "{}", lost.1);
    assert_eq!(lost.1["retry_safe"], false);
    // The move hands its Deliveries to recovery, which records each outcome in the background.
    let settled = history_after(&storage, "recovery of every moved Delivery", |events| {
        let moved: Vec<_> = events[before.len()..]
            .iter()
            .filter(|row| row.entry.event_id.starts_with("delivery:rebind-"))
            .collect();
        !moved.is_empty()
            && moved.iter().all(|moved| {
                events.iter().any(|row| {
                    matches!(
                        &row.entry.event.transition,
                        RunTransition::RecordDeliveryRecovery { delivery, .. }
                            if delivery.0 == moved.entry.event_id
                    )
                })
            })
    })
    .await;
    let command_id = settled[before.len()..]
        .iter()
        .find_map(|row| {
            matches!(
                row.entry.event.transition,
                RunTransition::MemberRebound { .. }
            )
            .then_some(row.entry.command_id.as_deref())
            .flatten()
        })
        .unwrap_or_else(|| {
            panic!(
                "move reply was lost without a committed placement: {}",
                lost.1
            )
        });
    let guidance = lost.1["next_commands"].to_string();
    assert!(
        guidance.contains("member move 'reviewer'") && guidance.contains(command_id),
        "{guidance}"
    );
    assert!(!guidance.contains("--reconcile"), "{guidance}");
    let lookup = [
        "member",
        "move",
        "reviewer",
        "--team",
        TEAM,
        "--command-id",
        command_id,
    ];
    let by_command = successful_member(&fixture, binary, PANE, &lookup, None).await;
    assert_eq!(
        by_command["result"]["restored"]["target_id"],
        SUCCESSOR_PANE
    );
    let by_command_without_team = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "move", "reviewer", "--command-id", command_id],
        None,
    )
    .await;
    assert_eq!(
        by_command_without_team["result"]["restored"],
        by_command["result"]["restored"]
    );
    let (wrong_member, _) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "member",
                "move",
                "leader",
                "--team",
                TEAM,
                "--command-id",
                command_id,
            ],
            None,
            false,
        )
        .await;
    assert!(!wrong_member.success());
    assert!(!guidance.contains("successor"), "{guidance}");
    let mut wrong = inspect_for(command_id);
    wrong[3] = REVIEW_PANE;
    let (status, refused) = fixture.invoke_from(binary, PANE, &wrong, None, false).await;
    assert_eq!(status.code(), Some(5), "{refused}");
    assert_eq!(refused["code"], "ledger_command_conflict");
    assert_eq!(history(&storage).await, settled);
    assert_eq!(
        settled[before.len()..]
            .iter()
            .filter(|row| {
                row.entry.command_id.as_deref() == Some(command_id)
                    && matches!(
                        row.entry.event.transition,
                        RunTransition::MemberRebound { .. }
                    )
            })
            .count(),
        1,
        "the lost reply must identify exactly one recorded placement"
    );
    let old_window = fixture
        .invoke_from(binary, REVIEW_PANE, &lookup, None, false)
        .await;
    assert!(!old_window.0.success(), "{}", old_window.1);
    assert_eq!(history(&storage).await, settled);
    let inspect = inspect_for(command_id);
    let restored = successful_member(&fixture, binary, PANE, &inspect, None).await;
    assert_eq!(restored["result"]["restored"]["member_id"], "reviewer");
    assert_eq!(restored["result"]["restored"]["target_id"], SUCCESSOR_PANE);
    let seats = storage
        .direct_seats_for_team(&azami_formation::RunId(TEAM.into()))
        .await
        .unwrap();
    assert_eq!(
        seats["reviewer"].2.as_deref(),
        Some(successor_window.as_str())
    );
    assert_eq!(
        restored["result"]["registered_deliveries"][0]["task_id"],
        "task:fixture-non-submission"
    );
    assert_eq!(
        restored["result"]["registered_deliveries"][0]["state"],
        "input_unconfirmed_at_registration"
    );
    assert_eq!(
        restored["result"]["registered_deliveries"][1]["task_id"],
        "task:matrix-task"
    );
    assert!(
        restored["result"]["next_commands"][1]
            .as_str()
            .unwrap()
            .starts_with("azami team show ")
    );
    let mut wrong_intent = inspect;
    wrong_intent[3] = REVIEW_PANE;
    assert!(
        !fixture
            .invoke_from(binary, PANE, &wrong_intent, None, false)
            .await
            .0
            .success()
    );
    assert_eq!(
        restored["result"]["unsent_task_ids"],
        serde_json::json!(["task:fixture-unresolved"])
    );
    assert!(
        restored["result"]["next_commands"][0]
            .as_str()
            .unwrap()
            .starts_with("azami task list --team ")
    );
    let delivery = restored["result"]["registered_deliveries"][1]["delivery_id"]
        .as_str()
        .unwrap();
    let recorded = history_after(
        &storage,
        "rebound Task delivery recovery recorded",
        |events| {
            events.iter().any(|row| {
                matches!(
                    &row.entry.event.transition,
                    RunTransition::RecordDeliveryRecovery { delivery: recovered, .. }
                        if recovered.0 == delivery
                )
            })
        },
    )
    .await;
    assert_eq!(
        successful_member(&fixture, binary, PANE, &inspect, None).await,
        restored
    );
    assert_eq!(history(&storage).await, recorded);
    // A new move to the seat's own window succeeds and records nothing.
    let repeated = successful_member(&fixture, binary, PANE, &apply, None).await;
    assert_eq!(
        repeated["result"]["restored"],
        restored["result"]["restored"]
    );
    assert_eq!(
        repeated["result"]["registered_deliveries"],
        serde_json::json!([])
    );
    assert_eq!(history(&storage).await, recorded);
    assert_eq!(
        successful_member(&fixture, binary, PANE, &inspect, None).await,
        restored
    );
    assert_eq!(history(&storage).await, recorded);
    let inventory = successful_member(&fixture, binary, SUCCESSOR_PANE, &["pane", "list"], None)
        .await
        .to_string();
    assert!(!inventory.contains("binding_revision"));
    assert!(!inventory.contains("rebind-v1-"));
    let text = fixture_command(fixture.directory.path(), binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .env("HERDR_PANE_ID", PANE)
        .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
        .args(["--lang", "ja"])
        .args(inspect)
        .output()
        .await
        .unwrap();
    assert!(text.status.success(), "{text:?}");
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("立て直した席"));
    assert!(text.contains("task:fixture-unresolved"));
    assert!(text.contains("azami task list --team "));
    let home = fixture.directory.path().canonicalize().unwrap();
    let retries = home.join("home/.local/state/azami/report-retries");
    let retry_count = || std::fs::read_dir(&retries).unwrap().count();
    let first_tmp = tempfile::tempdir_in(&home).unwrap();
    let other_tmp = tempfile::tempdir_in(&home).unwrap();
    let shell = |pane, tmp: &Path| {
        let mut shell = fixture_command(fixture.directory.path(), Path::new("/bin/sh"));
        shell
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("PATH", "/usr/bin:/bin")
            .env("TMPDIR", tmp)
            .env("HERDR_PANE_ID", pane)
            .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
            .env("AZAMI_RETRY_FIXTURE_BINARY", binary)
            .env("AZAMI_RETRY_FIXTURE_BODY", REPORT);
        shell
    };
    let reject = |write: &[&str], body| {
        let mut command = shell(REVIEW_PANE, first_tmp.path());
        command.env("AZAMI_RETRY_FIXTURE_BODY", body)
            .args([
                "-c",
                r#"printf '%s' "$AZAMI_RETRY_FIXTURE_BODY" | "$AZAMI_RETRY_FIXTURE_BINARY" --json "$@""#,
                "fixture",
            ])
            .args(write);
        command
    };
    let inferred = reject(&["task", "write", "--team", TEAM, "-k", "result"], REPORT)
        .output()
        .await
        .unwrap();
    assert!(!inferred.status.success(), "{inferred:?}");
    let refusal: serde_json::Value = serde_json::from_slice(&inferred.stderr).unwrap();
    let retry = refusal["next_commands"][0].as_str().unwrap();
    assert!(
        retry.starts_with("azami task write 'TASK_ID' "),
        "{refusal}"
    );
    assert_eq!(retry_count(), 1);
    let saved = std::fs::read_dir(&retries)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), REPORT);
    let unedited = format!(r#"azami() {{ "$AZAMI_RETRY_FIXTURE_BINARY" --json "$@"; }}; {retry}"#);
    let denied = shell(SUCCESSOR_PANE, other_tmp.path())
        .args(["-c", &unedited])
        .output()
        .await
        .unwrap();
    assert!(!denied.status.success(), "{denied:?}");
    assert_eq!(retry_count(), 1);
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), REPORT);

    let edited_retry = retry.replacen("'TASK_ID'", "'task:matrix-task'", 1);
    let command =
        format!(r#"azami() {{ "$AZAMI_RETRY_FIXTURE_BINARY" --json "$@"; }}; {edited_retry}"#);
    let retried = shell(SUCCESSOR_PANE, other_tmp.path())
        .args(["-c", &command])
        .output()
        .await
        .unwrap();
    assert!(retried.status.success(), "{retried:?}");
    let report: serde_json::Value = serde_json::from_slice(&retried.stdout).unwrap();
    let report_id = report["result"]["report_id"].as_str().unwrap();
    let (_, original) = retry.split_once(" -c '").unwrap();
    let (original, _) = original.split_once('\'').unwrap();
    assert!(original.starts_with("report-"), "{refusal}");
    assert_eq!(report_id, format!("report:{original}"));
    let retry_history = successful_member(&fixture, binary, SUCCESSOR_PANE, READ, None).await;
    assert!(
        retry_history["result"]["reports"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| { row["report_id"] == report_id && row["body"] == REPORT }),
        "{retry_history}"
    );
    assert_eq!(retry_count(), 0);

    let mut other_write = WRITE.to_vec();
    *other_write.last_mut().unwrap() = "other-rejected-report";
    let other_body = "Another Result from the displaced seat.";
    let mut first = reject(WRITE, REPORT);
    let mut other = reject(&other_write, other_body);
    let (refused, other) = tokio::join!(first.output(), other.output());
    let refused = refused.unwrap();
    let other = other.unwrap();
    assert!(!other.status.success(), "{other:?}");
    let other: serde_json::Value = serde_json::from_slice(&other.stderr).unwrap();
    let other_path = other["next_commands"][0]
        .as_str()
        .unwrap()
        .split_once(" < ")
        .expect("the concurrent refusal should supply its saved body")
        .1
        .split_once(" && ")
        .unwrap()
        .0;
    assert_eq!(
        std::fs::read_to_string(other_path.trim_matches('\'')).unwrap(),
        other_body
    );
    assert_eq!(retry_count(), 2);
    std::fs::remove_file(other_path.trim_matches('\'')).unwrap();
    assert!(!refused.status.success(), "{refused:?}");
    let refused: serde_json::Value = serde_json::from_slice(&refused.stderr).unwrap();
    let retry = refused["next_commands"][0].as_str().unwrap();
    let (write, cleanup) = retry
        .split_once(" && ")
        .expect("remove the preserved file only when the retry succeeds");
    let (command, path) = write
        .rsplit_once(" < ")
        .expect("a retry with the saved Result body");
    assert!(command.contains("-c 'matrix-report'"), "{refused}");
    assert_eq!(cleanup, format!("rm -- {path}"));
    let path = Path::new(path.trim_matches('\''));
    assert_eq!(path.parent(), Some(retries.as_path()));
    assert_eq!(
        path,
        azami_config::preserve_report_retry(
            &retries,
            &fixture.origin,
            "matrix-report",
            REPORT.as_bytes()
        )
        .unwrap()
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), REPORT);
    assert_eq!(retry_count(), 1);

    let command = format!(r#"azami() {{ "$AZAMI_RETRY_FIXTURE_BINARY" --json "$@"; }}; {retry}"#);
    let failed_retry = shell(REVIEW_PANE, other_tmp.path())
        .args(["-c", &command])
        .output()
        .await
        .unwrap();
    assert!(!failed_retry.status.success(), "{failed_retry:?}");
    let refused_again: serde_json::Value = serde_json::from_slice(&failed_retry.stderr).unwrap();
    assert_eq!(refused_again["next_commands"][0], retry);
    assert_eq!(retry_count(), 1);
    assert_eq!(std::fs::read_to_string(path).unwrap(), REPORT);

    let retried = shell(SUCCESSOR_PANE, other_tmp.path())
        .args(["-c", &command])
        .output()
        .await
        .unwrap();
    assert!(retried.status.success(), "{retried:?}");
    let report: serde_json::Value = serde_json::from_slice(&retried.stdout).unwrap();
    assert_eq!(report["result"]["report_id"], "report:matrix-report");
    assert!(std::fs::read_dir(&retries).unwrap().next().is_none());
    assert!(
        successful_member(&fixture, binary, SUCCESSOR_PANE, &read, None)
            .await
            .to_string()
            .contains(MESSAGE_BODY)
    );
    let old = fixture
        .invoke_from(binary, REVIEW_PANE, &read, None, false)
        .await;
    assert!(!old.0.success());
    let rows = history(&storage).await;
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::MemberRebound { .. }
            ))
            .count(),
        1
    );
    let rebound = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::RegisterReboundDelivery {
                predecessor,
                destination,
                delivery,
                before_admission,
            } => {
                assert!(
                    restored["result"]["registered_deliveries"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|registered| registered["delivery_id"] == delivery.0)
                );
                Some((
                    predecessor.0.as_str(),
                    destination.pane_id.as_str(),
                    row.entry.causation_id.as_deref(),
                    *before_admission,
                    row.schema_version,
                ))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let causation = format!("member-rebind:{command_id}");
    assert_eq!(
        rebound,
        [
            (
                "delivery:fixture-non-submission",
                SUCCESSOR_PANE,
                Some(causation.as_str()),
                false,
                1
            ),
            (
                "delivery:matrix-task",
                SUCCESSOR_PANE,
                Some(causation.as_str()),
                true,
                2
            ),
        ]
    );

    stop(&mut worker).await;
    let credentials = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    );
    let address =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let client = Client::new(
        &fixture.origin,
        4_000,
        Credential::Worker(credentials.resolve(&address).unwrap().unwrap().secret),
    )
    .unwrap()
    .with_delivery_offers();
    let current = client
        .connect_worker(azami_client::WorkerHandshake {
            heartbeat_interval_ms: 200,
            ..Default::default()
        })
        .await
        .unwrap();
    let _subscription = current.subscribe_deliveries().await.unwrap();
    let receipt = |id: &str, token| azami_client::RecordDeliveryReceiptRequest {
        command_id: format!("hook-turn-started:delivery:{id}"),
        receipt: azami_client::DeliveryReceipt {
            delivery_id: format!("delivery:{id}"),
            stage: azami_client::ReceiptStage::TurnStarted.into(),
            source: azami_client::ReceiptSource::AgentHook.into(),
            ..Default::default()
        }
        .into(),
        hook_evidence: azami_client::DeliveryHookEvidence {
            session_id: "old-native-session".into(),
            token_digest: vec![token; 32],
            ..Default::default()
        }
        .into(),
        require_input_admission: true,
        ..Default::default()
    };
    for rejected in [
        receipt("fixture-unresolved", 8),
        receipt("fixture-non-submission", 7),
    ] {
        assert!(current.record_delivery_receipt(rejected).await.is_err());
    }
    let committed = current
        .record_delivery_receipt(receipt("fixture-unresolved", 7))
        .await
        .unwrap();
    assert_eq!(
        current
            .record_delivery_receipt(receipt("fixture-unresolved", 7))
            .await
            .unwrap(),
        committed
    );
    let rows = history(&storage).await;
    assert_eq!(rows.iter().filter(|row| matches!(&row.entry.event.transition,
        RunTransition::RecordDeliveryReceipt { delivery, .. } if delivery.0 == "delivery:fixture-unresolved")).count(), 1);
    assert!(!rows.iter().any(|row| matches!(&row.entry.event.transition,
        RunTransition::AdmitDeliveryInput { delivery, .. } if delivery.0.starts_with("delivery:rebind-"))));
    stop(&mut fixture.server).await;
    replacement.abort();
}

async fn seed_rebind_admission(
    storage: &Arc<azami_storage::Storage>,
    id: &str,
    non_submission: bool,
) {
    use azami_application::{DeliveryCommand, RunCommand, RunLifecycle, RunPrincipal};
    use azami_formation::{
        DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId, DeliveryInputBinding,
        DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
        DeliveryNonSubmissionReport, MemberId, RoleId, RunId, Task, TaskId,
    };

    let lifecycle = RunLifecycle::new(Arc::clone(storage));
    let team = RunId(TEAM.into());
    let leader = MemberId("leader".into());
    let reviewer = MemberId("reviewer".into());
    let projection = lifecycle.load_run(&team).await.unwrap().unwrap();
    let binding = projection.seat_binding(&reviewer).unwrap();
    lifecycle
        .create_task_with_fenced_delivery_ordered(
            &RunCommand {
                run: &team,
                command_id: id,
                occurred_at: 1,
            },
            &RunPrincipal {
                placement_event: None,
                run: team.clone(),
                member: leader.clone(),
                role: RoleId("lead".into()),
                binding: projection.seat_binding(&leader).unwrap().clone(),
            },
            Task {
                id: TaskId(format!("task:{id}")),
                member: reviewer,
                summary: "Fixture with definitive non-submission".into(),
                touching: vec![],
                acceptance: vec!["Report the result".into()],
            },
            azami_storage::TaskOfferChecks::default(),
            |_, _| Ok(("fixture-offer".into(), true)),
        )
        .await
        .unwrap();
    let delivery = DeliveryId(format!("delivery:{id}"));
    let bind_command = format!("{id}-hook");
    let command = DeliveryCommand {
        command_id: &bind_command,
        delivery: &delivery,
        occurred_at: 2,
    };
    let bound = lifecycle
        .bind_delivery_session_with_credential(
            (&binding.node_id, None),
            &command,
            azami_formation::DeliveryBindEvidence::native(
                DeliveryHookEvidence {
                    session_id: binding.session_id.clone(),
                    token_digest: [7; 32],
                },
                Some("old-native-session".into()),
            ),
            false,
            Some("fixture-offer"),
            || Ok(()),
        )
        .await
        .unwrap();
    let admission = storage
        .append_delivery_input_with_credential(
            &delivery,
            &binding.node_id,
            DeliveryInputBinding {
                generation: "fixture-offer",
                expected_session_id: &binding.session_id,
                bind_event_id: &bound,
            },
            (10_000, 0),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
        .unwrap()
        .unwrap();
    if !non_submission {
        return;
    }
    lifecycle
        .defer_delivery_with_credential(
            (&binding.node_id, None),
            &command,
            "fixture-offer",
            DeliveryDeferralReason::NoEligibleNativeRoute,
            (
                Some(DeliveryNonSubmissionReport {
                    admission_event_id: Some(&admission),
                    admission_generation: None,
                    details: DeliveryNonSubmission {
                        route: DeliveryNativeRoute::SessionQueue,
                        reason: DeliveryNonSubmissionReason::RejectedBeforeInput,
                    },
                }),
                None,
                None,
            ),
            || Ok(()),
        )
        .await
        .map(|(event, _)| event)
        .unwrap();
}

#[tokio::test]
async fn enrolled_worker_starts_without_herdr_and_publishes_no_seats() {
    let binary = Path::new(CURRENT);
    let fixture = Fixture::start(binary, false).await;
    register_worker(&fixture).await;
    let path = fixture.directory.path();
    let receipt = path.join("runtime/azami-hooks/receipt.sock");
    let mut worker = fixture_command(path, binary)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .args(["--json", "worker", "start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    tokio::select! {
        status = worker.wait() => panic!("fixture Worker exited: {status:?}"),
        result = receipt_socket::wait_for_listener(&receipt, deadline) => {
            result.expect("the headless Worker opened its receipt listener");
        }
    }
    assert!(!path.join("config/herdr/herdr.sock").exists());
    assert!(fixture_seating_view(&fixture).await.is_none());
    stop(&mut worker).await;
}

#[tokio::test]
async fn receipt_readiness_requires_a_listening_socket() {
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, socket};
    use std::io::ErrorKind;
    use tokio::time::Instant;

    let directory = tempfile::tempdir_in("/tmp").unwrap();
    let path = directory.path().join("receipt.sock");
    let deadline = || Instant::now() + Duration::from_millis(50);
    assert_eq!(
        receipt_socket::wait_for_listener(&path, deadline())
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::TimedOut
    );
    let bound = socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    bind(&bound, &SocketAddrUnix::new(&path).unwrap()).unwrap();
    assert!(path.exists());
    assert_eq!(
        receipt_socket::wait_for_listener(&path, deadline())
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::TimedOut
    );
    rustix::net::listen(&bound, 1).unwrap();
    receipt_socket::wait_for_listener(&path, deadline())
        .await
        .unwrap();
}

const MANAGED_REVIEW_SESSION: &str = "20000000-0000-4000-8000-000000000001";

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg(feature = "bundled-herdr")]
async fn managed_claude_fixture(
    binary: &Path,
    database: Option<&str>,
) -> (
    Fixture,
    Child,
    tokio::task::JoinHandle<()>,
    tokio::sync::watch::Sender<FixtureClaudeProcess>,
    ManagedFixtureChild,
) {
    let fixture = Fixture::start_with_database(binary, false, database, true).await;
    let child = managed_fixture_child(&fixture, MANAGED_REVIEW_SESSION).await;
    let (foreground, updates) = tokio::sync::watch::channel(child.observation());
    let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
    let (fixture, worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    (fixture, worker, herdr, foreground, child)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
async fn relay_managed_claude(
    stream: &mut tokio::net::UnixStream,
    phase: azami_client::ManagedClaudePhase,
    child_pid: u32,
) -> azami_client::ManagedRestartStatus {
    use azami_client::ReportManagedClaudeRequest;

    relay_claude_report(
        stream,
        child_pid,
        ReportManagedClaudeRequest {
            pane_id: REVIEW_PANE.into(),
            parent_id: "10000000-0000-4000-8000-000000000001".into(),
            session_id: MANAGED_REVIEW_SESSION.into(),
            phase: phase.into(),
            ..Default::default()
        },
    )
    .await
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
async fn relay_claude_report(
    stream: &mut tokio::net::UnixStream,
    child_pid: u32,
    request: azami_client::ReportManagedClaudeRequest,
) -> azami_client::ManagedRestartStatus {
    use azami_client::ManagedRestartStatus;
    use buffa::Message as _;

    timeout(Duration::from_secs(10), async {
        let bytes = request.encode_to_vec();
        stream.write_u32(child_pid).await.unwrap();
        stream
            .write_u32(u32::try_from(bytes.len()).unwrap())
            .await
            .unwrap();
        stream.write_all(&bytes).await.unwrap();
        let mut response = vec![0; stream.read_u32().await.unwrap() as usize];
        stream.read_exact(&mut response).await.unwrap();
        ManagedRestartStatus::decode_from_slice(&response).unwrap()
    })
    .await
    .expect("Worker relay response")
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
struct ManagedFixtureChild {
    process: Child,
    socket: PathBuf,
    #[cfg(target_os = "macos")]
    _terminal: Option<fixture_terminal::Terminal>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl ManagedFixtureChild {
    fn observation(&self) -> FixtureClaudeProcess {
        let pid = self.process.id().unwrap();
        #[cfg(target_os = "linux")]
        let name = "claude".into();
        #[cfg(target_os = "macos")]
        let name = {
            use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};
            let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid)).unwrap().unwrap();
            let bytes = info.pbi_comm.map(|byte| byte.to_ne_bytes()[0]);
            std::ffi::CStr::from_bytes_until_nul(&bytes)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        };
        FixtureClaudeProcess { pid, name }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Drop for ManagedFixtureChild {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn managed_fixture_socket_name(_config: &Path, pid: u32) -> PathBuf {
    #[cfg(target_os = "macos")]
    let directory = PathBuf::from("/private/tmp/cc-socks");
    #[cfg(target_os = "linux")]
    let directory = _config.join("cc-socks");
    directory.join(format!("{pid}.sock"))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg(feature = "bundled-herdr")]
async fn managed_fixture_child(fixture: &Fixture, session: &str) -> ManagedFixtureChild {
    managed_fixture_peer(fixture, session, None).await
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
async fn managed_fixture_peer(
    fixture: &Fixture,
    session: &str,
    capture: Option<&Path>,
) -> ManagedFixtureChild {
    managed_fixture_peer_at(fixture, session, capture, &std::env::current_exe().unwrap()).await
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
async fn managed_fixture_peer_at(
    fixture: &Fixture,
    session: &str,
    capture: Option<&Path>,
    executable: &Path,
) -> ManagedFixtureChild {
    let config = fixture.directory.path().join("claude");
    // Keep Claude's registration records inside a private sessions directory.
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(config.join("sessions"))
        .unwrap();
    let mut command = fixture_command(fixture.directory.path(), executable);
    if let Some(capture) = capture {
        command.env("AZAMI_FIXTURE_CAPTURE_NATIVE", capture);
    }
    let mut process = command
        .args(["--exact", "managed_claude_native_peer_entry"])
        .env("CLAUDE_CONFIG_DIR", &config)
        .env("AZAMI_FIXTURE_NATIVE_SESSION", session)
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let pid = process.id().unwrap();
    let registration = config.join("sessions").join(format!("{pid}.json"));
    timeout(Duration::from_secs(5), async {
        while !registration.is_file() {
            assert!(process.try_wait().unwrap().is_none(), "native peer exited");
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("native peer registration");
    ManagedFixtureChild {
        process,
        socket: managed_fixture_socket_name(&config, pid),
        #[cfg(target_os = "macos")]
        _terminal: None,
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn managed_claude_native_peer_entry() {
    let Ok(session) = std::env::var("AZAMI_FIXTURE_NATIVE_SESSION") else {
        return;
    };
    let config = PathBuf::from(std::env::var_os("CLAUDE_CONFIG_DIR").unwrap());
    let pid = std::process::id();
    let socket = managed_fixture_socket_name(&config, pid);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(socket.parent().unwrap())
        .unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
    let registration = serde_json::json!({
        "pid": pid, "sessionId": session, "messagingSocketPath": socket,
    });
    let staging = config.join("sessions").join(format!("{pid}.tmp"));
    std::fs::write(&staging, registration.to_string()).unwrap();
    std::fs::rename(staging, config.join("sessions").join(format!("{pid}.json"))).unwrap();
    let capture = std::env::var_os("AZAMI_FIXTURE_CAPTURE_NATIVE").map(PathBuf::from);
    loop {
        let (mut peer, _) = listener.accept().await.unwrap();
        // Keep the peer alive through the Worker's final identity check.
        let capture = capture.clone();
        tokio::spawn(async move {
            if let Some(path) = capture {
                let mut input = Vec::new();
                if peer.read_to_end(&mut input).await.is_ok() && !input.is_empty() {
                    tokio::fs::write(path, input).await.unwrap();
                }
            } else {
                let _ = peer.read_u8().await;
            }
        });
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[ignore = "requires AZAMI_TEST_DIRECT_LEGACY_WORKER pointing to the installed older binary"]
async fn previous_worker_delivers_messages_across_direct_delivery_upgrade() {
    let old = PathBuf::from(std::env::var_os("AZAMI_TEST_DIRECT_LEGACY_WORKER").unwrap());
    let current = Path::new(CURRENT);
    let fixture = Fixture::start_with_database(&old, false, None, true).await;
    let capture = fixture.directory.path().join("native-input");
    let mut native = managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&capture)).await;
    let (_foreground, updates) = tokio::sync::watch::channel(native.observation());
    let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, &old, herdr).await;
    let worker_pid = worker.id().unwrap();
    let send = ["message", "write", "member", "reviewer", "--team", TEAM];
    let received = async |body: &str| {
        timeout(Duration::from_secs(12), async {
            loop {
                if std::fs::read_to_string(&capture).is_ok_and(|input| input.contains(body)) {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the older Worker submitted the whole body to Claude");
    };
    successful_member(&fixture, &old, PANE, &send, Some("Before direct migration")).await;
    received("Before direct migration").await;

    stop(&mut fixture.server).await;
    let storage = azami_storage::Storage::open_ledger(
        &fixture.database_url,
        azami_storage::MigrationMode::Explicit,
    )
    .await
    .unwrap();
    let recipient = azami_formation::message::MessageEndpoint {
        team: azami_formation::RunId(TEAM.into()),
        member: azami_formation::MemberId("reviewer".into()),
    };
    let (_, pane) = storage
        .direct_message_seat(&recipient)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pane, REVIEW_PANE);
    fixture.start_server(current).await;
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    timeout(Duration::from_secs(12), async {
        loop {
            let view = operator.read_picker_view(Default::default()).await.unwrap();
            if view
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == REVIEW_PANE && pane.binding_revision.is_some())
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the same Worker reconnected");
    successful_member(&fixture, &old, PANE, &send, Some("After direct migration")).await;
    received("After direct migration").await;
    assert_eq!(worker.id(), Some(worker_pid));
    assert!(worker.try_wait().unwrap().is_none());
    stop(&mut worker).await;
    native.process.kill().await.unwrap();
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[ignore = "requires AZAMI_TEST_DIRECT_LEGACY_WORKER pointing to the installed older binary"]
async fn previous_worker_receives_a_task_cancellation_body() {
    use azami_application::{RunCommand, RunLifecycle, RunPrincipal};
    use azami_formation::{MemberId, RoleId, RunId, Task, TaskId};
    use azami_storage::Storage;

    let old = PathBuf::from(std::env::var_os("AZAMI_TEST_DIRECT_LEGACY_WORKER").unwrap());
    let fixture = Fixture::start(Path::new(CURRENT), false).await;
    let capture = fixture.directory.path().join("native-input");
    let mut native = managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&capture)).await;
    let (_foreground, updates) = tokio::sync::watch::channel(native.observation());
    let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, &old, herdr).await;

    // Seed an open Task with no previous input to settle before cancellation.
    let storage = Arc::new(Storage::connect(&fixture.database_url).await.unwrap());
    let lifecycle = RunLifecycle::new(storage);
    let run = RunId(TEAM.into());
    let leader = MemberId("leader".into());
    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    let task = TaskId("task:cancellation-fixture".into());
    lifecycle
        .create_task(
            &RunCommand {
                run: &run,
                command_id: "cancellation-fixture",
                occurred_at: 1,
            },
            &RunPrincipal {
                placement_event: None,
                run: run.clone(),
                role: RoleId("lead".into()),
                binding: projection.seat_binding(&leader).unwrap().clone(),
                member: leader,
            },
            Task {
                id: task.clone(),
                member: MemberId("reviewer".into()),
                summary: "Read the fixture".into(),
                touching: vec![],
                acceptance: vec!["Give the fixture result".into()],
            },
        )
        .await
        .unwrap();

    let reason = "This fixture no longer needs a review.";
    successful_member(
        &fixture,
        &old,
        PANE,
        &[
            "task", "cancel", &task.0, "--team", TEAM, "--reason", reason,
        ],
        None,
    )
    .await;
    await_fixture_native_input(&capture, reason).await;

    stop(&mut worker).await;
    native.process.kill().await.unwrap();
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn a_late_bind_after_seat_replacement_leaves_other_deliveries_live() {
    use azami_application::{RunCommand, RunLifecycle, RunPrincipal};
    use azami_formation::{MemberId, RoleId, RunId, Task, TaskId};

    let binary = Path::new(CURRENT);
    let fixture = Fixture::start_with_database(binary, false, None, true).await;
    let root = fixture.directory.path();
    std::fs::write(root.join("native-delivery-windows"), "").unwrap();
    std::fs::write(
        root.join("fixture-leader-session"),
        "b7f50e36-032b-4f94-ac73-5fafe2712690",
    )
    .unwrap();
    std::fs::write(root.join("fixture-successor-session"), REVIEW_SESSION).unwrap();
    install_fixture_codex(root);
    let old_input = root.join("old-native-input");
    let mut native = managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&old_input)).await;
    let (_foreground, updates) = tokio::sync::watch::channel(native.observation());
    let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    let root = fixture.directory.path();
    let trace = fixture.trace.as_ref().unwrap();
    let storage = Arc::new(
        azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    );
    let lifecycle = RunLifecycle::new(storage);
    let run = RunId(TEAM.into());
    let leader = MemberId("leader".into());
    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    let task = TaskId("task:late-bind".into());
    lifecycle
        .create_task(
            &RunCommand {
                run: &run,
                command_id: "late-bind",
                occurred_at: 1,
            },
            &RunPrincipal {
                placement_event: None,
                run: run.clone(),
                role: RoleId("lead".into()),
                binding: projection.seat_binding(&leader).unwrap().clone(),
                member: leader,
            },
            Task {
                id: task.clone(),
                member: MemberId("reviewer".into()),
                summary: "The cancellation fixture".into(),
                touching: vec![],
                acceptance: vec![],
            },
        )
        .await
        .unwrap();

    let rejected_body = "The old seat must never receive this cancellation.";
    let (arrived, release) = trace.pause_request(BIND_DELIVERY);
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "cancel",
            &task.0,
            "--team",
            TEAM,
            "--reason",
            rejected_body,
        ],
        None,
    )
    .await;
    timeout(Duration::from_secs(5), arrived)
        .await
        .expect("Bind reached the gate")
        .unwrap();
    successful_member(&fixture, binary, PANE, MEMBER_DELETE, None).await;
    let replacement = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "add", "--team", TEAM, "review@successor"],
        None,
    )
    .await;
    let successor = replacement["result"]["added"][0]["member_id"]
        .as_str()
        .unwrap();
    assert_eq!(replacement["result"]["added"][0]["pane_id"], SUCCESSOR_PANE);
    release.send(()).unwrap();

    await_fixture_native_input(
        &root.join("worker.stderr.log"),
        "delivery_invalid_transition",
    )
    .await;
    let capture = root.join("home/native-input");
    let outbound = "One Message for the replacement seat.";
    let inbound = "One Message for the coordinator.";
    tokio::select! {
        biased;
        status = worker.wait() => panic!("the Worker exited after one rejected Bind: {status:?}"),
        () = async {
            let shown = successful_member(&fixture, binary, SUCCESSOR_PANE, &["member", "show"], None).await;
            assert_eq!(shown["result"]["contexts"][0]["actor"]["member_id"], successor);
            for (pane, recipient, body) in [(PANE, successor, outbound), (SUCCESSOR_PANE, "leader", inbound)] {
                successful_member(&fixture, binary, pane, &["message", "write", "member", recipient, "--team", TEAM], Some(body)).await;
                await_fixture_native_input(&capture, body).await;
            }
        } => {}
    }
    let input = std::fs::read_to_string(&capture).unwrap();
    assert_eq!(input.matches(outbound).count(), 1);
    assert_eq!(input.matches(inbound).count(), 1);
    assert!(!input.contains(rejected_body));
    assert!(
        !std::fs::read_to_string(&old_input)
            .unwrap_or_default()
            .contains(rejected_body)
    );
    assert_eq!(*trace.admission_requests.lock().unwrap(), [BIND_DELIVERY]);
    let notices = lifecycle
        .load_run(&run)
        .await
        .unwrap()
        .unwrap()
        .cancellation_notice_summaries();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].state, "binding_changed");
    let diagnostics = std::fs::read_to_string(root.join("worker.stderr.log")).unwrap();
    let refused = diagnostics
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|entry| entry["reason"] == "delivery_invalid_transition")
        .unwrap();
    assert_eq!(refused["delivery_id"], notices[0].delivery_id);
    assert_eq!(refused["stage"], "bind_session");
    assert_eq!(refused["purpose"], "DELIVERY_PURPOSE_TASK_CANCELLATION");

    stop(&mut worker).await;
    native.process.kill().await.unwrap();
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[ignore = "requires AZAMI_TEST_DIRECT_LEGACY_WORKER pointing to the installed older binary"]
async fn current_worker_delivers_on_the_previous_server() {
    let old = PathBuf::from(std::env::var_os("AZAMI_TEST_DIRECT_LEGACY_WORKER").unwrap());
    let fixture = Fixture::start_with_database(&old, false, None, true).await;
    let capture = fixture.directory.path().join("native-input");
    let mut native = managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&capture)).await;
    let (_foreground, updates) = tokio::sync::watch::channel(native.observation());
    let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, Path::new(CURRENT), herdr).await;
    send_fixture_direct_message(&fixture, &old, "New Worker on the previous Server").await;
    await_fixture_native_input(&capture, "New Worker on the previous Server").await;

    let current = Path::new(CURRENT);
    let sent_args = ["message", "list", "--team", TEAM];
    let recorded_count = || async {
        let list = successful_member(&fixture, current, PANE, &sent_args, None).await;
        list["messages"].as_array().unwrap().len()
    };
    let before = recorded_count().await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_all();
    let (status, refusal) = fixture
        .invoke_from(
            current,
            PANE,
            &["message", "write", "member", "id=reviewer", "--team", TEAM],
            Some("Do not downgrade an exact recipient to a selector."),
            false,
        )
        .await;
    let calls = trace.take_all();
    assert!(calls.contains(&HANDSHAKE), "{calls:?}");
    assert!(!calls.contains(&PREPARE_ENTRY), "{calls:?}");
    assert!(!calls.contains(&EXECUTE_ENTRY), "{calls:?}");
    assert_eq!(status.code(), Some(13), "{refusal}");
    assert_eq!(refusal["code"], "client_protocol_incompatible", "{refusal}");
    assert!(
        refusal["message"]
            .as_str()
            .unwrap()
            .contains("update the Server"),
        "{refusal}"
    );
    assert_eq!(recorded_count().await, before);
    send_fixture_direct_message(&fixture, current, "New CLI with an ordinary recipient").await;
    await_fixture_native_input(&capture, "New CLI with an ordinary recipient").await;

    stop(&mut worker).await;
    native.process.kill().await.unwrap();
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn worker_started_before_herdr_can_seat_and_deliver() {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start(binary, false).await;
    let root = fixture.directory.path().to_owned();
    let capture = root.join("home/native-input");
    std::fs::write(root.join("native-delivery-windows"), b"").unwrap();
    fixture.restart(binary).await;
    let mut peer = managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&capture)).await;
    let (_foreground, updates) = tokio::sync::watch::channel(peer.observation());
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    register_worker(&fixture).await;

    let worker_ready = async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let receipt = root.join("runtime/azami-hooks/receipt.sock");
        receipt_socket::wait_for_listener(&receipt, deadline)
            .await
            .expect("Worker must open its receipt listener before Herdr starts");
        assert!(!fixture.socket.exists());
        assert!(fixture_seating_view(&fixture).await.is_none());
    };
    let (mut worker, seats, herdr) = {
        let start = start_worker(&fixture, binary, &operator);
        tokio::pin!(start);
        tokio::select! {
            _ = &mut start => panic!("Worker observed Herdr seats before the socket opened"),
            () = worker_ready => {}
        }
        let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
        let (worker, seats) = start.await;
        (worker, seats, herdr)
    };
    let client = fixture_worker_client(&fixture);
    let launch = azami_cli::enrolled_create_source((PANE, SESSION), &"entry-compat").unwrap();
    start_fixture_team_with(&client, seats, Some(launch)).await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "list", "--team", TEAM],
        None,
    )
    .await;
    let body = "The Worker started before the terminal adapter.";
    send_fixture_direct_message(&fixture, binary, body).await;
    await_fixture_native_input(&capture, body).await;

    stop(&mut worker).await;
    peer.process.kill().await.unwrap();
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn joined_worker_and_server_deliver_to_native_claude_and_codex() {
    let current = Path::new(CURRENT);
    let body = "The joined Worker sent the whole body on the native route.";
    for (provider, route, lose_reply, drop_from_queue) in [
        ("claude", "session_socket", false, false),
        ("codex", "session_queue", false, false),
        ("codex", "session_queue", true, false),
        ("codex", "session_queue", false, true),
    ] {
        let mut fixture = Fixture::start_with_database(current, false, None, lose_reply).await;
        let root = fixture.directory.path();
        let log = root.join("native-delivery-server.log");
        let capture = root.join("home/native-input");
        std::fs::write(root.join("native-delivery-windows"), b"").unwrap();
        if lose_reply {
            std::fs::write(root.join("home/lose-native-reply"), b"").unwrap();
        }
        if provider == "codex" {
            std::fs::write(root.join("home/track-reviewer-queue"), b"").unwrap();
            std::fs::write(
                root.join("fixture-leader-session"),
                "b7f50e36-032b-4f94-ac73-5fafe2712690",
            )
            .unwrap();
        }
        std::fs::write(&log, b"").unwrap();
        fixture.restart(current).await;

        let mut native = if provider == "claude" {
            Some(managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&capture)).await)
        } else {
            install_fixture_codex(fixture.directory.path());
            None
        };
        let observations = native
            .as_ref()
            .map(|peer| tokio::sync::watch::channel(peer.observation()));
        let herdr = start_fake_herdr_with_reviewer_and_process(
            &fixture.socket,
            "fixture",
            REVIEW_SESSION,
            observations.as_ref().map(|(_, receiver)| receiver.clone()),
        );
        let (mut fixture, mut worker, herdr) = seat_fixture(fixture, current, herdr).await;
        let timing_send = std::time::Instant::now();
        let sent = send_fixture_direct_message(&fixture, current, body).await;
        let timing_exit = timing_send.elapsed().as_micros();
        await_fixture_native_input(&capture, body).await;
        if std::env::var_os("AZAMI_TEST_SAMPLE_RECONNECT").is_some() {
            println!(
                "direct_sample,{provider},{lose_reply},{drop_from_queue},{timing_exit},{}",
                timing_send.elapsed().as_micros()
            );
        }
        let sender = sent["result"]["source_member_id"].as_str().unwrap();
        let reply_command = format!("azami message write member id='{sender}'");
        let input = std::fs::read_to_string(&capture).unwrap();
        assert!(input.contains(&reply_command), "{input}");
        assert!(
            !input.contains(&format!("{reply_command} --team")),
            "{input}"
        );
        let command = sent["result"]["command_id"].as_str().unwrap();
        let message_id = format!("message:{command}");
        let delivery_id = format!("delivery:{message_id}");
        let notice_id = format!("non-delivery:{delivery_id}");
        let list = ["message", "list", "--team", TEAM];
        if provider == "codex" && !lose_reply {
            timeout(Duration::from_secs(10), async {
                loop {
                    let sent = successful_member(&fixture, current, PANE, &list, None).await;
                    let row = &sent["messages"][0];
                    if row["reason"] == "codex_queued" {
                        assert_eq!(row["message_id"], message_id);
                        assert_eq!(row["delivery_stage"], "waiting", "{sent}");
                        break;
                    }
                    sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("the sent list should show that Codex is waiting to pick up the Message");
            let output = fixture_command(fixture.directory.path(), current)
                .env_remove(azami_config::CLIENT_TOKEN_ENV)
                .env("HERDR_PANE_ID", PANE)
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
                .args(["--lang", "en"])
                .args(list)
                .output()
                .await
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let stdout = String::from_utf8(output.stdout).unwrap();
            assert!(stdout.contains("Accepted into the Codex queue"), "{stdout}");
            assert!(
                stdout.contains("Waiting for the conversation to start reading it"),
                "{stdout}"
            );
            if !drop_from_queue {
                await_fixture_native_input(
                    &fixture
                        .directory
                        .path()
                        .join("home/reconciled-native-queue"),
                    &delivery_id,
                )
                .await;
            }
            assert!(
                !std::fs::read_to_string(&capture)
                    .unwrap()
                    .contains(&notice_id)
            );
            std::fs::remove_file(fixture.directory.path().join("home/reviewer-queue")).unwrap();
        }
        if provider == "codex" && !drop_from_queue {
            let root = fixture.directory.path();
            let input = std::fs::read_to_string(&capture).unwrap();
            let queue: serde_json::Value =
                serde_json::from_str(input.lines().next().unwrap()).unwrap();
            let codex_home = root.join("home/.codex");
            std::fs::create_dir(&codex_home).unwrap();
            let hook = serde_json::json!({
                "hook_event_name": "UserPromptSubmit",
                "session_id": queue["params"]["threadId"],
                "turn_id": "started-turn",
                "prompt": queue["params"]["input"][0]["text"],
            });
            let outer_config = root.join("outer-claude");
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(outer_config.join("sessions"))
                .unwrap();
            let mut process = fixture_command(root, Path::new("/bin/sh"))
                .env("CLAUDE_CONFIG_DIR", outer_config)
                .args([
                    "-c",
                    r#"printf '{"pid":%s,"sessionId":"outer-claude"}\n' "$$" > "$CLAUDE_CONFIG_DIR/sessions/$$.json" || exit
                    "$@"
                    status=$?
                    exit "$status""#,
                    "registered-claude-fixture",
                ])
                .arg(current)
                .args(["hook-receipt", "--worker-socket"])
                .arg(root.join("runtime/azami-hooks/receipt.sock"))
                .arg("--codex-home")
                .arg(codex_home)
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
            let output = process.wait_with_output().await.unwrap();
            assert!(
                output.status.success() && output.stderr.is_empty(),
                "{output:?}"
            );
            if lose_reply {
                std::fs::write(root.join("home/drop-native-reply"), b"").unwrap();
            }
        }
        timeout(Duration::from_secs(10), async {
            loop {
                let logs = std::fs::read_to_string(&log).unwrap();
                if logs
                    .lines()
                    .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                    .any(|entry| {
                        let fields = &entry["fields"];
                        if provider == "codex" && !drop_from_queue {
                            fields["event"] == "direct_delivery_started"
                                && fields["delivery_id"] == delivery_id
                        } else {
                            fields["event"] == "direct_delivery_outcome"
                                && fields["route"] == route
                                && fields["handed_off"] == !drop_from_queue
                                && fields["delivery_id"] == delivery_id
                        }
                    })
                {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Server should record the {route} outcome: {}",
                std::fs::read_to_string(&log).unwrap()
            )
        });
        let delivery = successful_member(
            &fixture,
            current,
            PANE,
            &["message", "write", "--team", TEAM, "--command-id", command],
            None,
        )
        .await;
        assert_eq!(
            delivery["result"]["notice_state"],
            if drop_from_queue {
                "pending"
            } else {
                "received"
            }
        );
        assert_eq!(
            delivery["result"]["delivery_stage"],
            if drop_from_queue {
                "waiting"
            } else if provider == "codex" {
                "started"
            } else {
                "handed_off"
            }
        );
        if drop_from_queue {
            assert_eq!(delivery["result"]["notice_reason"], "codex_queued");
        } else {
            assert!(delivery["result"]["notice_reason"].is_null());
        }
        if provider == "codex" {
            let sent = successful_member(&fixture, current, PANE, &list, None).await;
            let row = &sent["messages"][0];
            assert_eq!(row["message_id"], message_id);
            assert_eq!(
                row["delivery_stage"],
                if drop_from_queue {
                    "waiting"
                } else {
                    "started"
                }
            );
            if drop_from_queue {
                assert_eq!(row["reason"], "codex_queued");
                let storage = azami_storage::Storage::connect(&fixture.database_url)
                    .await
                    .unwrap();
                assert_eq!(
                    azami_storage::test_fixtures::fixture_direct_message_notice_count(
                        &storage,
                        &delivery_id,
                    )
                    .await
                    .unwrap(),
                    0,
                    "an accepted queue entry has no expiry notice before its deadline"
                );
            } else {
                assert_ne!(row["reason"], "codex_queued");
            }
            let inputs: Vec<serde_json::Value> = std::fs::read_to_string(&capture)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(
                inputs
                    .iter()
                    .filter(|input| input["params"]["clientUserMessageId"] == delivery_id)
                    .count(),
                1
            );
            assert_eq!(
                inputs
                    .iter()
                    .filter(|input| input["params"]["clientUserMessageId"] == notice_id)
                    .count(),
                0
            );
        }
        if provider == "claude" {
            let read = fixture_command(fixture.directory.path(), current)
                .env_remove(azami_config::CLIENT_TOKEN_ENV)
                .env("HERDR_PANE_ID", REVIEW_PANE)
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
                .args(["message", "read", &message_id, "--team", TEAM])
                .output()
                .await
                .unwrap();
            assert!(read.status.success(), "{read:?}");
            let stdout = String::from_utf8(read.stdout).unwrap();
            assert!(stdout.lines().any(|line| line == reply_command), "{stdout}");
            assert!(stdout.contains(body), "{stdout}");
            let sent_read = fixture_command(fixture.directory.path(), current)
                .env_remove(azami_config::CLIENT_TOKEN_ENV)
                .env("HERDR_PANE_ID", PANE)
                .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
                .args([
                    "--lang",
                    "en",
                    "message",
                    "read",
                    &message_id,
                    "--team",
                    TEAM,
                ])
                .output()
                .await
                .unwrap();
            assert!(sent_read.status.success(), "{sent_read:?}");
            let sent_text = String::from_utf8(sent_read.stdout).unwrap();
            let sender_label = azami_formation::ShortReference::from_member_id(sender)
                .map_or_else(|| sender.to_owned(), |reference| reference.to_string());
            assert!(
                sent_text.starts_with(&format!("From {TEAM} / {sender_label}\n")),
                "{sent_text}"
            );
            assert!(sent_text.ends_with(&format!("{body}\n")), "{sent_text}");
            let reply = successful_member(
                &fixture,
                current,
                REVIEW_PANE,
                &[
                    "message",
                    "write",
                    "member",
                    &format!("id={sender}"),
                    "--team",
                    TEAM,
                ],
                Some("Reply to the original sender"),
            )
            .await;
            assert_eq!(reply["result"]["recipient_member_id"], sender);
        }
        stop(&mut worker).await;
        if lose_reply {
            assert_eq!(
                std::fs::read_to_string(&capture).unwrap().lines().count(),
                1
            );
            assert_eq!(
                fixture
                    .trace
                    .as_ref()
                    .unwrap()
                    .take()
                    .into_iter()
                    .filter(|path| *path == "WorkerService/RecordDeliveryReceipt")
                    .count(),
                1
            );
        }
        if let Some(peer) = &mut native {
            peer.process.kill().await.unwrap();
        }
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn worker_history_confirmation_with_lost_commit_ack_withdraws_remote_notice() {
    check_unconfirmed_queue_input(QueueFailure::LostReply, true).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn worker_delivers_one_unknown_notice_to_sender_after_lost_queue_reply() {
    check_unconfirmed_queue_input(QueueFailure::LostReply, false).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn worker_delivers_one_unknown_notice_to_sender_after_codex_internal_error() {
    check_unconfirmed_queue_input(QueueFailure::InternalError, false).await;
}

#[cfg(feature = "bundled-herdr")]
enum QueueFailure {
    LostReply,
    /// Codex can report this after it stores the input.
    InternalError,
}

#[cfg(feature = "bundled-herdr")]
async fn check_unconfirmed_queue_input(failure: QueueFailure, withdraw_notice: bool) {
    let binary = Path::new(CURRENT);
    let mut fixture = Fixture::start(binary, false).await;
    let root = fixture.directory.path().to_owned();
    let outcome_marker = root.join("lose-direct-outcome-ack");
    let log = root.join("native-delivery-server.log");
    for file in [
        &outcome_marker,
        &log,
        &root.join("native-delivery-windows"),
        &root.join("home/track-reviewer-queue"),
        &root.join("home/hide-reviewer-queue"),
    ] {
        std::fs::write(file, b"").unwrap();
    }
    let failure_markers = match failure {
        QueueFailure::LostReply => &["lose-native-reply", "drop-native-reply"][..],
        QueueFailure::InternalError => &["fail-reviewer-queue"],
    };
    for marker in failure_markers {
        std::fs::write(root.join("home").join(marker), b"").unwrap();
    }
    std::fs::write(
        root.join("fixture-leader-session"),
        "b7f50e36-032b-4f94-ac73-5fafe2712690",
    )
    .unwrap();
    fixture.restart(binary).await;
    install_fixture_codex(&root);
    let herdr = start_fake_herdr_with_reviewer_and_process(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        None,
    );
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    let body = "Codex picked this up without emitting a start receipt.";
    let sent = send_fixture_direct_message(&fixture, binary, body).await;
    let message = format!("message:{}", sent["result"]["command_id"].as_str().unwrap());
    let delivery = format!("delivery:{message}");
    let notice = format!("non-delivery:{delivery}");
    let original_sender = sent["result"]["source_member_id"].as_str().unwrap();
    let capture = root.join("home/native-input");
    await_fixture_native_input(&capture, body).await;

    if !withdraw_notice {
        if matches!(failure, QueueFailure::LostReply) {
            std::fs::remove_file(root.join("home/lose-native-reply")).unwrap();
        }
        await_fixture_native_input(&capture, &notice).await;
        let sent = successful_member(
            &fixture,
            binary,
            PANE,
            &["message", "list", "--team", TEAM],
            None,
        )
        .await;
        assert_eq!(sent["messages"][0]["message_id"], message);
        assert_eq!(sent["messages"][0]["delivery_stage"], "unknown");

        stop(&mut worker).await;
        let inputs = std::fs::read_to_string(&capture).unwrap();
        let inputs: Vec<serde_json::Value> = inputs
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let matching = |id: &str| {
            inputs
                .iter()
                .filter(|input| input["params"]["clientUserMessageId"] == id)
                .collect::<Vec<_>>()
        };
        assert_eq!(matching(&delivery).len(), 1);
        let notices = matching(&notice);
        assert_eq!(notices.len(), 1, "the sender receives exactly one notice");
        assert_eq!(
            notices[0]["params"]["threadId"],
            "b7f50e36-032b-4f94-ac73-5fafe2712690"
        );
        stop(&mut fixture.server).await;
        herdr.abort();
        return;
    }

    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let enrollment = enrolled_worker::seed(&fixture.database_url, &fixture.origin).await;
    let sender = Client::new(
        &fixture.origin,
        4_000,
        Credential::Worker(enrollment.credential),
    )
    .unwrap()
    .with_delivery_offers()
    .with_direct_delivery()
    .connect_input_worker(
        WorkerHandshake {
            heartbeat_interval_ms: 500,
            ..Default::default()
        },
        true,
    )
    .await
    .unwrap();
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let seat = azami_formation::SeatBinding {
        node_id: enrollment.node_id,
        pane_id: "remote-notice-pane".into(),
        session_id: "remote-notice-session".into(),
        window_id: Some("remote-notice-window".into()),
    };
    azami_storage::test_fixtures::place_direct_notice_sender(
        &storage,
        TEAM,
        original_sender,
        &seat,
    )
    .await
    .unwrap();
    sender
        .report_observations(
            1,
            WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: seat.pane_id.clone(),
                    window_id: seat.window_id.clone(),
                    session: ObservedSession {
                        session_id: seat.session_id,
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

    // The queue reply and queue listing were both unavailable, so the original
    // attempt remains eligible for read-only history recovery after restart.
    let mut notices = sender.subscribe_deliveries().await.unwrap();
    let receive_notice = async |stream: &mut azami_client::DeliverySubscription| {
        timeout(Duration::from_secs(10), async {
            loop {
                let offer = stream.receive().await.unwrap().unwrap();
                if offer.delivery_id == notice {
                    return offer;
                }
            }
        })
        .await
        .unwrap()
    };
    let offer = receive_notice(&mut notices).await;
    assert_eq!(offer.pane_id, seat.pane_id);
    assert_eq!(
        offer.action.as_known(),
        Some(azami_client::DeliveryAction::DirectHandOff)
    );
    stop(&mut worker).await;

    let delivery_events = || {
        std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|entry| entry["fields"]["delivery_id"] == delivery)
            .filter_map(|entry| entry["fields"]["event"].as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let prior_events = delivery_events().len();
    let (_daemon_socket, daemon) =
        fixture_codex_history_socket(&root, delivery.clone(), None).await;
    std::fs::write(&outcome_marker, &delivery).unwrap();
    let counts = azami_storage::test_fixtures::direct_delivery_row_counts(&storage)
        .await
        .unwrap();
    let (mut worker, _) = start_worker(&fixture, binary, &operator).await;
    let withdraw = receive_notice(&mut notices).await;
    assert_eq!(
        withdraw.action.as_known(),
        Some(azami_client::DeliveryAction::WithdrawDirect)
    );
    assert!(
        !outcome_marker.exists(),
        "the outcome commit acknowledgement was dropped"
    );
    assert!(
        timeout(Duration::from_millis(150), notices.receive())
            .await
            .is_err()
    );
    assert_eq!(
        &delivery_events()[prior_events..],
        [
            "direct_delivery_commit_recovered",
            "direct_delivery_outcome"
        ],
    );
    assert_eq!(
        std::fs::read_to_string(&capture).unwrap().lines().count(),
        1
    );
    assert_eq!(
        azami_storage::test_fixtures::direct_delivery_row_counts(&storage)
            .await
            .unwrap(),
        counts
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    daemon.abort();
    herdr.abort();
}

#[cfg(feature = "bundled-herdr")]
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn explicit_remote_codex_does_not_send_to_the_shared_app_server() {
    use azami_formation::{DeliveryDeferralReason, RunTransition};

    let binary = Path::new(CURRENT);
    let fixture = Fixture::start_with_database(binary, false, None, true).await;
    let root = fixture.directory.path();
    std::fs::write(root.join("native-delivery-windows"), "").unwrap();
    let pid_file = root.join("fixture-review-codex-pid");
    let external = root.join("remote.sock");
    let _external_listener = UnixListener::bind(&external).unwrap();
    let mut remote = Command::new("/bin/sh")
        .args(["-c", "read -r unused", "codex", "--remote"])
        .arg(format!("unix://{}", external.display()))
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    std::fs::write(&pid_file, remote.id().unwrap().to_string()).unwrap();

    install_fixture_codex(root);
    let input = root.join("shared-codex-input");
    let (_socket, shared) =
        fixture_codex_history_socket(root, String::new(), Some(input.clone())).await;
    let herdr = start_fake_herdr(&fixture.socket);
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();

    successful_member(&fixture, binary, PANE, CREATE, None).await;
    timeout(Duration::from_secs(10), async {
        loop {
            if history(&storage).await.iter().any(|row| {
                matches!(&row.entry.event.transition,
                    RunTransition::DeferDelivery {
                        delivery, reason: DeliveryDeferralReason::NoEligibleNativeRoute, ..
                    } if delivery.0 == "delivery:matrix-task"
                )
            }) {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the explicit remote leaves the Task pending");
    assert!(
        !input.exists(),
        "the same thread on the shared daemon received input"
    );

    assert!(!fixture.directory.path().join("home/native-input").exists());

    // Herdr now observes an ordinary Codex. The same pending Task can recover.
    std::fs::remove_file(pid_file).unwrap();
    remote.kill().await.unwrap();
    await_fixture_native_input(&input, "Read the fixture").await;
    let shared_input = std::fs::read_to_string(input).unwrap();
    assert_eq!(shared_input.lines().count(), 1, "{shared_input}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(shared_input.trim()).unwrap()["params"]["threadId"],
        REVIEW_SESSION
    );

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    shared.abort();
    herdr.abort();
}

#[cfg(feature = "bundled-herdr")]
struct FixtureSocketPath(PathBuf);

#[cfg(feature = "bundled-herdr")]
impl Drop for FixtureSocketPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(feature = "bundled-herdr")]
async fn fixture_codex_history_socket(
    root: &Path,
    delivery: String,
    capture: Option<PathBuf>,
) -> (FixtureSocketPath, tokio::task::JoinHandle<()>) {
    use futures_util::{SinkExt as _, StreamExt as _};
    use serde_json::{Value, json};
    use tokio_tungstenite::tungstenite::Message;

    let alias = root.join("home/.codex/app-server-control/app-server-control.sock");
    std::fs::create_dir_all(alias.parent().unwrap()).unwrap();
    let endpoint = azami_worker::native_input::codex_protected_socket_path(&alias).unwrap();
    match std::fs::DirBuilder::new()
        .mode(0o700)
        .create(endpoint.parent().unwrap())
    {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => panic!("prepare the fixture socket directory: {error}"),
    }
    let listener = UnixListener::bind(&endpoint).unwrap();
    let path = FixtureSocketPath(endpoint);
    std::os::unix::fs::symlink(&path.0, &alias).unwrap();
    let daemon = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let delivery = delivery.clone();
            let capture = capture.clone();
            tokio::spawn(async move {
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                while let Some(Ok(Message::Text(text))) = socket.next().await {
                    let request: Value = serde_json::from_str(&text).unwrap();
                    let result = match request["method"].as_str().unwrap() {
                        "initialize" => json!({}),
                        "initialized" => continue,
                        "thread/read" => json!({"thread": {
                            "id": request["params"]["threadId"], "status": {"type": "idle"}
                        }}),
                        "thread/queue/add" if capture.is_some() => {
                            use std::io::Write as _;
                            let mut input = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(capture.as_ref().unwrap())
                                .unwrap();
                            writeln!(input, "{text}").unwrap();
                            json!({})
                        }
                        "thread/queue/list" => json!({"data": []}),
                        "thread/turns/list" => {
                            assert_eq!(request["params"]["threadId"], REVIEW_SESSION);
                            json!({"data":[{"itemsView":"summary","items":[
                                {"type":"userMessage","clientId":delivery}
                            ]}],"nextCursor":null})
                        }
                        method => panic!("unexpected history fixture RPC {method}"),
                    };
                    socket
                        .send(Message::Text(
                            json!({"id":request["id"],"result":result})
                                .to_string()
                                .into(),
                        ))
                        .await
                        .unwrap();
                }
            });
        }
    });
    (path, daemon)
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn busy_codex_window_does_not_delay_a_message_to_another_window() {
    let binary = Path::new(CURRENT);
    let fixture = Fixture::start_with_database(binary, false, None, true).await;
    let root = fixture.directory.path();
    std::fs::write(root.join("native-delivery-windows"), "").unwrap();
    std::fs::write(
        root.join("fixture-leader-session"),
        "b7f50e36-032b-4f94-ac73-5fafe2712690",
    )
    .unwrap();
    let busy = root.join("home/reviewer-busy");
    std::fs::write(&busy, "").unwrap();
    let capture = root.join("home/native-input");
    install_fixture_codex(root);
    let herdr = start_fake_herdr_with_reviewer_and_process(
        &fixture.socket,
        "fixture",
        REVIEW_SESSION,
        None,
    );
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;

    let body = |index| format!("Message for the busy reviewer, number {index:02}.");
    send_fixture_direct_message(&fixture, binary, &body(1)).await;
    await_fixture_native_input(&capture, &body(1)).await;
    assert!(
        std::fs::read_to_string(&capture)
            .unwrap()
            .contains("turn/steer")
    );
    for index in 2..=22 {
        send_fixture_direct_message(&fixture, binary, &body(index)).await;
    }

    let independent = "Message for the independent window.";
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["message", "write", "member", "leader", "--team", TEAM],
        Some(independent),
    )
    .await;
    await_fixture_native_input(&capture, independent).await;
    let while_busy = std::fs::read_to_string(&capture).unwrap();
    assert!(
        while_busy
            .lines()
            .any(|line| { line.contains("thread/queue/add") && line.contains(independent) })
    );
    for line in while_busy.lines() {
        let request: serde_json::Value = serde_json::from_str(line).unwrap();
        if request["method"] != "thread/queue/add" {
            continue;
        }
        let params = &request["params"];
        let notification = params["clientUserMessageId"]
            .as_str()
            .is_some_and(|id| id.starts_with("non-delivery:"));
        assert!(
            notification || !line.contains("busy reviewer"),
            "a busy-window Message was queued instead of steered: {line}"
        );
    }

    timeout(Duration::from_secs(12), async {
        loop {
            let captures = std::fs::read_to_string(&capture).unwrap();
            let steered: Vec<_> = captures
                .lines()
                .filter(|line| line.contains("turn/steer") && line.contains("busy reviewer"))
                .collect();
            if steered.len() >= 22 {
                assert_eq!(steered.len(), 22);
                for index in 1..=22 {
                    assert_eq!(
                        steered
                            .iter()
                            .filter(|line| line.contains(&body(index)))
                            .count(),
                        1
                    );
                }
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("all 22 Messages reached the still-active window");
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

async fn send_fixture_direct_message(
    fixture: &Fixture,
    cli: &Path,
    body: &str,
) -> serde_json::Value {
    successful_member(
        fixture,
        cli,
        PANE,
        &["message", "write", "member", "reviewer", "--team", TEAM],
        Some(body),
    )
    .await
}

async fn await_fixture_native_input(capture: &Path, body: &str) {
    timeout(Duration::from_secs(12), async {
        loop {
            if std::fs::read_to_string(capture).is_ok_and(|input| input.contains(body)) {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("native peer received the whole Message body");
}

#[tokio::test]
async fn codex_fixture_exits_when_its_home_is_removed_while_withholding_a_reply() {
    let (directory, child, _input) = codex_fixture_withheld_reply().await;
    directory.close().unwrap();
    assert_fixture_codex_exits(child).await;
}

#[tokio::test]
async fn codex_fixture_exits_on_parent_pipe_eof_while_withholding_a_reply() {
    let (directory, child, input) = codex_fixture_withheld_reply().await;
    drop(input);
    assert_fixture_codex_exits(child).await;
    assert!(directory.path().join("home/lose-native-reply").is_file());
}

async fn codex_fixture_withheld_reply() -> (TempDir, Child, tokio::process::ChildStdin) {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path().join("home");
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("lose-native-reply"), "").unwrap();
    install_fixture_codex(directory.path());
    let mut child = Command::new(directory.path().join("native-bin/codex"))
        .args(["app-server", "--stdio"])
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input
        .write_all(
            concat!(
                "{\"method\":\"initialize\"}\n",
                "{\"method\":\"initialized\"}\n",
                "{\"method\":\"thread/queue/add\",\"threadId\":\"6e688cde-8d18-440c-9a85-b77809b99a24\",\"text\":\"fixture reply withheld\"}\n",
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    timeout(Duration::from_secs(12), async {
        while !home.join("hold-reply-ready").is_file() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("replacement fixture ready to watch for EOF");
    assert!(
        std::fs::read_to_string(home.join("native-input"))
            .unwrap()
            .contains("fixture reply withheld")
    );

    (directory, child, input)
}

async fn assert_fixture_codex_exits(mut child: Child) {
    let status = timeout(Duration::from_secs(2), child.wait())
        .await
        .expect("fake Codex should exit when the fixture or its input is gone")
        .unwrap();
    assert!(status.success(), "{status}");
}

#[test]
fn withheld_native_reply_fixture() {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::io::Read as _;

    let Some(home) = std::env::var_os("AZAMI_TEST_HELD_REPLY_HOME").map(PathBuf::from) else {
        return;
    };
    let input = std::io::stdin();
    let mut descriptors = [PollFd::new(&input, PollFlags::IN)];
    std::fs::write(home.join("hold-reply-ready"), []).unwrap();
    let tick = Timespec {
        tv_sec: 0,
        tv_nsec: 10_000_000,
    };
    while home.join("lose-native-reply").is_file() && !home.join("drop-native-reply").exists() {
        if rustix::io::retry_on_intr(|| poll(&mut descriptors, Some(&tick))).unwrap() != 0
            && input.lock().read(&mut [0; 4096]).unwrap() == 0
        {
            break;
        }
    }
}

fn install_fixture_codex(root: &Path) {
    let bin = root.join("native-bin");
    std::fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(std::env::current_exe().unwrap(), bin.join("hold-reply")).unwrap();
    let script = bin.join("codex");
    executable_fixture::write_executable(
        &script,
        r#"#!/bin/sh
set -eu
case "$*" in
  "queue --help")
    printf '%s\n' '--thread --message'
    ;;
  "app-server --stdio")
    IFS= read -r initialize
    case "$initialize" in *'"method":"initialize"'*) ;; *) exit 1 ;; esac
    printf '%s\n' '{"id":1,"result":{}}'
    IFS= read -r initialized
    case "$initialized" in *'"method":"initialized"'*) ;; *) exit 1 ;; esac
    IFS= read -r queue
    case "$queue" in
      *'"threadId":"6e688cde-8d18-440c-9a85-b77809b99a24"'*) thread=6e688cde-8d18-440c-9a85-b77809b99a24 ;;
      *'"threadId":"b7f50e36-032b-4f94-ac73-5fafe2712690"'*) thread=b7f50e36-032b-4f94-ac73-5fafe2712690 ;;
      *) exit 1 ;;
    esac
    case "$queue" in
      *'"method":"thread/turns/list"'*)
        if [ "$thread" = 6e688cde-8d18-440c-9a85-b77809b99a24 ] && [ -f "$HOME/reviewer-busy" ]; then
          printf '%s\n' '{"id":3,"result":{"data":[{"id":"busy-turn","status":"inProgress"}]}}'
          IFS= read -r steer
          case "$steer" in *'"method":"turn/steer"'*'"expectedTurnId":"busy-turn"'*) ;; *) exit 1 ;; esac
          printf '%s\n' "$steer" >> "$HOME/native-input"
          printf '%s\n' '{"id":4,"result":{"turnId":"busy-turn"}}'
          exit 0
        fi
        printf '%s\n' '{"id":3,"result":{"data":[]}}'
        IFS= read -r queue
        ;;
      *'"method":"thread/queue/list"'*)
        if [ "$thread" = 6e688cde-8d18-440c-9a85-b77809b99a24 ] && [ ! -f "$HOME/hide-reviewer-queue" ] && [ -f "$HOME/reviewer-queue" ] && IFS= read -r queued < "$HOME/reviewer-queue"; then
          printf '%s\n' "$queued" >> "$HOME/reconciled-native-queue"
          printf '{"id":3,"result":{"data":[{"clientUserMessageId":"%s","input":[]}]}}\n' "$queued"
          exit 0
        fi
        printf '%s\n' '{"id":3,"result":{"data":[]}}'
        IFS= read -r history
        status=idle
        if [ -f "$HOME/reviewer-busy" ]; then status=active; fi
        case "$history" in
          *'"method":"thread/turns/list"'*)
            printf '%s\n' '{"id":4,"result":{"data":[],"nextCursor":null}}'
            IFS= read -r history
            case "$history" in *'"method":"thread/read"'*'"includeTurns":false'*) ;; *) exit 1 ;; esac
            printf '{"id":5,"result":{"thread":{"id":"%s","status":{"type":"%s"}}}}\n' "$thread" "$status"
            queue_id=6
            ;;
          *'"method":"thread/read"'*'"includeTurns":true'*)
            printf '{"id":4,"result":{"thread":{"id":"%s","status":{"type":"%s"},"turns":[]}}}\n' "$thread" "$status"
            queue_id=5
            ;;
          *) exit 1 ;;
        esac
        IFS= read -r queue
        case "$queue" in *'"method":"thread/queue/list"'*) ;; *) exit 1 ;; esac
        printf '{"id":%s,"result":{"data":[]}}\n' "$queue_id"
        IFS= read -r queue || exit 0
        ;;
    esac
    case "$queue" in
      *'"method":"thread/read"'*'"includeTurns":false'*|*'"includeTurns":false'*'"method":"thread/read"'*)
        status=active
        if [ "$thread" = 6e688cde-8d18-440c-9a85-b77809b99a24 ] && [ -f "$HOME/track-reviewer-queue" ]; then status=idle; fi
        printf '{"id":6,"result":{"thread":{"id":"%s","status":{"type":"%s"}}}}\n' "$thread" "$status"
        IFS= read -r queue || exit 0
        ;;
    esac
    case "$queue" in *'"method":"thread/queue/add"'*"\"threadId\":\"$thread\""*) ;; *) exit 1 ;; esac
    lose_reply=no
    if [ -f "$HOME/lose-native-reply" ]; then lose_reply=yes; fi
    if [ "$thread" = 6e688cde-8d18-440c-9a85-b77809b99a24 ] && [ -f "$HOME/track-reviewer-queue" ]; then
      queued=${queue#*'"clientUserMessageId":"'}
      quote='"'
      printf '%s\n' "${queued%%$quote*}" > "$HOME/reviewer-queue"
    fi
    printf '%s\n' "$queue" >> "$HOME/native-input"
    if [ "$lose_reply" = yes ]; then
      # Replace the fixture process so parent EOF also ends the withheld reply.
      AZAMI_TEST_HELD_REPLY_HOME="$HOME" HOME=/var/empty \
        exec "${0%/*}/hold-reply" --exact withheld_native_reply_fixture >/dev/null
    fi
    if [ "$thread" = 6e688cde-8d18-440c-9a85-b77809b99a24 ] && [ -f "$HOME/fail-reviewer-queue" ]; then
      printf '%s\n' '{"id":2,"error":{"code":-32603,"message":"queued submission operation failed"}}'
      exit 0
    fi
    printf '%s\n' '{"id":2,"result":{}}'
    ;;
  *) exit 1 ;;
esac
"#,
        0o700,
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg(feature = "bundled-herdr")]
async fn connect_managed_claude(fixture: &Fixture) -> tokio::net::UnixStream {
    let socket = fixture
        .directory
        .path()
        .join("runtime/azami-hooks/claude.sock");
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(peer) = tokio::net::UnixStream::connect(&socket).await {
                break peer;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Worker relay socket")
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn managed_claude_live_parent_can_claim_after_server_replacement() {
    exercise_managed_claude_after_server_replacement(None).await;
}

#[cfg(all(
    any(target_os = "macos", target_os = "linux"),
    feature = "bundled-herdr"
))]
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_managed_claude_live_parent_can_claim_after_server_replacement() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_managed_claude_after_server_replacement(Some(database.url())).await;
}

#[cfg(all(
    any(target_os = "macos", target_os = "linux"),
    feature = "bundled-herdr"
))]
async fn exercise_managed_claude_after_server_replacement(database: Option<&str>) {
    use azami_client::{ManagedClaudePhase, ReportManagedClaudeRequest};
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr, foreground, mut child) =
        managed_claude_fixture(binary, database).await;
    let mut parent = connect_managed_claude(&fixture).await;
    let pid = child.process.id().unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Running, pid)
            .await
            .phase,
        "running"
    );
    fixture.restart(binary).await;
    timeout(Duration::from_secs(10), async {
        loop {
            let view = fixture_seating_view(&fixture).await.unwrap_or_default();
            if view
                .panes
                .iter()
                .any(|pane| pane.pane.pane_id == REVIEW_PANE && pane.binding_revision.is_some())
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Worker observations after Server replacement");

    child.process.kill().await.unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0)
            .await
            .phase,
        "waiting"
    );
    let reserved = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "move", "reviewer", "--fresh", "--team", TEAM],
        None,
    )
    .await;
    assert_eq!(reserved["result"]["phase"], "reserved");
    let claimed = relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0).await;
    assert_eq!(claimed.phase, "claimed");
    assert_eq!(reserved["result"]["command_id"], claimed.command_id);
    let native = claimed.successor_session_id;
    let successor = managed_fixture_child(&fixture, &native).await;
    foreground.send_replace(successor.observation());
    let replacement = serde_json::json!(["herdr:claude", "claude", native]).to_string();
    timeout(Duration::from_secs(5), async {
        loop {
            if fixture_seating_view(&fixture).await.is_some_and(|view| {
                view.panes.iter().any(|pane| {
                    pane.pane.pane_id == REVIEW_PANE
                        && pane.pane.session.session_id == replacement
                        && pane.binding_revision.is_some()
                })
            }) {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("replacement observed at the original terminal");
    let seated = relay_claude_report(
        &mut parent,
        successor.process.id().unwrap(),
        ReportManagedClaudeRequest {
            pane_id: REVIEW_PANE.into(),
            parent_id: "10000000-0000-4000-8000-000000000001".into(),
            session_id: native,
            phase: ManagedClaudePhase::Started.into(),
            command_id: claimed.command_id,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(seated.phase, "seated");
    assert_eq!(seated.role_id, "review");
    assert_ne!(seated.successor_member_id, "reviewer");
    stop(&mut worker).await;
    herdr.abort();
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn managed_claude_lost_parent_keeps_claim_for_inspection_and_retirement() {
    use azami_client::ManagedClaudePhase;
    let binary = Path::new(CURRENT);
    let (fixture, mut worker, herdr, _foreground, mut child) =
        managed_claude_fixture(binary, None).await;
    let mut parent = connect_managed_claude(&fixture).await;
    let pid = child.process.id().unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Running, pid)
            .await
            .phase,
        "running"
    );
    child.process.kill().await.unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0)
            .await
            .phase,
        "waiting"
    );
    let reserved = successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "move", "reviewer", "--fresh", "--team", TEAM],
        None,
    )
    .await;
    let command = reserved["result"]["command_id"].as_str().unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0)
            .await
            .phase,
        "claimed"
    );
    drop(parent);

    let inspected = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "member",
            "move",
            "reviewer",
            "--fresh",
            "--command-id",
            command,
            "--team",
            TEAM,
        ],
        None,
    )
    .await;
    assert_eq!(inspected["result"]["phase"], "claimed");
    assert!(
        inspected["result"]["message"]
            .as_str()
            .unwrap()
            .contains("azami member delete")
    );
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "delete", "reviewer", "--team", TEAM],
        None,
    )
    .await;
    let events = history(
        &azami_storage::Storage::connect(&fixture.database_url)
            .await
            .unwrap(),
    )
    .await;
    assert!(!events.iter().any(|row| matches!(
        row.entry.event.transition,
        azami_formation::RunTransition::ChangeSeat(azami_formation::SeatingChange::Transfer { .. })
    )));
    stop(&mut worker).await;
    herdr.abort();
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn managed_claude_transfer_rejects_an_unexpired_proof_from_the_old_seat() {
    use azami_client::{ManagedClaudePhase, ReadRunStatusRequest, ReportManagedClaudeRequest};

    let binary = Path::new(CURRENT);
    let (fixture, mut worker, herdr, foreground, mut child) =
        managed_claude_fixture(binary, None).await;
    let mut parent = connect_managed_claude(&fixture).await;
    let pid = child.process.id().unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Running, pid)
            .await
            .phase,
        "running"
    );
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap()
    .secret;
    let client = Client::new(&fixture.origin, 4_000, Credential::Worker(credential)).unwrap();
    let old = r#"["herdr:claude","claude","20000000-0000-4000-8000-000000000001"]"#;
    let started = tokio::time::Instant::now();
    let proof = client
        .prepare_formation_entry(PrepareFormationEntryRequest {
            pane_id: REVIEW_PANE.into(),
            session_id: old.into(),
            ..member_show_preparation()
        })
        .await
        .unwrap()
        .unwrap();

    child.process.kill().await.unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0)
            .await
            .phase,
        "waiting"
    );
    successful_member(
        &fixture,
        binary,
        PANE,
        &["member", "move", "reviewer", "--fresh", "--team", TEAM],
        None,
    )
    .await;
    let claim = relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0).await;
    assert_eq!(claim.phase, "claimed");

    let observe = async |expected: &str| {
        timeout(Duration::from_secs(3), async {
            loop {
                let panes = fixture_seating_view(&fixture)
                    .await
                    .unwrap_or_default()
                    .panes;
                if panes.iter().any(|pane| {
                    pane.pane.pane_id == REVIEW_PANE
                        && pane.pane.session.session_id == expected
                        && pane.binding_revision.is_some()
                }) {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("current Worker observation");
    };
    let replacement = format!(
        r#"["herdr:claude","claude","{}"]"#,
        claim.successor_session_id
    );
    let native = claim.successor_session_id;
    let mut successor_child = managed_fixture_child(&fixture, &native).await;
    foreground.send_replace(successor_child.observation());
    observe(&replacement).await;
    let settled = relay_claude_report(
        &mut parent,
        successor_child.process.id().unwrap(),
        ReportManagedClaudeRequest {
            pane_id: REVIEW_PANE.into(),
            parent_id: "10000000-0000-4000-8000-000000000001".into(),
            session_id: native,
            binding_session_id: replacement,
            phase: ManagedClaudePhase::Started.into(),
            command_id: claim.command_id,
            exited_session_id: old.into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(settled.phase, "seated");
    assert_ne!(settled.successor_member_id, "reviewer");
    successor_child.process.kill().await.unwrap();

    let resumed_child = managed_fixture_child(&fixture, MANAGED_REVIEW_SESSION).await;
    foreground.send_replace(resumed_child.observation());
    observe(old).await;
    let error = proof
        .execute(
            ReadRunStatusRequest {
                run_id: TEAM.into(),
                ..Default::default()
            }
            .into(),
        )
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(4), "{error:?}");
    assert!(
        matches!(error, ClientError::MemberCredentialRejected),
        "{error:?}"
    );
    stop(&mut worker).await;
    herdr.abort();
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn managed_claude_rejects_an_unrelated_same_uid_peer() {
    let binary = Path::new(CURRENT);
    let (fixture, mut worker, herdr, _foreground, mut child) =
        managed_claude_fixture(binary, None).await;
    let pid = child.process.id().unwrap();
    let mut other = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "managed_claude_unrelated_peer_entry"])
        .env(
            "AZAMI_FIXTURE_RELAY",
            fixture
                .directory
                .path()
                .join("runtime/azami-hooks/claude.sock"),
        )
        .env("AZAMI_FIXTURE_CHILD_PID", pid.to_string())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    assert!(
        timeout(Duration::from_secs(10), other.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    let mut parent = connect_managed_claude(&fixture).await;
    assert_eq!(
        relay_managed_claude(&mut parent, azami_client::ManagedClaudePhase::Running, pid)
            .await
            .phase,
        "running"
    );
    child.process.kill().await.unwrap();
    stop(&mut worker).await;
    herdr.abort();
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn managed_claude_unrelated_peer_entry() {
    let Ok(path) = std::env::var("AZAMI_FIXTURE_RELAY") else {
        return;
    };
    let pid = std::env::var("AZAMI_FIXTURE_CHILD_PID")
        .unwrap()
        .parse()
        .unwrap();
    let mut peer = tokio::net::UnixStream::connect(path).await.unwrap();
    let reply =
        relay_managed_claude(&mut peer, azami_client::ManagedClaudePhase::Running, pid).await;
    assert_eq!(reply.phase, "unobserved");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn managed_claude_lost_reservation_reply_preserves_the_read_only_lookup() {
    use azami_client::ManagedClaudePhase;
    let binary = Path::new(CURRENT);
    let (fixture, mut worker, herdr, _foreground, mut child) =
        managed_claude_fixture(binary, None).await;
    let mut parent = connect_managed_claude(&fixture).await;
    assert_eq!(
        relay_managed_claude(
            &mut parent,
            ManagedClaudePhase::Running,
            child.process.id().unwrap()
        )
        .await
        .phase,
        "running"
    );
    child.process.kill().await.unwrap();
    assert_eq!(
        relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0)
            .await
            .phase,
        "waiting"
    );

    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let (status, failure) = fixture
        .invoke_from(
            binary,
            PANE,
            &["member", "move", "reviewer", "--fresh", "--team", TEAM],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(9), "{failure}");
    assert_eq!(failure["code"], "client_outcome_unknown");
    let next = failure["next_commands"][0].as_str().unwrap();
    let words = next.split_whitespace().collect::<Vec<_>>();
    assert_eq!(&words[..4], ["azami", "member", "move", "'reviewer'"]);
    assert_eq!(words.len(), 7);
    assert_eq!(words[4], "--fresh");
    let command = words[5]
        .strip_prefix("--command-id=")
        .unwrap()
        .trim_matches('\'');
    assert!(uuid::Uuid::parse_str(command).is_ok(), "{next}");
    assert_eq!(
        words[6].strip_prefix("--team=").unwrap().trim_matches('\''),
        TEAM
    );
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);

    let inspection = [
        "member",
        "move",
        "reviewer",
        "--fresh",
        "--command-id",
        command,
        "--team",
        TEAM,
    ];
    let reserved = successful_member(&fixture, binary, PANE, &inspection, None).await;
    assert_eq!(reserved["result"]["command_id"], command);
    assert_eq!(reserved["result"]["phase"], "reserved");
    let claim = relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0).await;
    assert_eq!(claim.phase, "claimed");
    assert_eq!(claim.command_id, command);
    let still_claimed = successful_member(&fixture, binary, PANE, &inspection, None).await;
    assert_eq!(still_claimed["result"]["phase"], "claimed");
    let second = relay_managed_claude(&mut parent, ManagedClaudePhase::Exited, 0).await;
    assert_eq!(second.phase, "waiting");
    assert!(second.successor_session_id.is_empty());
    stop(&mut worker).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn prepare_short_task_hides_another_assignees_full_id() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let mut create = CREATE.to_vec();
    let command = format!("assign-1234abcd{}", "a".repeat(24));
    create[4] = "leader";
    *create.last_mut().unwrap() = &command;
    successful_member(&fixture, binary, PANE, &create, None).await;

    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap();
    let client = Client::new(
        &fixture.origin,
        4_000,
        Credential::Worker(credential.secret),
    )
    .unwrap();
    let session = fixture_seating_view(&fixture)
        .await
        .unwrap_or_default()
        .panes
        .into_iter()
        .find(|entry| entry.pane.pane_id == REVIEW_PANE)
        .expect("verified reviewer pane")
        .pane
        .session
        .session_id
        .clone();
    for reference in ["1234abcd", "ffffffff"] {
        let tasks = [reference.to_owned()];
        for intent in [
            Intent::TaskRead {
                task: Some(reference),
                after: 0,
                page_size: 0,
                latest: false,
            },
            Intent::TaskWrite {
                task: Some(reference),
                kind: azami_client::ReportKind::Result,
                body: REPORT.as_bytes(),
            },
            Intent::TaskWait { tasks: &tasks },
        ] {
            let response = client
                .clone()
                .prepare_formation_entry(PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: TEAM.into(),
                    pane_id: REVIEW_PANE.into(),
                    session_id: session.clone(),
                    payload_digest: intent.payload_digest().to_vec(),
                    target_ids: tasks.to_vec(),
                    command_id: if matches!(intent, Intent::TaskWrite { .. }) {
                        "fixture-short-report".into()
                    } else {
                        String::new()
                    },
                    ..Default::default()
                })
                .await;
            let Err(error) = response else {
                panic!("Prepare returned a proof or a target for an unavailable short reference");
            };
            assert_eq!(
                error.code(),
                "task_full_id_required",
                "{reference} {:?}: {error}",
                intent.route()
            );
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_read_denial_gives_an_authorized_seat_the_first_page_command() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let own = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["task", "read", "task:matrix-task", "--team", TEAM],
        None,
    )
    .await;
    assert_eq!(own["result"]["reports"][0]["body"], REPORT);

    let mut create = CREATE.to_vec();
    create[4] = "leader";
    *create.last_mut().unwrap() = "lead-task-read";
    successful_member(&fixture, binary, PANE, &create, None).await;
    let mut write = WRITE.to_vec();
    write[4] = "task:lead-task-read";
    *write.last_mut().unwrap() = "lead-result-read";
    successful_member(&fixture, binary, PANE, &write, Some(REPORT)).await;

    for task in ["task:lead-task-read", "task:unrecorded-task"] {
        let (status, denied) = fixture
            .invoke_from(
                binary,
                REVIEW_PANE,
                &["task", "read", task, "--team", TEAM, "--page-token", "0"],
                None,
                false,
            )
            .await;
        assert_eq!(status.code(), Some(6), "{denied}");
        assert_eq!(denied["code"], "team_actor_required");
        assert_eq!(denied["retry_safe"], false);
        assert_eq!(
            denied["next_commands"],
            serde_json::json!([format!(
                "azami task read '{task}' --team='{TEAM}' --history"
            )])
        );
        let message = denied["message"].as_str().unwrap();
        assert!(
            message.contains("coordinator") && message.contains("assignee"),
            "{message}"
        );
        assert!(!denied.to_string().contains(REPORT), "{denied}");
    }
    let read = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "read",
            "task:lead-task-read",
            "--team",
            TEAM,
            "--history",
        ],
        None,
    )
    .await;
    assert_eq!(read["result"]["reports"][0]["body"], REPORT);
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn missing_full_task_id_is_reported_only_for_a_verified_coordinator() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let missing = "task:unrecorded-task";
    for selector in [None, Some(TEAM), Some("entry-compat")] {
        let mut args = vec!["task", "read", missing];
        if let Some(team) = selector {
            args.extend(["--team", team]);
        }
        let (status, diagnostic) = fixture.invoke_from(binary, PANE, &args, None, false).await;
        assert_eq!(status.code(), Some(5), "{args:?}: {diagnostic}");
        assert_eq!(diagnostic["code"], "task_not_found", "{diagnostic}");
    }
    for (pane, task, team, code) in [
        (REVIEW_PANE, missing, TEAM, "team_actor_required"),
        (PANE, missing, "run:not-seated", "member_selection_no_match"),
        (PANE, "ffffffff", TEAM, "task_full_id_required"),
    ] {
        let (status, diagnostic) = fixture
            .invoke_from(
                binary,
                pane,
                &["task", "read", task, "--team", team],
                None,
                false,
            )
            .await;
        assert!(!status.success(), "{diagnostic}");
        assert_eq!(diagnostic["code"], code, "{diagnostic}");
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn short_task_completion_pins_the_target() {
    exercise_short_task_completion(None).await;
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_short_task_completion_pins_the_target() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_short_task_completion(Some(database.url())).await;
}

#[cfg(feature = "bundled-herdr")]
async fn exercise_short_task_completion(database: Option<&str>) {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = seated_fixture(binary, database, None).await;
    let create = async |command: &str| {
        let mut args = CREATE.to_vec();
        *args.last_mut().unwrap() = command;
        successful_member(&fixture, binary, PANE, &args, None).await;
    };
    let close_id = format!("assign-1234abcd{}", "a".repeat(24));
    let cancel_id = format!("assign-2345abcd{}", "a".repeat(24));
    create(&close_id).await;
    create(&cancel_id).await;
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["task", "write", "1234ABCD", "-k", "result"],
        Some(REPORT),
    )
    .await;
    let closed =
        successful_member(&fixture, binary, PANE, &["task", "close", "1234abcd"], None).await;
    assert_eq!(closed["result"]["task_id"], format!("task:{close_id}"));
    let canceled = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "cancel", "2345abcd"],
        None,
    )
    .await;
    assert_eq!(canceled["result"]["task_id"], format!("task:{cancel_id}"));

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn a_short_task_reference_cannot_follow_a_seat_to_another_team() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let first = format!("assign-1234abcd{}", "a".repeat(24));
    let second = format!("assign-1234abcd{}", "b".repeat(24));
    let create = async |team: &str, id: &str| {
        let mut args = CREATE.to_vec();
        args[3] = team;
        *args.last_mut().unwrap() = id;
        successful_member(&fixture, binary, PANE, &args, None).await;
    };
    create(TEAM, &first).await;
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["task", "write", "1234ABCD", "-k", "result"],
        Some(REPORT),
    )
    .await;
    let read = successful_member(&fixture, binary, PANE, &["task", "read", "1234abcd"], None).await;
    assert_eq!(
        read["result"]["reports"][0]["task_id"],
        format!("task:{first}")
    );
    let waited = successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "wait", "1234abcd", "--timeout", "3"],
        None,
    )
    .await;
    assert!(
        waited.to_string().contains(&format!("task:{first}")),
        "{waited}"
    );

    let pane_view = fixture_seating_view(&fixture).await.unwrap_or_default();
    let seats = [
        ("lead", "leader", PANE),
        ("review", "reviewer", REVIEW_PANE),
    ]
    .into_iter()
    .map(|(role, member, pane)| {
        let entry = pane_view
            .panes
            .iter()
            .find(|entry| entry.pane.pane_id == pane)
            .unwrap();
        SeatAdd {
            role_id: role.into(),
            member_id: member.into(),
            target: SeatTarget {
                node_id: entry.node_id.clone(),
                pane_id: pane.into(),
                session_id: entry.pane.session.session_id.clone(),
                binding_revision: entry.binding_revision.clone().expect("verified seat"),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    })
    .collect();
    let original = format!("task:{first}");
    successful_member(
        &fixture,
        binary,
        PANE,
        &["task", "close", &original, "--team", TEAM],
        None,
    )
    .await;
    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "team",
            "close",
            TEAM,
            "--command-id",
            "finish-original-short-task-team",
        ],
        None,
    )
    .await;
    let other = "run:second-short-task-team";
    let client = fixture_worker_client(&fixture);
    let launch = azami_cli::enrolled_create_source((PANE, SESSION), &other).unwrap();
    client.start_run(StartRunRequest {
        team_name: "second-short-task-team".into(),
        command_id: "second-short-task-team".into(),
        formation_toml: "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: seats,
        worker_create: launch.into(),
        ..Default::default()
    }).await.unwrap();
    create(other, &second).await;
    for (pane, args, body) in [
        (PANE, &["task", "read", "1234abcd"][..], None),
        (
            PANE,
            &["task", "wait", "1234abcd", "--timeout", "3"][..],
            None,
        ),
        (
            REVIEW_PANE,
            &["task", "write", "1234abcd", "-k", "result"][..],
            Some(REPORT),
        ),
    ] {
        let (status, failure) = fixture.invoke_from(binary, pane, args, body, false).await;
        assert_eq!(status.code(), Some(5), "{args:?}: {failure}");
        assert_eq!(failure["code"], "task_full_id_required", "{failure}");
        assert!(!failure.to_string().contains(&first));
    }
    let (_, known_team) = fixture
        .invoke_from(
            binary,
            PANE,
            &["task", "read", "1234abcd", "--team", other],
            None,
            false,
        )
        .await;
    assert_eq!(
        known_team["next_commands"][0],
        format!("azami task list --team='{other}' --all --json")
    );
    let (_, unknown_team) = fixture
        .invoke_from(binary, PANE, &["task", "read", "1234abcd"], None, false)
        .await;
    assert_eq!(unknown_team["next_commands"][0], "azami member show");
    for task in [original.as_str(), "task:unrecorded-task"] {
        let (status, diagnostic) = fixture
            .invoke_from(
                binary,
                PANE,
                &["task", "read", task, "--team", other],
                None,
                false,
            )
            .await;
        assert_eq!(status.code(), Some(5), "{diagnostic}");
        assert_eq!(diagnostic["code"], "task_not_found", "{diagnostic}");
    }
    let full = format!("task:{second}");
    let read = successful_member(&fixture, binary, PANE, &["task", "read", &full], None).await;
    assert!(
        read["result"]["reports"].as_array().unwrap().is_empty(),
        "{read}"
    );
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["task", "write", &full, "-k", "result"],
        Some(REPORT),
    )
    .await;
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn prepared_report_reads_finish_while_the_worker_is_disconnected() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;

    for args in [
        &["task", "read", "task:matrix-task", "--team", TEAM][..],
        &[
            "task",
            "wait",
            "task:matrix-task",
            "--team",
            TEAM,
            "--timeout",
            "10",
        ],
        &["task", "wait", "--team", TEAM, "--timeout", "10"],
    ] {
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let (arrived, resume) = trace.pause_execute();
        let operation = fixture.invoke_from(binary, PANE, args, None, false);
        let mut operation = std::pin::pin!(operation);
        tokio::select! {
            early = &mut operation => panic!("request completed before Execute: {early:?}"),
            result = arrived => result.unwrap(),
        }
        stop(&mut worker).await;
        let local_worker = fixture.publish_local_terminal();
        wait_for_worker_observation_gap(&fixture, PANE).await;
        resume.send(()).unwrap();
        let (status, result) = operation.await;
        assert!(status.success(), "{args:?}: {status}: {result}");
        if args[1] == "read" {
            assert_eq!(result["result"]["reports"][0]["body"], REPORT);
        } else {
            assert_eq!(result["result"]["body"], REPORT);
        }
        let paths = trace.take();
        assert_eq!(paths.first(), Some(&PREPARE_ENTRY), "{args:?}: {paths:?}");
        assert!(
            paths.len() > 1 && paths[1..].iter().all(|path| *path == EXECUTE_ENTRY),
            "{args:?}: {paths:?}"
        );
        drop(local_worker);
        (worker, _) = start_worker(&fixture, binary, &operator).await;
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn prepared_result_finishes_after_the_same_session_returns_in_a_new_worker_generation() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;

    let previous = fixture_seating_view(&fixture)
        .await
        .unwrap_or_default()
        .panes
        .into_iter()
        .find(|pane| pane.pane.pane_id == REVIEW_PANE && pane.binding_revision.is_some())
        .expect("reviewer has a published binding");
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    {
        let (arrived, resume) = trace.pause_execute();
        let operation = fixture.invoke_from(binary, REVIEW_PANE, WRITE, Some(REPORT), false);
        let mut operation = std::pin::pin!(operation);
        tokio::select! {
            early = &mut operation => panic!("Result completed before Execute: {early:?}"),
            reached = arrived => reached.unwrap(),
        }
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
        stop(&mut worker).await;
        (worker, _) = start_worker_after(
            &fixture,
            binary,
            &fixture_worker_client(&fixture),
            Some(&previous),
        )
        .await;
        trace.take();
        resume.send(()).unwrap();
        let (status, result) = operation.await;
        assert!(status.success(), "{status}: {result}");
    }
    assert!(trace.take().is_empty());
    let read = successful_member(&fixture, binary, PANE, READ, None).await;
    assert_eq!(read["result"]["reports"][0]["body"], REPORT);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn verified_members_can_correspond_after_server_restart_without_worker_observations() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    stop(&mut worker).await;
    let _local_worker = fixture.publish_local_terminal();
    wait_for_worker_observation_gap(&fixture, PANE).await;
    fixture.restart(binary).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    std::fs::write(
        fixture.directory.path().join("config/azami/config.toml"),
        format!(
            "version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 4000\n[plugins.herdr.worker]\nenabled = true\n",
            fixture.origin
        ),
    )
    .unwrap();

    successful_member(
        &fixture,
        binary,
        PANE,
        &["message", "write", "member", "--team", TEAM, "reviewer"],
        Some(MESSAGE_BODY),
    )
    .await;
    let inbox = successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &["message", "read", "--team", TEAM],
        None,
    )
    .await;
    assert_eq!(
        inbox["result"]["messages"].as_array().unwrap().len(),
        1,
        "{inbox}"
    );
    let task = successful_member(&fixture, binary, PANE, CREATE, None).await;
    assert_eq!(task["result"]["delivery"]["status"], "deferred");
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let result = successful_member(&fixture, binary, PANE, READ, None).await;
    assert_eq!(result["result"]["reports"][0]["body"], REPORT);
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY].repeat(5));

    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_prepare_keeps_observation_unavailability_at_the_invocation_deadline() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;

    // Refuse every preparation in the proxy so expiry does not race an
    // observation update. Leave time for startup and several attempts
    // within the fixture's outer ten-second process timeout.
    std::fs::write(
        fixture.directory.path().join("config/azami/config.toml"),
        format!(
            "version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 5000\n[plugins.herdr.worker]\nenabled = true\n",
            fixture.origin
        ),
    )
    .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    trace.refuse(PREPARE_ENTRY, OBSERVATION_UNAVAILABLE, true);

    let (status, report) = fixture
        .invoke_from(
            binary,
            REVIEW_PANE,
            &["message", "write", "coordinator", "--team", TEAM],
            Some(MESSAGE_BODY),
            false,
        )
        .await;
    assert_eq!(status.code(), Some(8), "{report}");
    assert_eq!(report["code"], "client_unavailable");
    assert_eq!(
        report["diagnostic"]["reason"],
        "member_observation_unavailable"
    );
    assert_eq!(report["retry_safe"], true);
    let attempts = trace.take();
    assert!(
        attempts.len() > 1 && attempts.iter().all(|path| *path == PREPARE_ENTRY),
        "{attempts:?}"
    );

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn report_read_keeps_observation_unavailability_at_the_invocation_deadline() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;

    // Refuse every preparation in the proxy so expiry does not race an
    // observation update. Leave time for startup and several attempts
    // within the fixture's outer ten-second process timeout.
    std::fs::write(
        fixture.directory.path().join("config/azami/config.toml"),
        format!(
            "version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 5000\n[plugins.herdr.worker]\nenabled = true\n",
            fixture.origin
        ),
    )
    .unwrap();
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    trace.refuse(PREPARE_ENTRY, OBSERVATION_UNAVAILABLE, true);

    let (status, report) = fixture.invoke_from(binary, PANE, READ, None, false).await;
    assert_eq!(status.code(), Some(8), "{report}");
    assert_eq!(report["code"], "client_unavailable");
    assert_eq!(
        report["diagnostic"]["reason"],
        "member_observation_unavailable"
    );
    assert_eq!(report["retry_safe"], true);
    let attempts = trace.take();
    assert!(
        attempts.len() > 1 && attempts.iter().all(|path| *path == PREPARE_ENTRY),
        "{attempts:?}"
    );

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn report_read_tolerates_a_missing_session_but_refuses_a_different_session() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;

    // The invoking pane can still verify its session locally while the
    // Worker loses the session observation on the Server side.
    let worker_session = fixture.socket.with_file_name("fixture-leader-session");
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.socket = local.path().join("local-herdr");
    fixture.member_runtime = Some(local.path().into());
    let _local_worker = fixture.publish_local_terminal();
    let local_herdr = start_fake_herdr(&fixture.socket);
    let observer = fixture_worker_client(&fixture);
    let reviewer_session = serde_json::json!(["fixture", "codex", REVIEW_SESSION]).to_string();
    let source = azami_cli::enrolled_create_source((REVIEW_PANE, &reviewer_session), &()).unwrap();
    let published = async |session: Option<&str>| {
        std::fs::write(&worker_session, session.unwrap_or_default()).unwrap();
        let expected =
            session.map(|session| serde_json::json!(["fixture", "codex", session]).to_string());
        timeout(Duration::from_secs(12), async {
            loop {
                if observer
                    .read_picker_view(azami_client::ReadPickerViewRequest {
                        worker_create: Some(source.clone()).into(),
                        enrolled_current_panes: true,
                        ..Default::default()
                    })
                    .await
                    .unwrap()
                    .panes
                    .iter()
                    .any(|entry| {
                        entry.pane.pane_id == PANE
                            && entry
                                .pane
                                .session
                                .as_option()
                                .map(|session| &session.session_id)
                                == expected.as_ref()
                    })
                {
                    break;
                }
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("Worker published the fixture session observation");
    };
    let trace = fixture.trace.as_ref().unwrap();
    published(None).await;
    trace.take();
    let result = successful_member(&fixture, binary, PANE, READ, None).await;
    assert_eq!(result["result"]["reports"][0]["body"], REPORT);
    assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    published(Some("replacement-session")).await;
    trace.take();
    let (status, result) = fixture.invoke_from(binary, PANE, READ, None, false).await;
    assert_eq!(status.code(), Some(6), "{result}");
    assert_eq!(result["code"], "team_actor_required");
    assert_eq!(result["retry_safe"], false);
    assert_eq!(
        result["next_commands"],
        serde_json::json!(["azami member show"])
    );
    assert_eq!(trace.take(), [PREPARE_ENTRY]);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    local_herdr.abort();
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn prepared_close_and_cancel_refused_during_worker_disconnect_are_safe_to_retry() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let operator = Client::new(
        &fixture.origin,
        4_000,
        Credential::Client(SecretString::from(OPERATOR)),
    )
    .unwrap();
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    for args in [
        &[
            "task",
            "close",
            "task:matrix-task",
            "--team",
            TEAM,
            "--command-id",
            "gap-close",
        ][..],
        &[
            "task",
            "cancel",
            "task:matrix-task",
            "--team",
            TEAM,
            "--reason",
            "fixture",
            "--command-id",
            "gap-cancel",
        ][..],
    ] {
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let (arrived, release) = trace.pause_execute();
        let operation = fixture.invoke_from(binary, PANE, args, None, false);
        let mut operation = std::pin::pin!(operation);
        tokio::select! {
            early = &mut operation => panic!("write returned before Execute: {early:?}"),
            result = arrived => result.unwrap(),
        }
        stop(&mut worker).await;
        wait_for_worker_observation_gap(&fixture, PANE).await;
        release.send(()).unwrap();
        let (status, refusal) = operation.await;
        assert_eq!(status.code(), Some(8), "{args:?}: {refusal}");
        assert_eq!(refusal["retry_safe"], true, "{refusal}");
        assert_eq!(
            refusal["diagnostic"]["reason"],
            "member_observation_unavailable"
        );
        assert_eq!(
            trace
                .take()
                .into_iter()
                .filter(|path| *path == EXECUTE_ENTRY)
                .count(),
            1
        );
        (worker, _) = start_worker(&fixture, binary, &operator).await;
    }
    assert!(!history(&storage).await.iter().any(|entry| {
        entry
            .entry
            .command_id
            .as_deref()
            .is_some_and(|id| id.starts_with("gap-"))
    }));
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn report_reads_wait_through_local_gaps_without_resetting_the_deadline() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    let local = tempfile::tempdir_in("/tmp").unwrap();
    fixture.socket = local.path().join("cli-herdr");
    fixture.member_runtime = Some(local.path().into());
    let _local_worker = fixture.publish_local_terminal();
    let local_herdr = start_fake_herdr(&fixture.socket);
    let session = fixture.socket.with_file_name("fixture-leader-session");
    let observed = session.with_extension("observed");
    let lose_session = || {
        if observed.exists() {
            std::fs::remove_file(&observed).unwrap();
        }
        std::fs::write(&session, "").unwrap();
    };
    let restore_session = || std::fs::write(&session, "fixture-session").unwrap();
    let wait_for_missing = || async {
        timeout(Duration::from_secs(4), async {
            while !observed.exists() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the local CLI has attempted a snapshot during the gap");
    };

    let args = [
        "task",
        "wait",
        "task:matrix-task",
        "--team",
        TEAM,
        "--timeout",
        "12",
    ];
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    lose_session();
    let (status, expired) = fixture
        .invoke_from(
            binary,
            PANE,
            &[
                "task",
                "wait",
                "task:matrix-task",
                "--team",
                TEAM,
                "--timeout",
                "1",
            ],
            None,
            false,
        )
        .await;
    assert_eq!(status.code(), Some(7), "{expired}");
    assert_eq!(expired["code"], "task_wait_timeout");
    assert_eq!(expired["retry_safe"], true);
    assert!(!trace.take().contains(&PREPARE_ENTRY));

    lose_session();
    let (opening, release_opening) = trace.pause_execute();
    {
        let operation = fixture.invoke_from(binary, PANE, &args, None, false);
        let mut operation = std::pin::pin!(operation);
        tokio::select! {
            early = &mut operation => panic!("wait ended with the first local observation gap: {early:?}"),
            () = wait_for_missing() => {}
        }
        restore_session();
        tokio::select! {
            early = &mut operation => panic!("wait ended before opening a Reader: {early:?}"),
            arrived = opening => arrived.unwrap(),
        }
        let (reading, release_reading) = trace.pause_execute();
        release_opening.send(()).unwrap();
        tokio::select! {
            early = &mut operation => panic!("wait ended before reading with the Reader: {early:?}"),
            arrived = reading => arrived.unwrap(),
        }

        lose_session();
        trace.refuse(EXECUTE_ENTRY, OBSERVATION_UNAVAILABLE, false);
        release_reading.send(()).unwrap();
        tokio::select! {
            early = &mut operation => panic!("Reader renewal ended during the local observation gap: {early:?}"),
            () = wait_for_missing() => {}
        }
        restore_session();
        successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
        let (status, result) = operation.await;
        assert!(status.success(), "{result}");
        assert_eq!(result["result"]["body"], REPORT);
    }

    let (reading, release_reading) = trace.pause_execute();
    {
        let operation = fixture.invoke_from(binary, PANE, READ, None, false);
        let mut operation = std::pin::pin!(operation);
        tokio::select! {
            early = &mut operation => panic!("Report read ended before Execute: {early:?}"),
            arrived = reading => arrived.unwrap(),
        }
        lose_session();
        trace.refuse(EXECUTE_ENTRY, OBSERVATION_UNAVAILABLE, false);
        release_reading.send(()).unwrap();
        tokio::select! {
            early = &mut operation => panic!("Report read recovery ended during the local observation gap: {early:?}"),
            () = wait_for_missing() => {}
        }
        restore_session();
        let (status, result) = operation.await;
        assert!(status.success(), "{result}");
        assert_eq!(result["result"]["reports"][0]["body"], REPORT);
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    local_herdr.abort();
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn same_session_revision_change_keeps_report_proof_and_directory_requires_a_coordinator() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let panes: Vec<_> = fixture_seating_view(&fixture)
        .await
        .unwrap_or_default()
        .panes
        .into_iter()
        .filter_map(|entry| entry.pane.into_option())
        .collect();
    stop(&mut worker).await;
    let _local_worker = fixture.publish_local_terminal();
    let target =
        azami_config::CredentialTarget::new(&fixture.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    let credential = azami_config::CredentialStore::new(
        Some(fixture.directory.path().join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .resolve(&target)
    .unwrap()
    .unwrap()
    .secret;
    let connection = Client::new(&fixture.origin, 4_000, Credential::Worker(credential))
        .unwrap()
        .connect_observing_worker(WorkerHandshake {
            heartbeat_interval_ms: 500,
            ..Default::default()
        })
        .await
        .unwrap();
    let publish = async |sequence, missing: Option<&str>| {
        let mut snapshot = panes.clone();
        for pane in &mut snapshot {
            if missing == Some(pane.pane_id.as_str()) {
                pane.session = Default::default();
            }
        }
        assert_eq!(
            connection
                .report_observations(
                    sequence,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes: snapshot,
                        ..Default::default()
                    }))
                )
                .await
                .unwrap(),
            azami_client::WorkerObservationOutcome::Accepted
        );
    };
    publish(1, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take();
    let (reading, release_reading) = trace.pause_execute();
    {
        let operation = fixture.invoke_from(binary, PANE, READ, None, false);
        let mut operation = std::pin::pin!(operation);
        tokio::select! {
            early = &mut operation => panic!("read ended before Execute: {early:?}"),
            arrived = reading => arrived.unwrap(),
        }
        publish(2, Some(PANE)).await;
        publish(3, None).await;
        release_reading.send(()).unwrap();
        let (status, result) = operation.await;
        assert!(status.success(), "{result}");
        assert_eq!(result["result"]["reports"][0]["body"], REPORT);
        assert_eq!(trace.take(), [PREPARE_ENTRY, EXECUTE_ENTRY]);
    }
    publish(4, Some(REVIEW_PANE)).await;
    let (status, refused) = fixture
        .invoke_from(binary, REVIEW_PANE, &["team", "list"], None, false)
        .await;
    assert_eq!(status.code(), Some(6), "{refused}");
    assert_eq!(refused["retry_safe"], false);
    assert_eq!(trace.take(), [PREPARE_ENTRY]);
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an isolated real Claude Code fixture"]
async fn stock_claude_round_trip_without_terminal_plugin() {
    stock_claude_round_trip("plain").await;
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an isolated real Claude Code fixture"]
async fn stock_claude_round_trip_with_terminal_plugin() {
    stock_claude_round_trip("herdr").await;
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an isolated real Claude Code fixture"]
async fn stock_claude_round_trip_with_both_terminal_sources() {
    stock_claude_round_trip("mixed").await;
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an isolated real Claude Code fixture"]
async fn stock_claude_round_trip_after_worker_restart() {
    stock_claude_round_trip("restart").await;
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an isolated real Claude Code fixture"]
async fn stock_claude_keeps_both_seat_addresses_after_server_and_worker_replacement() {
    stock_claude_round_trip("alias-restart").await;
}

#[cfg(target_os = "macos")]
async fn stock_claude_round_trip(mode: &str) {
    let binary = Path::new(CURRENT);
    let database = if std::env::var_os("AZAMI_TEST_POSTGRES_STOCK_WINDOW_URL").is_some() {
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_STOCK_WINDOW_URL").unwrap();
        azami_storage::Storage::open_ledger(&url, azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        Some(url)
    } else {
        None
    };
    let mut fixture = Fixture::start_with_database(binary, false, database.as_deref(), false).await;
    let directory = fixture.directory.path().to_owned();
    let path = directory.as_path();
    let mut terminals = stock_claude::spawn(path, mode, &fixture.database_url, &fixture.socket);
    if matches!(mode, "herdr" | "mixed" | "alias-restart") {
        #[cfg(feature = "bundled-herdr")]
        {
            let config = path.join("config");
            herdr_registration::register(&config);
            azami_config::prepare_worker_adapter(
                &config.join("azami/config.toml"),
                "herdr",
                true,
                None,
            )
            .unwrap()()
            .unwrap();
        }
        let socket = path.join("config/herdr/herdr.sock");
        timeout(Duration::from_secs(10), async {
            // This external fixture has no readiness pipe. A connection proves
            // the Herdr listener is ready before starting the Worker.
            while tokio::net::UnixStream::connect(&socket).await.is_err() {
                assert!(
                    terminals.try_wait().unwrap().is_none(),
                    "terminal fixture exited"
                );
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("isolated terminal plugin endpoint");
    }
    register_worker(&fixture).await;
    let worker_client = fixture_worker_client(&fixture);
    let leader_observations = async || {
        let (target, session) = stock_claude::leader_binding(path, mode)?;
        let source = azami_cli::enrolled_create_source((&target.0, &session.0), &mode).unwrap();
        match worker_client
            .read_picker_view(azami_client::ReadPickerViewRequest {
                worker_create: Some(source.clone()).into(),
                enrolled_current_panes: true,
                ..Default::default()
            })
            .await
        {
            Ok(view) => Some((source, view)),
            Err(
                ClientError::Unavailable
                | ClientError::MemberBinding(
                    azami_client::MemberBindingFailure::ObservationUnavailable(_),
                ),
            ) => None,
            Err(error) => {
                panic!("registered Worker could not read Claude fixture targets: {error:?}")
            }
        }
    };
    let seat_revisions = async |view: &azami_client::ReadPickerViewResponse,
                                target: Option<&str>| {
        let mut revisions = std::collections::HashMap::with_capacity(view.panes.len());
        for row in view
            .panes
            .iter()
            .filter(|row| target.is_none_or(|target| row.pane.pane_id == target))
        {
            let session = row.pane.session.as_option()?;
            let result = worker_client
                .discover_member_seats(azami_client::DiscoverMemberSeatsRequest {
                    pane_id: row.pane.pane_id.clone(),
                    session_id: session.session_id.clone(),
                    ..Default::default()
                })
                .await;
            let seat = match result {
                Ok(seat) => seat,
                Err(
                    ClientError::Unavailable
                    | ClientError::MemberBinding(
                        azami_client::MemberBindingFailure::ObservationUnavailable(_),
                    ),
                ) => return None,
                Err(error) => {
                    panic!("registered Worker could not confirm the fixture seat: {error:?}")
                }
            };
            if seat.seats.len() != 1 {
                return None;
            }
            revisions.insert(
                row.pane.pane_id.clone(),
                (seat.connection_generation, seat.binding_revision),
            );
        }
        Some(revisions)
    };
    let start_worker = || {
        fixture_command(path, binary)
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .args(["--json", "worker", "start"])
            .stdin(Stdio::null())
            .stdout(Stdio::from(
                std::fs::File::create(path.join("worker.log")).unwrap(),
            ))
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    };
    let mut worker = start_worker();
    if mode == "restart" {
        timeout(Duration::from_secs(12), async {
            loop {
                assert!(worker.try_wait().unwrap().is_none(), "Worker exited");
                assert!(
                    terminals.try_wait().unwrap().is_none(),
                    "terminal fixture exited"
                );
                if let Some((_, view)) = leader_observations().await
                    && view.panes.iter().any(|row| row.binding_revision.is_some())
                {
                    assert_eq!(view.panes.len(), 1);
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("Worker observed the leader before the alternate configuration was opened");
        std::fs::write(path.join("open-alternate-config"), "").unwrap();
    }
    if mode == "mixed" {
        timeout(Duration::from_secs(10), async {
            loop {
                if let Some((source, view)) = leader_observations().await
                    && source.pane_id.starts_with("tty:")
                    && view
                        .panes
                        .iter()
                        .any(|row| row.pane.pane_id == source.pane_id)
                {
                    break;
                }
                sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the Worker published the native leader before the adapter");
        std::fs::write(path.join("show-native-leader"), "").unwrap();
    }
    let mut last_view = String::new();
    let (source, seats, windows) = timeout(Duration::from_secs(28), async {
        loop {
            assert!(worker.try_wait().unwrap().is_none(), "Worker exited");
            assert!(
                terminals.try_wait().unwrap().is_none(),
                "terminal fixture exited, picker={last_view}"
            );
            if let Ok(windows) = std::fs::read_to_string(path.join("ready-windows"))
                && let Some((source, view)) = leader_observations().await
            {
                let window_ids: Vec<_> = windows.lines().collect();
                assert_eq!(window_ids.len(), 2);
                last_view = format!("{:?}", view.panes);
                let seats: Vec<_> = window_ids
                    .iter()
                    .zip([("lead", "leader"), ("review", "reviewer")])
                    .filter_map(|(id, (role, member))| {
                        let target =
                            view.panes.iter().find(|view| {
                                (mode != "herdr" || !view.pane.session.session_id.is_empty())
                                    && (mode != "mixed"
                                        || role != "lead"
                                        || view.pane.label.as_deref().is_some_and(|label| {
                                            label.starts_with("Fixture leader")
                                        }))
                                    && view
                                        .pane
                                        .label
                                        .as_deref()
                                        .is_some_and(|name| name.ends_with(&format!("({id})")))
                            })?;
                        assert_eq!(
                            view.panes
                                .iter()
                                .filter(|pane| pane.pane.window_id == target.pane.window_id)
                                .count(),
                            1
                        );
                        assert!(target.pane.window_id.is_some());
                        Some(SeatAdd {
                            role_id: role.into(),
                            member_id: member.into(),
                            target: SeatTarget {
                                node_id: target.node_id.clone(),
                                pane_id: target.pane.pane_id.clone(),
                                session_id: target.pane.session.session_id.clone(),
                                binding_revision: target.binding_revision.clone()?,
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        })
                    })
                    .collect();
                if seats.len() == 2 {
                    assert_eq!(view.panes.len(), 2, "{last_view}");
                    let windows = view
                        .panes
                        .iter()
                        .map(|row| (row.pane.pane_id.clone(), row.pane.window_id.clone()))
                        .collect::<std::collections::HashMap<_, _>>();
                    break (source, seats, windows);
                }
            }
            sleep(Duration::from_millis(75)).await;
        }
    })
    .await
    .unwrap_or_else(|error| {
        panic!(
            "seat discovery failed: {error}; Worker: {}; picker={last_view}",
            std::fs::read_to_string(path.join("worker.log")).unwrap_or_default()
        )
    });
    if mode == "mixed" {
        let resolution = azami_worker::target_resolution::call(
            &azami_worker::hook_receipts::socket_path_for_runtime(Some(&path.join("runtime")))
                .unwrap(),
            &azami_worker::target_resolution::Request {
                sources: vec!["leader".into()],
            },
        )
        .await
        .expect("the Worker resolves the leader adapter source");
        assert_eq!(resolution.len(), 1);
        assert_eq!(resolution[0].target, source.pane_id);
        assert_eq!(
            resolution[0].session.as_deref(),
            Some(source.session_id.as_str())
        );
        let formation = path.join("native-fixture.toml");
        std::fs::write(
            &formation,
            "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n",
        )
        .unwrap();
        let pids = std::fs::read_to_string(path.join("ready-windows")).unwrap();
        let mut pids = pids.lines();
        let leader = format!("lead=leader@Fixture leader ({})", pids.next().unwrap());
        let reviewer = format!("review=reviewer@Claude Code ({})", pids.next().unwrap());
        let output = fixture_command(path, binary)
            .env("HERDR_PANE_ID", "leader")
            .args(["--json", "team", "create", "native-fixture", "--formation"])
            .arg(formation)
            .args(["--seat", &leader, "--seat", &reviewer])
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    } else {
        worker_client
            .start_run(StartRunRequest {
                team_name: "native-fixture".into(),
                command_id: "native-fixture".into(),
                formation_toml: "version = 1\nid = 'native-fixture'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
                initial_seats: seats,
                worker_create: Some(source).into(),
                ..Default::default()
            })
            .await
            .expect("registered Worker creates the Team from its leader observation");
    }
    if mode == "mixed"
        && let Some(baseline) = std::env::var_os("AZAMI_TEST_STOCK_WINDOW_BASELINE")
    {
        stock_window_read_latency(path, Path::new(&baseline), binary).await;
    }
    std::fs::write(path.join("seated"), "").unwrap();
    if mode == "alias-restart" {
        assert!(windows.contains_key("reviewer"));
        assert_eq!(
            windows
                .keys()
                .filter(|target| target.starts_with("tty:"))
                .count(),
            1
        );
    }
    if matches!(mode, "restart" | "alias-restart") {
        timeout(Duration::from_secs(15), async {
            while !path.join("restart-worker").exists() {
                assert!(terminals.try_wait().unwrap().is_none());
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("terminal fixture requests Worker restart");
        let (_, previous) = leader_observations()
            .await
            .expect("registered Worker still observes the leader before replacement");
        let revisions = seat_revisions(&previous, None)
            .await
            .expect("both seats are verified before Worker replacement");
        stop(&mut worker).await;
        if mode == "alias-restart" {
            fixture.restart(binary).await;
        }
        worker = start_worker();
        timeout(Duration::from_secs(12), async {
            loop {
                assert!(
                    worker.try_wait().unwrap().is_none(),
                    "restarted Worker exited"
                );
                let Some((_, current)) = leader_observations().await else {
                    sleep(Duration::from_millis(20)).await;
                    continue;
                };
                let current_windows = current
                    .panes
                    .iter()
                    .map(|row| (row.pane.pane_id.clone(), row.pane.window_id.clone()))
                    .collect::<std::collections::HashMap<_, _>>();
                if current_windows == windows
                    && let Some(current_revisions) = seat_revisions(&current, None).await
                    && current_revisions
                        .iter()
                        .all(|(pane, (generation, revision))| {
                            revisions
                                .get(pane)
                                .is_some_and(|(old_generation, old_revision)| {
                                    old_generation != generation && old_revision != revision
                                })
                        })
                {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the same windows were discovered by the new Worker before any input");
        std::fs::write(path.join("worker-restarted"), "").unwrap();
    }
    if mode == "mixed" {
        let plain = windows
            .iter()
            .find(|(target, _)| target.starts_with("tty:"))
            .unwrap();
        assert!(windows.contains_key("reviewer"));
        let (_, initial) = leader_observations()
            .await
            .expect("registered Worker observes the leader before the plugin stops");
        let initial_revisions = seat_revisions(&initial, None)
            .await
            .expect("both seats are verified before the plugin stops");
        for checkpoint in ["plugin-stopped", "plugin-restarted"] {
            timeout(Duration::from_secs(12), async {
                while !path.join(checkpoint).exists() {
                    assert!(terminals.try_wait().unwrap().is_none());
                    sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect(checkpoint);
            let (_, view) = leader_observations()
                .await
                .expect("registered Worker still observes the native leader");
            let current_windows = view
                .panes
                .iter()
                .map(|row| (row.pane.pane_id.clone(), row.pane.window_id.clone()))
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(view.panes.len(), windows.len(), "{checkpoint}");
            assert_eq!(current_windows, windows, "{checkpoint}");
            let matching: Vec<_> = view
                .panes
                .iter()
                .filter(|row| &row.pane.pane_id == plain.0)
                .collect();
            assert_eq!(matching.len(), 1, "{checkpoint}");
            assert_eq!(&matching[0].pane.window_id, plain.1);
            assert_eq!(
                seat_revisions(&view, Some(plain.0))
                    .await
                    .expect("the native seat remains verified")
                    .get(plain.0),
                initial_revisions.get(plain.0),
                "{checkpoint}"
            );
            std::fs::write(path.join(format!("{checkpoint}-checked")), "").unwrap();
        }
    }
    let status = timeout(Duration::from_secs(55), terminals.wait())
        .await
        .unwrap()
        .unwrap();
    if !status.success() {
        for log in ["worker.log", "server-startup.log"] {
            eprintln!(
                "{log}: {}",
                std::fs::read_to_string(path.join(log)).unwrap_or_default()
            );
        }
    }
    assert!(status.success(), "real Claude round trip failed");
    stop(&mut worker).await;
}

#[cfg(target_os = "macos")]
async fn stock_window_read_latency(path: &Path, baseline: &Path, candidate: &Path) {
    let read = async |binary: &Path| {
        let mut invocation = fixture_command(path, binary);
        invocation
            .env_remove(azami_config::CLIENT_TOKEN_ENV)
            .env("HERDR_PANE_ID", "reviewer")
            .args(["--json", "team", "show", "native-fixture"]);
        let begin = std::time::Instant::now();
        let output = invocation.output().await.unwrap();
        let elapsed = begin.elapsed().as_micros();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let context = &response["result"]["contexts"][0];
        let key = (
            context["result"]["team_id"].clone(),
            context["actor"].clone(),
        );
        assert!(key.0.is_string(), "{response}");
        (key, elapsed)
    };
    let (expected, _) = read(baseline).await;
    for binary in [candidate, baseline, candidate] {
        assert_eq!(read(binary).await.0, expected);
    }
    for (label, pairs, second) in [("AA", 8, baseline), ("AB", 20, candidate)] {
        for pair in 0..pairs {
            let (a, b) = if pair % 2 == 0 {
                (read(baseline).await, read(second).await)
            } else {
                let b = read(second).await;
                (read(baseline).await, b)
            };
            assert_eq!(a.0, expected);
            assert_eq!(b.0, expected);
            println!("TARGET_RESOLUTION\t{label}\t{pair}\t{}\t{}", a.1, b.1);
        }
    }
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an isolated stock Claude Code binary"]
async fn stock_claude_receives_reports_once_with_a_waiting_coordinator() {
    let binary = Path::new(CURRENT);
    let database = if std::env::var_os("AZAMI_TEST_POSTGRES_REPORT_PUSH_URL").is_some() {
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_REPORT_PUSH_URL").unwrap();
        azami_storage::Storage::open_ledger(&url, azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        Some(url)
    } else {
        None
    };
    let mut fixture = Fixture::start_with_database(binary, false, database.as_deref(), true).await;
    let path = fixture.directory.path();
    let operator =
        Client::new(&fixture.origin, 4_000, Credential::Client(OPERATOR.into())).unwrap();
    let mut terminals =
        stock_claude::spawn(path, "reports", &fixture.database_url, &fixture.socket);
    timeout(Duration::from_secs(15), async {
        while !path.join("terminal-fixture-ready").exists() {
            assert!(terminals.try_wait().unwrap().is_none());
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    register_worker(&fixture).await;
    let (mut worker, seats) = start_worker(&fixture, binary, &operator).await;
    operator.start_run(StartRunRequest {
        team_name: "entry-compat".into(),
        command_id: "entry-compat".into(),
        formation_toml: "version = 1\nid = 'entry-compat'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n".into(),
        initial_seats: seats,
        formation_notice_language: Some("ja".into()),
        ..Default::default()
    }).await.unwrap();
    successful_member(&fixture, binary, PANE, CREATE, None).await;

    let wait_visibility = async |visible| {
        timeout(Duration::from_secs(8), async {
            loop {
                let view = operator.read_picker_view(Default::default()).await.unwrap();
                if view.panes.iter().any(|row| row.pane.pane_id == PANE) == visible {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    };
    let hidden = path.join("hide-coordinator");
    std::fs::write(&hidden, "").unwrap();
    wait_visibility(false).await;
    let progress = format!("fixture progress\n{}", "p".repeat(1100));
    let mut write_progress = WRITE.to_vec();
    write_progress[6] = "progress";
    write_progress[8] = "fixture-progress";
    successful_member(
        &fixture,
        binary,
        REVIEW_PANE,
        &write_progress,
        Some(&progress),
    )
    .await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let recipient = azami_formation::message::MessageEndpoint {
        team: azami_formation::RunId(TEAM.into()),
        member: azami_formation::MemberId("leader".into()),
    };
    let (node, pane) = storage
        .direct_message_seat(&recipient)
        .await
        .unwrap()
        .unwrap();
    let waiting = storage
        .waiting_direct_messages(&node, Some(&pane))
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].body, progress);
    std::fs::remove_file(hidden).unwrap();
    wait_visibility(true).await;
    timeout(Duration::from_secs(8), async {
        while !path.join("progress-in-turn").exists() {
            assert!(terminals.try_wait().unwrap().is_none());
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Claude is running the Progress turn");

    {
        let wait_args = [
            "task",
            "wait",
            "task:matrix-task",
            "--team",
            TEAM,
            "--timeout",
            "9",
        ];
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();
        let wait = fixture.invoke_from(binary, PANE, &wait_args, None, false);
        tokio::pin!(wait);
        timeout(Duration::from_secs(5), async {
            loop {
                tokio::select! {
                    early = &mut wait => panic!("wait completed before Result existed: {early:?}"),
                    () = sleep(Duration::from_millis(20)) => {}
                }
                if trace.take().contains(&EXECUTE_ENTRY) {
                    break;
                }
            }
        })
        .await
        .unwrap();

        let result = format!("fixture result\n{}", "r".repeat(1100));
        successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(&result)).await;
        let (status, returned) = wait.await;
        assert!(status.success(), "{returned}");
        assert_eq!(returned["result"]["body"], result);
    }
    timeout(Duration::from_secs(15), async {
        while !path.join("reports-received").exists() {
            assert!(terminals.try_wait().unwrap().is_none());
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert!(path.join("result-while-active").exists());
    stop(&mut worker).await;
    std::fs::write(path.join("worker-stopped"), "").unwrap();
    assert!(
        timeout(Duration::from_secs(8), terminals.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    stop(&mut fixture.server).await;
}

#[cfg(unix)]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
#[ignore = "requires explicitly selected baseline and fixture executables and disposable PostgreSQL"]
async fn measure_codex_queue_capability() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let current = Path::new(CURRENT);
    let baseline = PathBuf::from(std::env::var_os("AZAMI_CODEX_PROBE_BASELINE").unwrap());
    let codex = PathBuf::from(std::env::var_os("AZAMI_CODEX_PROBE_FIXTURE").unwrap());
    println!(
        "codex_probe,cohort,sample,exit_us,input_us,help_children,app_server_children,codex_pairs,entry_rpcs"
    );
    for (cohort, binary) in [
        ("aa-left", baseline.as_path()),
        ("aa-right", baseline.as_path()),
        ("ab-left", baseline.as_path()),
        ("ab-right", current),
        ("ba-left", current),
        ("ba-right", baseline.as_path()),
    ] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let fixture =
            Fixture::start_with_database(current, false, Some(database.url()), true).await;
        let root = fixture.directory.path();
        std::fs::write(root.join("native-delivery-windows"), "").unwrap();
        std::fs::write(
            root.join("fixture-leader-session"),
            "b7f50e36-032b-4f94-ac73-5fafe2712690",
        )
        .unwrap();
        std::fs::create_dir(root.join("native-bin")).unwrap();
        std::os::unix::fs::symlink(&codex, root.join("native-bin/codex")).unwrap();
        let children = root.join("home/codex-children");
        let inbox = tokio::net::UnixDatagram::bind(root.join("home/input.sock")).unwrap();
        let herdr = start_fake_herdr_with_reviewer_and_process(
            &fixture.socket,
            "fixture",
            REVIEW_SESSION,
            None,
        );
        let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
        let trace = fixture.trace.as_ref().unwrap();
        let mut accounted_children = 0;
        for sample in 0..=20 {
            let body = format!("Synthetic busy-window Message {cohort} {sample:02}.");
            trace.take_all();
            let start = SystemTime::now();
            let sent = send_fixture_direct_message(&fixture, current, &body).await;
            let exit = start.elapsed().unwrap().as_micros();
            let mut bytes = [0; 4096];
            let count = timeout(Duration::from_secs(5), inbox.recv(&mut bytes))
                .await
                .expect("Codex fixture did not receive the Message")
                .unwrap();
            let (stamp, input) = std::str::from_utf8(&bytes[..count])
                .unwrap()
                .split_once('\n')
                .unwrap();
            let input_elapsed = stamp.parse::<u128>().unwrap()
                - start.duration_since(UNIX_EPOCH).unwrap().as_micros();
            let input: serde_json::Value = serde_json::from_str(input).unwrap();
            assert_eq!(input["method"], "turn/steer");
            assert_eq!(input["params"]["threadId"], REVIEW_SESSION);
            let message_id = format!(
                "delivery:message:{}",
                sent["result"]["command_id"].as_str().unwrap()
            );
            assert_eq!(input["params"]["clientUserMessageId"], message_id);
            let text = input["params"]["input"][0]["text"].as_str().unwrap();
            assert_eq!(text.matches(&body).count(), 1);
            let counts = std::fs::read_to_string(&children).unwrap();
            let new: Vec<_> = counts.lines().skip(accounted_children).collect();
            accounted_children += new.len();
            let help = new.iter().filter(|&&entry| entry == "help").count();
            let app_servers = new.iter().filter(|&&entry| entry == "app-server").count();
            assert_eq!(app_servers, 1);
            assert_eq!(new.len(), help + app_servers);
            let rpc = trace
                .take_all()
                .into_iter()
                .filter(|path| [PREPARE_ENTRY, EXECUTE_ENTRY].contains(path))
                .count();
            assert_eq!(rpc, 2);
            println!(
                "codex_probe,{cohort},{sample},{exit},{input_elapsed},{help},{app_servers},3,{rpc}"
            );
        }
        stop(&mut worker).await;
        stop(&mut fixture.server).await;
        herdr.abort();
        assert!(
            matches!(
                inbox.try_recv(&mut [0; 4096]),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
            ),
            "fixture received an extra input"
        );
    }
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
async fn sqlite_seating_window_guidance_recovers_the_conflict() {
    check_seating_window_guidance(None).await;
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_seating_window_guidance_recovers_the_conflict() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check_seating_window_guidance(Some(database.url())).await;
}

#[cfg(feature = "bundled-herdr")]
async fn check_seating_window_guidance(database: Option<&str>) {
    use azami_formation::{MemberId, Run, RunId, TaskId};

    let binary = Path::new(CURRENT);
    let fixture = Fixture::start_with_reader_lifetime(binary, false, database, true, None).await;
    std::fs::write(fixture.socket.with_file_name("native-delivery-windows"), "").unwrap();
    let herdr = start_fake_herdr(&fixture.socket);
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    let store = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    let run = RunId(TEAM.into());
    let add = |role| ["member", "add", "--new-role", role, "--team", TEAM];
    let first = successful_member(&fixture, binary, PANE, &add("docs@successor"), None).await;
    let member = first["result"]["added"][0]["member_id"].as_str().unwrap();
    let task = successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "create",
            "--team",
            TEAM,
            member,
            "--summary",
            "Read the fixture",
            "--acceptance",
            "Give the fixture result",
            "--command-id",
            "window-recovery",
        ],
        None,
    )
    .await;
    let task = task["result"]["task_id"]
        .as_str()
        .expect("recorded Task ID");

    let old = &store.direct_seats_for_team(&run).await.unwrap()[member];
    assert!(old.2.is_some(), "the existing seat must record its window");
    std::fs::write(
        fixture.socket.with_file_name("fixture-successor-session"),
        "new-successor",
    )
    .unwrap();
    timeout(Duration::from_secs(10), async {
        loop {
            let Some(view) = fixture_seating_view(&fixture).await else {
                sleep(Duration::from_millis(20)).await;
                continue;
            };
            if view.panes.iter().any(|row| {
                row.pane.pane_id == SUCCESSOR_PANE
                    && row.binding_revision.is_some()
                    && row.pane.session.session_id.contains("new-successor")
            }) {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    let (exit, blocked) = fixture
        .invoke_from(binary, PANE, &add("extra@successor"), None, false)
        .await;
    assert_eq!(exit.code(), Some(5), "{blocked}");
    assert_eq!(blocked["code"], "seating_window_occupied");
    assert!(blocked["message"].as_str().unwrap().contains(member));
    let guidance = |index: usize| {
        blocked["next_commands"][index]
            .as_str()
            .unwrap()
            .split_whitespace()
            .skip(1)
            .map(|word| {
                if word == "WINDOW" {
                    SUCCESSOR_PANE
                } else {
                    word.trim_matches('\'')
                }
            })
            .collect::<Vec<_>>()
    };
    let delete = guidance(1);
    let (exit, with_open_task) = fixture
        .invoke_from(binary, PANE, &delete, None, false)
        .await;
    assert!(!exit.success(), "{with_open_task}");
    assert_eq!(with_open_task["code"], "member_has_open_tasks");
    successful_member(&fixture, binary, PANE, &guidance(0), None).await;
    let moved = Run::replay(
        &history(&store)
            .await
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let id = MemberId(member.into());
    assert!(
        moved
            .seat_binding(&id)
            .unwrap()
            .session_id
            .contains("new-successor")
    );
    assert_eq!(moved.open_tasks_for(&id), [&TaskId(task.into())]);

    successful_member(
        &fixture,
        binary,
        PANE,
        &[
            "task",
            "cancel",
            task,
            "--team",
            TEAM,
            "--reason",
            "Release the seat",
        ],
        None,
    )
    .await;
    successful_member(&fixture, binary, PANE, &delete, None).await;
    successful_member(&fixture, binary, PANE, &add("extra@successor"), None).await;

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}
#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn mixed_wait_references_pin_one_canonical_target() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let id = format!("assign-1234abcd{}", "a".repeat(24));
    let full = format!("task:{id}");
    let mut create = CREATE.to_vec();
    *create.last_mut().unwrap() = &id;
    successful_member(&fixture, binary, PANE, &create, None).await;

    let tasks = vec![full.clone(), "1234abcd".into()];
    let intent = Intent::TaskWait { tasks: &tasks };
    let prepared = fixture_worker_client(&fixture)
        .prepare_formation_entry(PrepareFormationEntryRequest {
            version: 1,
            route: i32::from(intent.route() as u8).into(),
            team_id: TEAM.into(),
            pane_id: PANE.into(),
            session_id: SESSION.into(),
            payload_digest: intent.payload_digest().to_vec(),
            target_ids: tasks,
            ..Default::default()
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        prepared.scope.target_ids.as_slice(),
        std::slice::from_ref(&full)
    );
    let azami_client::formation_entry::ReportWaitStart::Reader(reader, _) =
        prepared.start_report_reader(None, None).await.unwrap()
    else {
        panic!("explicit wait did not open its pinned reader");
    };
    assert_eq!(reader.target_ids(), &[full]);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn lost_short_report_reply_recovers_the_original_task_once() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let id = format!("assign-1234abcd{}", "b".repeat(24));
    let full = format!("task:{id}");
    let mut create = CREATE.to_vec();
    *create.last_mut().unwrap() = &id;
    successful_member(&fixture, binary, PANE, &create, None).await;
    let trace = fixture.trace.as_ref().unwrap();
    trace.take_all();
    trace.refuse_after(EXECUTE_ENTRY, RpcFault::LostCommittedReply, false, 0);
    let mut args = WRITE.to_vec();
    args[4] = "1234abcd";
    let result = successful_member(&fixture, binary, REVIEW_PANE, &args, Some(REPORT)).await;
    let calls = trace.take();
    assert_eq!(calls.first(), Some(&PREPARE_ENTRY), "{calls:?}");
    assert_eq!(
        calls.iter().filter(|&&call| call == EXECUTE_ENTRY).count(),
        2,
        "{calls:?}"
    );
    assert_eq!(result["result"]["report_id"], "report:matrix-report");
    let lookup = format!("azami task read '{full}' --team='{TEAM}' --history");
    assert_eq!(
        result["result"]["next_commands"],
        serde_json::json!([lookup])
    );
    let mut read_args = READ.to_vec();
    read_args[4] = &full;
    let read = successful_member(&fixture, binary, PANE, &read_args, None).await;
    let reports = read["result"]["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 1, "{read}");
    assert_eq!(reports[0]["task_id"], full);

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn seated_reads_recover_a_dropped_local_lookup_after_server_replacement() {
    use azami_worker::{hook_receipts::LocalHookReport, target_resolution::BUDGET};

    let binary = Path::new(CURRENT);
    let old_cli = std::env::var_os("AZAMI_TEST_SWAP_READ_CLI");
    let cli = old_cli.as_deref().map_or(binary, Path::new);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let reads = [
        &["task", "list", "--all"][..],
        &["team", "show"][..],
        &["member", "show"][..],
    ];
    for args in reads {
        successful_member(&fixture, cli, PANE, args, None).await;
    }

    let mut failures = Vec::new();
    for args in reads {
        stop(&mut worker).await;
        fixture.restart(binary).await;
        let local = tempfile::tempdir_in("/tmp").unwrap();
        fixture.member_runtime = Some(local.path().into());
        let listener = fixture.bind_local_terminal();
        let trace = fixture.trace.as_ref().unwrap();
        trace.take();

        let mut observed = trace.observation_replied.subscribe();
        let started = std::time::Instant::now();
        let ((status, result, elapsed), (local_worker, reconnected)) = tokio::join!(
            async {
                let (status, result) = fixture.invoke_from(cli, PANE, args, None, false).await;
                (status, result, started.elapsed())
            },
            async {
                let (request, peer) = listener.receive_hook(BUDGET).await.unwrap();
                assert!(matches!(request, LocalHookReport::ResolveTargets(_)));
                drop(peer);
                let local_worker = receipt_socket::serve_fixture_targets(listener, &fixture.socket);
                let worker = fixture_command(fixture.directory.path(), binary)
                    .env(azami_config::WORKER_PROVIDER_SOCKET_ENV, &fixture.socket)
                    .args(["--json", "worker", "start"])
                    .stdin(Stdio::null())
                    .stdout(fixture_log(fixture.directory.path(), "worker.log"))
                    .stderr(fixture_log(fixture.directory.path(), "worker.stderr.log"))
                    .kill_on_drop(true)
                    .spawn()
                    .unwrap();
                (local_worker, worker)
            },
        );
        worker = reconnected;
        let calls = trace.take();
        println!(
            "{args:?} exit={} elapsed_ms={} code={} reason={} Server={calls:?}",
            status.code().unwrap(),
            elapsed.as_millis(),
            result["code"],
            result["diagnostic"]["reason"],
        );
        if status.success() {
            assert_eq!(calls.last(), Some(&EXECUTE_ENTRY));
            assert!(
                calls[..calls.len() - 1]
                    .iter()
                    .all(|&route| route == PREPARE_ENTRY),
                "{calls:?}"
            );
        } else {
            failures.push((args, status.code(), result));
        }
        drop(local_worker);
        timeout(Duration::from_secs(5), observed.changed())
            .await
            .unwrap()
            .unwrap();
        fixture.member_runtime = None;
        successful_member(&fixture, cli, PANE, args, None).await;
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    assert!(failures.is_empty(), "{failures:?}");
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn task_close_reports_the_local_verification_stage() {
    use azami_worker::{
        hook_receipts::LocalHookReport,
        target_resolution::{self, BUDGET, Target},
    };

    let binary = Path::new(CURRENT);
    let close = ["task", "close", "task:matrix-task", "--team", TEAM];
    let phrase = "Verifying the Member seat timed out before the binding could be confirmed.";
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    successful_member(&fixture, binary, PANE, CREATE, None).await;
    successful_member(&fixture, binary, REVIEW_PANE, WRITE, Some(REPORT)).await;
    let pane = fixture_seating_view(&fixture)
        .await
        .unwrap()
        .panes
        .into_iter()
        .find(|row| row.pane.pane_id == PANE)
        .unwrap()
        .pane;
    let target = Target {
        source: PANE.into(),
        target: PANE.into(),
        source_session: Some(pane.session.session_id.clone()),
        session: Some(pane.session.session_id.clone()),
        source_window: pane.window_id.clone(),
        window: pane.window_id.clone(),
        shared_terminal: false,
    };
    std::fs::write(
        fixture.directory.path().join("config/azami/config.toml"),
        format!("version = 1\nserver_url = {:?}\n[client]\nunary_deadline_ms = 650\n[plugins.herdr.worker]\nenabled = true\n", fixture.origin),
    ).unwrap();
    let trace = fixture.trace.as_ref().unwrap();

    let mut stages = Vec::new();
    for (label, successful_lookups) in [("local_observation", 0), ("local_recheck", 1)] {
        let local = tempfile::tempdir_in("/tmp").unwrap();
        fixture.member_runtime = Some(local.path().into());
        let listener = fixture.bind_local_terminal();
        trace.take_all();
        let started = std::time::Instant::now();
        let invocation = fixture.invoke_from(binary, PANE, &close, None, false);
        let mut invocation = std::pin::pin!(invocation);
        let gate = async {
            for _ in 0..successful_lookups {
                let (request, peer) = listener.receive_hook(BUDGET).await.unwrap();
                assert!(matches!(request, LocalHookReport::ResolveTargets(_)));
                target_resolution::reply(peer, vec![target.clone()]).await;
            }
            let (request, peer) = listener.receive_hook(BUDGET).await.unwrap();
            assert!(matches!(request, LocalHookReport::ResolveTargets(_)));
            peer
        };
        let _held = tokio::select! {
            peer = gate => peer,
            result = &mut invocation => panic!("{label}: exited before the gate: {result:?}"),
        };
        let (status, result) = invocation.await;
        let calls = trace.take();
        println!(
            "{label} exit={:?} elapsed_ms={} code={} diagnostic={} message={} Server={calls:?}",
            status.code(),
            started.elapsed().as_millis(),
            result["code"],
            result["diagnostic"],
            result["message"]
        );
        assert_eq!(status.code(), Some(7), "{result}");
        assert_eq!(result["code"], "client_deadline_exceeded");
        assert_eq!(
            result["diagnostic"]["reason"],
            "member_verification_timed_out"
        );
        assert!(
            result["message"].as_str().unwrap().contains(phrase),
            "{result}"
        );
        assert_eq!(calls, [PREPARE_ENTRY].repeat(successful_lookups));
        stages.push(result["diagnostic"]["observation_stage"].clone());
    }
    fixture.member_runtime = None;
    {
        trace.take_all();
        let (arrived, _release) = trace.pause_request(PREPARE_ENTRY);
        let started = std::time::Instant::now();
        let invocation = fixture.invoke_from(binary, PANE, &close, None, false);
        let mut invocation = std::pin::pin!(invocation);
        tokio::select! {
            ready = arrived => ready.unwrap(),
            result = &mut invocation => panic!("prepare exited before gate: {result:?}"),
        }
        let (status, result) = invocation.await;
        let calls = trace.take();
        println!(
            "server_prepare exit={:?} elapsed_ms={} code={} diagnostic={} message={} Server={calls:?}",
            status.code(),
            started.elapsed().as_millis(),
            result["code"],
            result["diagnostic"],
            result["message"]
        );
        assert!(
            !status.success() && !result["message"].as_str().unwrap().contains(phrase),
            "{result}"
        );
        assert_eq!(calls, [PREPARE_ENTRY]);
    }

    let local = tempfile::tempdir_in("/tmp").unwrap();
    let worker_session = fixture.socket.with_file_name("fixture-leader-session");
    fixture.socket = local.path().join("local-herdr");
    let local_herdr = start_fake_herdr(&fixture.socket);
    fixture.member_runtime = Some(local.path().into());
    let _local = fixture.publish_local_terminal();
    std::fs::write(&worker_session, "").unwrap();
    let observer = fixture_worker_client(&fixture);
    let reviewer = serde_json::json!(["fixture", "codex", REVIEW_SESSION]).to_string();
    let source = azami_cli::enrolled_create_source((REVIEW_PANE, &reviewer), &()).unwrap();
    timeout(Duration::from_secs(12), async {
        loop {
            let view = fixture_enrolled_view(&observer, &source).await;
            if worker_session.with_extension("observed").exists()
                && view.is_some_and(|view| {
                    !view
                        .panes
                        .iter()
                        .any(|entry| entry.pane.pane_id == PANE && entry.pane.session.is_set())
                })
            {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the living Worker read the gap and published the caller without a session");
    assert!(worker.try_wait().unwrap().is_none());
    trace.take_all();
    let started = std::time::Instant::now();
    let (status, result) = fixture.invoke_from(binary, PANE, &close, None, false).await;
    let calls = trace.take();
    println!(
        "worker_projection_absent exit={:?} elapsed_ms={} code={} diagnostic={} message={} Server={calls:?}",
        status.code(),
        started.elapsed().as_millis(),
        result["code"],
        result["diagnostic"],
        result["message"]
    );
    assert!(
        !status.success() && !result["message"].as_str().unwrap().contains(phrase),
        "{result}"
    );
    assert!(!calls.contains(&EXECUTE_ENTRY), "{calls:?}");

    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    local_herdr.abort();
    herdr.abort();
    assert_eq!(
        stages,
        ["local_observation", "local_recheck"].map(serde_json::Value::from)
    );
}

#[cfg(feature = "bundled-herdr")]
async fn message_display_text(
    fixture: &Fixture,
    pane: &str,
    language: &str,
    args: &[&str],
    body: Option<&str>,
) -> (String, String) {
    let mut child = fixture
        .member_command(Path::new(CURRENT), pane)
        .env_remove(azami_config::CLIENT_TOKEN_ENV)
        .args(["--lang", language])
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
    let output = timeout(Duration::from_secs(10), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_display_distinguishes_an_unconfirmed_write_from_a_missing_window() {
    let binary = Path::new(CURRENT);
    let fixture = Fixture::start_with_reader_lifetime(binary, false, None, true, None).await;
    std::fs::write(fixture.socket.with_file_name("native-delivery-windows"), "").unwrap();
    let herdr = start_fake_herdr(&fixture.socket);
    let (mut fixture, mut worker, herdr) = seat_fixture(fixture, binary, herdr).await;
    let args = ["message", "write", "member", "reviewer", "--team", TEAM];
    let (live, _) =
        message_display_text(&fixture, PANE, "en", &args, Some("Live window control.")).await;
    std::fs::write(fixture.socket.with_file_name("fixture-review-hidden"), "").unwrap();
    timeout(Duration::from_secs(8), async {
        loop {
            if fixture_seating_view(&fixture).await.is_some_and(|view| {
                view.panes
                    .iter()
                    .all(|pane| pane.pane.pane_id != REVIEW_PANE)
            }) {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the Worker publishes the missing window");

    let (en, _) =
        message_display_text(&fixture, PANE, "en", &args, Some("English missing window.")).await;
    let (ja, _) = message_display_text(
        &fixture,
        PANE,
        "ja",
        &args,
        Some("Japanese missing window."),
    )
    .await;
    let listed = timeout(Duration::from_secs(8), async {
        loop {
            let outbox = successful_member(
                &fixture,
                binary,
                PANE,
                &["message", "list", "--team", TEAM],
                None,
            )
            .await;
            let rows = outbox["messages"].as_array().unwrap();
            if let Some(message) = rows.iter().find(|row| {
                row["reason"] == "The recipient's seated window is no longer available."
                    && row["preview"] == "English missing window."
            }) {
                break message.clone();
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the sent list records the missing window");
    let id = listed["message_id"].as_str().unwrap();
    let command_id = id.strip_prefix("message:").unwrap();
    let looked_up = successful_member(
        &fixture,
        binary,
        PANE,
        &["message", "write", "-c", command_id, "--team", TEAM],
        None,
    )
    .await;
    assert_eq!(
        looked_up["result"]["delivery_stage"], "waiting",
        "{looked_up}"
    );
    assert!(
        looked_up["result"].get("notice_reason").is_none(),
        "{looked_up}"
    );
    let (list_en, _) = message_display_text(
        &fixture,
        PANE,
        "en",
        &["message", "list", "--team", TEAM],
        None,
    )
    .await;
    let (list_ja, _) = message_display_text(
        &fixture,
        PANE,
        "ja",
        &["message", "list", "--team", TEAM],
        None,
    )
    .await;
    println!(
        "LIVE_WRITE_EN {live}\nMISSING_WRITE_EN {en}\nMISSING_WRITE_JA {ja}\nLATER_JSON {listed}\nLATER_EN {list_en}\nLATER_JA {list_ja}"
    );
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    assert!(live.contains("Window delivery is unconfirmed."), "{live}");
    assert!(
        !live.contains("The recipient's seated window is no longer available."),
        "{live}"
    );
    assert!(
        en.contains(
            "The recipient's seated window is no longer available. The Message is still pending."
        ),
        "{en}"
    );
    assert!(
        ja.contains("宛先の窓が見つかりません。便りは保留中です。"),
        "{ja}"
    );
    assert!(
        list_en.contains("The recipient's seated window is no longer available."),
        "{list_en}"
    );
    assert!(list_ja.contains("宛先の窓が見つかりません。"), "{list_ja}");
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_display_exact_and_history_reads_identify_the_sending_team() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let source = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["team", "create", "message-display-source"],
        None,
    )
    .await;
    let source_team = source["result"]["team_id"].as_str().unwrap();
    let short = azami_formation::ShortReference::from_team_id(source_team).unwrap();
    let sent = successful_member(
        &fixture,
        binary,
        SUCCESSOR_PANE,
        &["message", "write", TEAM, "--team", source_team],
        Some("Cross-Team display fixture."),
    )
    .await;
    let id = sent["result"]["message_id"].as_str().unwrap();
    let exact = ["message", "read", id, "--team", TEAM];
    let history = ["message", "read", "--history", "--team", TEAM];
    let json = successful_member(&fixture, binary, PANE, &exact, None).await;
    assert_eq!(json["result"]["messages"][0]["source_team_id"], source_team);
    println!("SENDING_TEAM_ID {source_team} SHORT {short}");
    let mut outputs = Vec::new();
    for (mode, args) in [("EXACT", exact.as_slice()), ("HISTORY", history.as_slice())] {
        for (language, label) in [("en", "From "), ("ja", "送信元 ")] {
            let (text, _) = message_display_text(&fixture, PANE, language, args, None).await;
            println!("{mode}_{language} {text}");
            outputs.push((text, format!("{label}{short} / lead")));
        }
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    for (text, sender) in outputs {
        assert!(text.contains(&sender), "{text}");
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[cfg(feature = "bundled-herdr")]
#[tokio::test]
#[ignore = "requires the previous enrollment-capable binary"]
async fn message_display_keeps_delivery_compatible_across_builds() {
    let previous = PathBuf::from(std::env::var_os("AZAMI_TEST_PREVIOUS_ENROLLED_BINARY").unwrap());
    let current = Path::new(CURRENT);
    for (server, worker) in [(current, previous.as_path()), (&previous, current)] {
        let mut fixture = Fixture::start(current, false).await;
        if server != current {
            fixture.restart(server).await;
        }
        let capture = fixture.directory.path().join("native-input");
        let mut peer = managed_fixture_peer(&fixture, MANAGED_REVIEW_SESSION, Some(&capture)).await;
        let (_foreground, updates) = tokio::sync::watch::channel(peer.observation());
        let herdr = start_fake_herdr_with_review_session(&fixture.socket, "fixture", Some(updates));
        if worker != current {
            let config = fixture.directory.path().join("config");
            azami_config::prepare_worker_adapter(
                &config.join("azami/config.toml"),
                "herdr",
                true,
                None,
            )
            .unwrap()()
            .unwrap();
            herdr_registration::register(&config);
        }
        let enrollment = register_worker(&fixture).await;
        let mut worker = seat_enrolled_fixture(&fixture, worker, enrollment).await;
        let body = "A Message crosses the Server and Worker version boundary.";
        let sent = send_fixture_direct_message(&fixture, current, body).await;
        await_fixture_native_input(&capture, body).await;
        let message = sent["result"]["message_id"].as_str().unwrap();
        let read = successful_member(
            &fixture,
            current,
            REVIEW_PANE,
            &["message", "read", message, "--team", TEAM],
            None,
        )
        .await;
        assert_eq!(read["result"]["messages"][0]["source_team_id"], TEAM);
        assert_eq!(read["result"]["messages"][0]["body"], body);
        stop(&mut worker).await;
        peer.process.kill().await.unwrap();
        stop(&mut fixture.server).await;
        herdr.abort();
    }
}

#[tokio::test]
#[cfg(feature = "bundled-herdr")]
async fn message_display_inbox_hint_points_to_unconfirmed_history_rows() {
    let binary = Path::new(CURRENT);
    let (mut fixture, mut worker, herdr) = credential_fixture().await;
    let (message, _) = seed_message(&fixture, binary).await;
    let reference = azami_formation::ShortReference::from_message_id(&message)
        .unwrap()
        .to_string();
    let show = ["task", "list", "--team", TEAM];
    let history = ["message", "read", "--history", "--team", TEAM];
    let json = successful_member(&fixture, binary, REVIEW_PANE, &history, None).await;
    let item = &json["result"]["messages"][0];
    assert_eq!(item["message_id"], message);
    assert!(item.get("notice_state").is_none(), "{json}");
    let mut outputs = Vec::new();
    for (language, marker, hint_prefix) in [
        (
            "en",
            "Window delivery unconfirmed",
            "Receipt is unconfirmed for 1 Message.",
        ),
        (
            "ja",
            "窓への配送未確認",
            "受け取りを確認できていない便りが 1 通あります。",
        ),
    ] {
        let (_, before) = message_display_text(&fixture, REVIEW_PANE, language, &show, None).await;
        let (inbox, _) =
            message_display_text(&fixture, REVIEW_PANE, language, &history, None).await;
        let (_, after) = message_display_text(&fixture, REVIEW_PANE, language, &show, None).await;
        println!("HINT_{language} {before}\nINBOX_{language} {inbox}\nAFTER_{language} {after}");
        assert_eq!(before, after, "history does not confirm window delivery");
        assert!(before.contains("azami message read --history"), "{before}");
        assert!(before.starts_with(hint_prefix), "{before}");
        let (exact, _) = message_display_text(
            &fixture,
            REVIEW_PANE,
            language,
            &["message", "read", &message, "--team", TEAM],
            None,
        )
        .await;
        assert!(!exact.contains(marker), "{exact}");
        outputs.push((inbox, marker));
    }
    stop(&mut worker).await;
    stop(&mut fixture.server).await;
    herdr.abort();
    for (inbox, marker) in outputs {
        assert!(
            inbox
                .lines()
                .any(|line| line.contains(&reference) && line.contains(marker)),
            "{inbox}"
        );
    }
}
