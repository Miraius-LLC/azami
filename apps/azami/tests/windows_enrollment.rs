#![cfg(windows)]

use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, Response, Uri, header},
};
use axum_server::tls_rustls::RustlsConfig;
use azami_config::{
    CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget, OsKeyring,
};
use azami_protocol::{
    CODE_ENROLLMENT_CAPABILITY, WORKER_ENROLLMENT_INSPECTION_CAPABILITY,
    azami::v1::{
        CODE_ENROLLMENT_SERVICE_COMPLETE_SPEC, CODE_ENROLLMENT_SERVICE_RESUME_SPEC,
        CodeEnrollmentAttempt, CodeEnrollmentEffect, CodeEnrollmentResponse,
        CompleteCodeEnrollmentRequest, EnrollmentScope, HANDSHAKE_SERVICE_HANDSHAKE_SPEC,
        HandshakeResponse, InspectWorkerEnrollmentResponse, PeerCompatibility,
        WORKER_SERVICE_INSPECT_WORKER_ENROLLMENT_SPEC,
        code_enrollment_attempt::State as CodeEnrollmentState, code_enrollment_response,
        handshake_response,
    },
};
use buffa::Message;
use secrecy::ExposeSecret as _;
use tokio::{
    io::AsyncReadExt as _, net::windows::named_pipe::ServerOptions, process::Command, time::timeout,
};

const NODE: &str = "node:0123456789abcdef";
const BEARER: &str = "fixture-new-worker-bearer";
const OLD: &str = "fixture-old-worker-bearer";
const PROFILE_PATH: &str = "azami\\worker";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy)]
enum AfterComplete {
    WithdrawInspection,
    PreventOriginWrite,
}

struct Peer {
    origin: String,
    worker_dir: PathBuf,
    capabilities: Mutex<Vec<&'static str>>,
    calls: Mutex<Vec<String>>,
    completed: AtomicUsize,
    after_complete: Option<AfterComplete>,
    replace: bool,
    #[cfg(feature = "bundled-herdr")]
    worker_events: Mutex<Option<tokio::sync::mpsc::UnboundedSender<WorkerEvent>>>,
}

#[cfg(feature = "bundled-herdr")]
#[derive(Debug, PartialEq, Eq)]
enum WorkerEvent {
    Connected {
        generation: String,
        observes: bool,
        display_name: Option<String>,
    },
    Observation(String),
    Heartbeat(String),
}

fn protobuf(value: &impl Message) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/proto")
        .body(Body::from(value.encode_to_vec()))
        .unwrap()
}

async fn rpc(
    State(peer): State<Arc<Peer>>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    let procedure = uri.path();
    peer.calls.lock().unwrap().push(procedure.to_owned());
    #[cfg(feature = "bundled-herdr")]
    if let Some(events) = peer.worker_events.lock().unwrap().as_ref()
        && let Some(response) = worker_rpc(procedure, &body, events)
    {
        assert_eq!(headers[header::AUTHORIZATION], format!("Bearer {BEARER}"));
        return response;
    }
    if procedure == HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure {
        return protobuf(&HandshakeResponse {
            peer: PeerCompatibility {
                version: 1,
                minimum_supported_version: 1,
                capabilities: peer
                    .capabilities
                    .lock()
                    .unwrap()
                    .iter()
                    .copied()
                    .map(str::to_owned)
                    .collect(),
                ..Default::default()
            }
            .into(),
            outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
            ..Default::default()
        });
    }
    if procedure == WORKER_SERVICE_INSPECT_WORKER_ENROLLMENT_SPEC.procedure {
        assert_eq!(headers[header::AUTHORIZATION], format!("Bearer {BEARER}"));
        return protobuf(&InspectWorkerEnrollmentResponse {
            node_id: NODE.into(),
            ..Default::default()
        });
    }
    if procedure == CODE_ENROLLMENT_SERVICE_COMPLETE_SPEC.procedure {
        let request = CompleteCodeEnrollmentRequest::decode_from_slice(&body).unwrap();
        assert_eq!(request.candidates[0].bearer.as_slice(), BEARER.as_bytes());
        assert_eq!(peer.completed.fetch_add(1, Ordering::SeqCst), 0);
        match peer.after_complete {
            Some(AfterComplete::WithdrawInspection) => peer
                .capabilities
                .lock()
                .unwrap()
                .retain(|&id| id != WORKER_ENROLLMENT_INSPECTION_CAPABILITY),
            Some(AfterComplete::PreventOriginWrite) | None => {}
        }
    } else {
        assert_eq!(procedure, CODE_ENROLLMENT_SERVICE_RESUME_SPEC.procedure);
    }
    let state = if peer.completed.load(Ordering::SeqCst) == 0 {
        CodeEnrollmentState::Approved
    } else {
        CodeEnrollmentState::Active
    };
    protobuf(&CodeEnrollmentResponse {
        outcome: Some(code_enrollment_response::Outcome::Attempt(Box::new(
            CodeEnrollmentAttempt {
                attempt_id: "fixture-attempt".into(),
                origin: peer.origin.clone(),
                state: state.into(),
                expires_at_unix_ms: 9_999_999_999_999,
                effects: vec![CodeEnrollmentEffect {
                    scope: EnrollmentScope::Worker.into(),
                    node_id: Some(NODE.into()),
                    credential_id: Some("fixture-worker-credential".into()),
                    replaces_existing_node: peer.replace,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ))),
        ..Default::default()
    })
}

#[cfg(feature = "bundled-herdr")]
fn worker_rpc(
    procedure: &str,
    body: &[u8],
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
) -> Option<Response<Body>> {
    use azami_protocol::{
        WORKER_CONNECTION_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY,
        azami::v1::{
            HandshakeRequest, ReportObservationsRequest, ReportObservationsResponse,
            WORKER_SERVICE_REPORT_OBSERVATIONS_SPEC, WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC,
            WORKER_SERVICE_WORKER_HEARTBEAT_SPEC, WorkerConnection, WorkerHeartbeatRequest,
            WorkerHeartbeatResponse, report_observations_response,
        },
    };

    match procedure {
        value if value == HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure => {
            let request = HandshakeRequest::decode_from_slice(body).unwrap();
            let worker = request.worker.as_option()?;
            let observes = request
                .peer
                .capabilities
                .iter()
                .any(|capability| capability == WORKER_OBSERVATIONS_CAPABILITY);
            let generation = if observes { "with-host" } else { "cli-only" }.to_owned();
            events
                .send(WorkerEvent::Connected {
                    generation: generation.clone(),
                    observes,
                    display_name: worker.display_name.clone(),
                })
                .unwrap();
            Some(protobuf(&HandshakeResponse {
                peer: PeerCompatibility {
                    version: 1,
                    minimum_supported_version: 1,
                    capabilities: vec![
                        WORKER_CONNECTION_CAPABILITY.to_owned(),
                        WORKER_OBSERVATIONS_CAPABILITY.to_owned(),
                    ],
                    ..Default::default()
                }
                .into(),
                worker: WorkerConnection {
                    node_id: NODE.into(),
                    generation,
                    ..Default::default()
                }
                .into(),
                outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
                ..Default::default()
            }))
        }
        value if value == WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC.procedure => {
            // The hosted Worker opens this stream before publishing observations.
            // Leave it open without offers while the fixture checks the restart.
            struct IdleDeliveries;
            impl connectrpc::client::Stream for IdleDeliveries {
                type Item = Result<Bytes, std::convert::Infallible>;

                fn poll_next(
                    self: std::pin::Pin<&mut Self>,
                    _: &mut std::task::Context<'_>,
                ) -> std::task::Poll<Option<Self::Item>> {
                    std::task::Poll::Pending
                }
            }
            Some(
                Response::builder()
                    .header(header::CONTENT_TYPE, "application/connect+proto")
                    .body(Body::from_stream(IdleDeliveries))
                    .unwrap(),
            )
        }
        value if value == WORKER_SERVICE_REPORT_OBSERVATIONS_SPEC.procedure => {
            let request = ReportObservationsRequest::decode_from_slice(body).unwrap();
            events
                .send(WorkerEvent::Observation(request.connection_generation))
                .unwrap();
            Some(protobuf(&ReportObservationsResponse {
                outcome: Some(report_observations_response::Outcome::AcceptedSequence(
                    request.sequence,
                )),
                ..Default::default()
            }))
        }
        value if value == WORKER_SERVICE_WORKER_HEARTBEAT_SPEC.procedure => {
            let request = WorkerHeartbeatRequest::decode_from_slice(body).unwrap();
            events
                .send(WorkerEvent::Heartbeat(request.connection_generation))
                .unwrap();
            Some(protobuf(&WorkerHeartbeatResponse::default()))
        }
        _ => None,
    }
}

fn set_read_only(path: &Path, read_only: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions).unwrap();
}

struct Fixture {
    peer: Arc<Peer>,
    profile: tempfile::TempDir,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Fixture {
    async fn new(after_complete: Option<AfterComplete>, replace: bool) -> Self {
        let profile = azami_config::test_fixtures::windows_profile().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = Arc::new(Peer {
            origin: format!("https://{}", listener.local_addr().unwrap()),
            worker_dir: profile.path().join(PROFILE_PATH),
            capabilities: Mutex::new(vec![
                CODE_ENROLLMENT_CAPABILITY,
                WORKER_ENROLLMENT_INSPECTION_CAPABILITY,
            ]),
            calls: Mutex::new(Vec::new()),
            completed: AtomicUsize::new(0),
            after_complete,
            replace,
            #[cfg(feature = "bundled-herdr")]
            worker_events: Mutex::new(None),
        });
        let mut ca = rcgen::CertificateParams::default();
        ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let ca_key = rcgen::KeyPair::generate().unwrap();
        let issuer = rcgen::CertifiedIssuer::self_signed(ca, ca_key).unwrap();
        let leaf = rcgen::CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
        let key = rcgen::KeyPair::generate().unwrap();
        let leaf = leaf.signed_by(&key, &issuer).unwrap();
        let tls = RustlsConfig::from_pem(leaf.pem().into_bytes(), key.serialize_pem().into_bytes())
            .await
            .unwrap();
        let server = axum_server::from_tcp_rustls(listener, tls).unwrap();
        let router = Router::new().fallback(rpc).with_state(Arc::clone(&peer));
        let server = tokio::spawn(server.serve(router.into_make_service()));
        let fixture = Self {
            peer,
            profile,
            server,
        };
        fs::write(fixture.profile.path().join("trusted.pem"), issuer.pem()).unwrap();
        fixture
    }

    fn command(&self) -> Command {
        let mut command = self.binary();
        command.args(["--lang", "en"]);
        command
    }

    fn binary(&self) -> Command {
        let root = self.profile.path();
        let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
        command
            .env("LOCALAPPDATA", root)
            .env("AZAMI_TEST_SERVICE_HOME", root)
            .env("SSL_CERT_FILE", root.join("trusted.pem"))
            // A matching explicit origin must not mask a missing saved origin on resume.
            .env("AZAMI_SERVER_URL", &self.peer.origin)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env_remove("AZAMI_TOKEN")
            .current_dir(root)
            .kill_on_drop(true);
        const { assert!(azami_config::TEST_FIXTURES_ENABLED) };
        fs::write(root.join(".azami-service-fixture"), "").unwrap();
        command
    }

    fn target(&self) -> CredentialTarget {
        CredentialTarget::new(&self.peer.origin, CredentialScope::Worker).unwrap()
    }

    fn seed_command(&self) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "seed_pending_in_child"])
            .env("LOCALAPPDATA", self.profile.path())
            .env("AZAMI_TEST_ENROLLMENT_ORIGIN", &self.peer.origin)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .kill_on_drop(true);
        command
    }

    async fn seed_origin(&self, origin: &str) {
        let output = self
            .seed_command()
            .env("AZAMI_TEST_ENROLLMENT_SAVED_ORIGIN", origin)
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    async fn seed(&self, bearer: &str) {
        let output = self
            .seed_command()
            .env("AZAMI_TEST_ENROLLMENT_BEARER", bearer)
            .env(
                "AZAMI_TEST_ENROLLMENT_REPLACE",
                if self.peer.replace { "1" } else { "0" },
            )
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(snapshot(&self.peer.worker_dir.join("credentials")).len(), 2);
    }

    async fn join(&self) -> (ExitStatus, String) {
        self.join_with_config(None).await
    }

    async fn join_with_config(&self, config: Option<&Path>) -> (ExitStatus, String) {
        static PIPE: AtomicUsize = AtomicUsize::new(0);
        let suffix = PIPE.fetch_add(1, Ordering::Relaxed);
        // Rust recognizes MSYS PTY handles on Windows. These local pipes exercise its
        // actual CLI terminal gate without loading a terminal emulator or sending input.
        let name = |side| {
            format!(
                r"\\.\pipe\msys-azami-{}-{suffix}-pty-{side}",
                std::process::id()
            )
        };
        let input_name = name("input");
        let output_name = name("output");
        let _input = ServerOptions::new()
            .reject_remote_clients(true)
            .access_inbound(false)
            .create(&input_name)
            .unwrap();
        let mut output = ServerOptions::new()
            .reject_remote_clients(true)
            .access_outbound(false)
            .create(&output_name)
            .unwrap();
        let child_input = OpenOptions::new().read(true).open(input_name).unwrap();
        let child_output = OpenOptions::new().write(true).open(output_name).unwrap();
        output.connect().await.unwrap();
        let mut command = self.command();
        command
            .args(["node", "add", &self.peer.origin])
            .stdin(Stdio::from(child_input))
            .stderr(Stdio::from(child_output))
            .stdout(Stdio::null());
        if self.peer.replace {
            command.arg("--replace");
        }
        if let Some(path) = config {
            command.arg("--config").arg(path);
        }
        let mut child = command.spawn().unwrap();
        drop(command);
        timeout(TIMEOUT, async {
            let mut error = String::new();
            let (_, status) =
                tokio::try_join!(output.read_to_string(&mut error), child.wait()).unwrap();
            (status, error)
        })
        .await
        .expect("Worker registration did not finish")
    }
}

#[tokio::test]
async fn unattended_setup_names_the_saved_worker_deployment_without_restarting() {
    let fixture = Fixture::new(None, false).await;
    let root = fixture.profile.path();
    let saved = root.join("deployment.toml");
    fs::write(&saved, "[worker]\nheartbeat_interval_ms = 500 # keep\n").unwrap();
    fixture.seed(BEARER).await;
    let (status, diagnostic) = fixture.join_with_config(Some(&saved)).await;
    assert!(status.success(), "{diagnostic}");
    let name = std::env::var("COMPUTERNAME").unwrap();
    let output = fixture
        .binary()
        .env("COMPUTERNAME", &name)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("CLAUDE_CONFIG_DIR", root.join(".claude"))
        .env("CODEX_HOME", root.join(".codex"))
        .env("PATH", root.join("bin"))
        .args(["--lang", "en", "setup", "--yes"])
        .output()
        .await
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Machine name saved"), "{stdout}");
    assert!(stdout.contains("azami worker restart"), "{stdout}");
    let deployment = azami_config::load_worker_deployment(&saved).unwrap();
    assert_eq!(
        azami_config::worker_display_name(Some(&deployment), None, None)
            .unwrap()
            .as_deref(),
        Some(name.trim_suffix(".local"))
    );
    assert!(!root.join("config/azami/worker.toml").exists());
    assert_eq!(
        fs::read_to_string(root.join("scheduler-fixture-starts")).unwrap(),
        "start\n"
    );
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
#[ignore = "uses the managed Worker pipes for an isolated Windows logon"]
async fn removing_herdr_stops_observation_and_restarts_without_host_io() {
    use azami_protocol::azami::v1::{
        WORKER_SERVICE_REPORT_OBSERVATIONS_SPEC, WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC,
    };
    use tokio::time::{Instant, timeout_at};
    use winsafe::{EnumWindows, HPROCESSLIST, co};

    fn visible_windows() -> std::collections::BTreeSet<(String, u32)> {
        let mut windows = std::collections::BTreeSet::new();
        EnumWindows(|window| {
            if window.IsWindowVisible() {
                windows.insert((format!("{window:?}"), window.GetWindowThreadProcessId().1));
            }
            true
        })
        .unwrap();
        windows
    }

    let assert_no_new_windows = |before: &std::collections::BTreeSet<_>| {
        let current = visible_windows();
        let new = current.difference(before).count();
        println!("New visible windows: {new}");
        assert_eq!(new, 0, "the login Worker opened a visible window");
    };

    let fixture = Fixture::new(None, false).await;
    let root = fixture.profile.path();
    let config = root.join(".config/azami/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(
        &config,
        "version = 1\n[plugins.herdr.worker]\nenabled = true\n",
    )
    .unwrap();
    fs::create_dir(root.join(".codex")).unwrap();
    fs::create_dir(root.join(".claude")).unwrap();
    let host_pipe = format!(r"\\.\pipe\azami-uninstall-fixture-{}", std::process::id());
    let host = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&host_pipe)
        .unwrap();
    let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
    *fixture.peer.worker_events.lock().unwrap() = Some(send);
    let command = || {
        let mut command = fixture.binary();
        command
            .env_remove("XDG_CONFIG_HOME")
            .env("USERPROFILE", root)
            .env("HOME", root)
            .env("CODEX_HOME", root.join(".codex"))
            .env("CLAUDE_CONFIG_DIR", root.join(".claude"))
            .env("HERDR_SOCKET_PATH", &host_pipe)
            .env("HERDR_BIN_PATH", std::env::current_exe().unwrap());
        command
    };

    fixture.seed(BEARER).await;
    let (status, diagnostic) = fixture.join().await;
    assert!(status.success(), "{diagnostic}");
    let deadline = Instant::now() + Duration::from_secs(30);
    let starts = root.join("scheduler-fixture-starts");
    assert_eq!(fs::read_to_string(&starts).unwrap(), "start\n");
    let before = visible_windows();
    let mut old = command().arg("worker-login").spawn().unwrap();
    async fn next(
        events: &mut tokio::sync::mpsc::UnboundedReceiver<WorkerEvent>,
        deadline: Instant,
    ) -> WorkerEvent {
        timeout_at(deadline, events.recv())
            .await
            .expect("the Worker did not reach the next phase")
            .expect("the fixture stopped serving")
    }
    assert_eq!(
        next(&mut events, deadline).await,
        WorkerEvent::Connected {
            generation: "with-host".into(),
            observes: true,
            display_name: None,
        }
    );
    loop {
        if next(&mut events, deadline).await == WorkerEvent::Observation("with-host".into()) {
            break;
        }
    }
    assert_no_new_windows(&before);
    let removed = timeout_at(
        deadline,
        command().args(["plugin", "uninstall", "herdr"]).output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(removed.status.success(), "{removed:?}");
    assert!(
        timeout_at(deadline, old.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("enabled = false")
    );
    // The Scheduler fixture records the real restart request. Drive its
    // worker-login action ourselves to keep a handle even when an assertion fails.
    assert_eq!(fs::read_to_string(&starts).unwrap(), "start\nstart\n");
    while events.try_recv().is_ok() {}
    fixture.peer.calls.lock().unwrap().clear();

    fs::write(
        config.with_file_name("worker.toml"),
        "[worker]\ndisplay_name = \"build-box\"\n",
    )
    .unwrap();
    let restart = async {
        let mut worker = command()
            .env_remove("HOME")
            .env_remove("AZAMI_SERVER_URL")
            .arg("worker-login")
            .spawn()
            .unwrap();
        assert_eq!(
            next(&mut events, deadline).await,
            WorkerEvent::Connected {
                generation: "cli-only".into(),
                observes: false,
                display_name: Some("build-box".into()),
            }
        );
        assert_eq!(
            next(&mut events, deadline).await,
            WorkerEvent::Heartbeat("cli-only".into())
        );
        assert_no_new_windows(&before);
        let pid = worker.id().unwrap();
        let mut snapshot =
            HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None).unwrap();
        assert_eq!(
            snapshot
                .iter_processes()
                .map(Result::unwrap)
                .filter(|entry| entry.th32ParentProcessID == pid)
                .count(),
            0
        );
        let stopped = command().args(["worker", "stop"]).output().await.unwrap();
        assert!(stopped.status.success(), "{stopped:?}");
        assert!(worker.wait().await.unwrap().success());
        let calls = fixture.peer.calls.lock().unwrap();
        assert_eq!(
            calls
                .iter()
                .filter(|call| {
                    call.as_str() == WORKER_SERVICE_REPORT_OBSERVATIONS_SPEC.procedure
                        || call.as_str() == WORKER_SERVICE_SUBSCRIBE_DELIVERIES_SPEC.procedure
                })
                .count(),
            0
        );
    };
    timeout_at(deadline, async {
        tokio::select! {
            biased;
            accepted = host.connect() => panic!("disabled Worker contacted Herdr: {accepted:?}"),
            () = restart => {}
        }
    })
    .await
    .unwrap();
    assert_no_new_windows(&before);
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
        OsKeyring.forget(&self.target()).unwrap();
        if matches!(
            self.peer.after_complete,
            Some(AfterComplete::PreventOriginWrite)
        ) {
            let path = self.peer.worker_dir.join("worker-origin");
            if path.exists() {
                set_read_only(&path, false);
            }
        }
    }
}

#[test]
fn seed_pending_in_child() {
    let Ok(origin) = std::env::var("AZAMI_TEST_ENROLLMENT_ORIGIN") else {
        return;
    };
    if let Ok(saved) = std::env::var("AZAMI_TEST_ENROLLMENT_SAVED_ORIGIN") {
        let path = azami_config::worker_origin_path(None, None).unwrap();
        azami_config::save_worker_origin(&path, &saved).unwrap();
        return;
    }
    let bearer = std::env::var("AZAMI_TEST_ENROLLMENT_BEARER").unwrap();
    let replace = std::env::var("AZAMI_TEST_ENROLLMENT_REPLACE").unwrap() == "1";
    let slot = CredentialStore::from_environment()
        .lock_pending_enrollment(&origin)
        .unwrap();
    let pending = serde_json::json!({
        "scopes":"Worker",
        "replace":replace,
        "start_id":"fixture-start",
        "proof":vec![7;32],
        "worker":bearer,
        "replace_node":replace.then_some(NODE),
        "attempt_id":"fixture-attempt",
        "effects":[{"worker":true,"node_id":NODE,"credential_id":"fixture-worker-credential"}],
        "complete_started":false,
        "active":false
    });
    slot.save(&pending.to_string().into()).unwrap();
    let profile = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    let worker = profile.join(PROFILE_PATH);
    // Held directory handles and the origin-scoped writer lock are independent.
    assert!(fs::rename(&worker, worker.with_file_name("replaced-worker")).is_err());
    assert!(matches!(
        CredentialStore::from_environment().lock_pending_enrollment(&origin),
        Err(azami_config::CredentialError::EnrollmentBusy)
    ));
}

fn snapshot(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut result = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            result.insert(PathBuf::from(entry.file_name()), Vec::new());
            result.extend(
                snapshot(&entry.path()).into_iter().map(|(path, contents)| {
                    (PathBuf::from(entry.file_name()).join(path), contents)
                }),
            );
        } else {
            result.insert(
                PathBuf::from(entry.file_name()),
                fs::read(entry.path()).unwrap(),
            );
        }
    }
    result
}

#[tokio::test]
async fn missing_each_enrollment_capability_preserves_windows_cli_state() {
    for (capability, code) in [
        (CODE_ENROLLMENT_CAPABILITY, "code_enrollment_unsupported"),
        (
            WORKER_ENROLLMENT_INSPECTION_CAPABILITY,
            "client_protocol_incompatible",
        ),
    ] {
        let fixture = Fixture::new(None, false).await;
        fixture
            .peer
            .capabilities
            .lock()
            .unwrap()
            .retain(|&id| id != capability);
        let target = fixture.target();
        assert!(OsKeyring.read(&target).unwrap().is_none());
        for seeded in [false, true] {
            if seeded {
                fixture.seed(BEARER).await;
                fixture.seed_origin(&fixture.peer.origin).await;
                OsKeyring.write(&target, &OLD.into()).unwrap();
            }
            let worker_dir = &fixture.peer.worker_dir;
            let state = || {
                worker_dir
                    .try_exists()
                    .unwrap()
                    .then(|| snapshot(worker_dir))
            };
            let before = state();
            let held_pending_lock = seeded.then(|| {
                let credentials = fixture.peer.worker_dir.join("credentials");
                let (lock, _) = snapshot(&credentials)
                    .into_iter()
                    .find(|(path, _)| {
                        path.extension()
                            .is_some_and(|extension| extension == "lock")
                    })
                    .expect("seeded pending slot owns a lock");
                let file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(credentials.join(lock))
                    .unwrap();
                file.try_lock().unwrap();
                file
            });
            let (exit, diagnostic) = fixture.join().await;
            drop(held_pending_lock);
            assert_eq!(exit.code(), Some(13), "{diagnostic}");
            assert!(
                diagnostic.starts_with(code) && diagnostic.contains("retry_safe: false"),
                "{diagnostic}"
            );
            assert_eq!(
                *fixture.peer.calls.lock().unwrap(),
                [HANDSHAKE_SERVICE_HANDSHAKE_SPEC.procedure]
            );
            fixture.peer.calls.lock().unwrap().clear();
            assert_eq!(state(), before);
            let saved = OsKeyring.read(&target).unwrap();
            assert_eq!(
                saved.as_ref().map(|secret| secret.expose_secret()),
                seeded.then_some(OLD)
            );
        }
    }
}

#[tokio::test]
async fn windows_origin_mismatch_explains_how_to_switch_servers() {
    let fixture = Fixture::new(None, false).await;
    let saved = fixture.peer.worker_dir.join("worker-origin");
    let saved_origin = "https://original.example.test";
    fixture.seed_origin(saved_origin).await;
    let before = fs::read(&saved).unwrap();
    let (exit, diagnostic) = fixture.join().await;
    assert_eq!(exit.code(), Some(5), "{diagnostic}");
    assert!(
        diagnostic.starts_with("enrollment_worker_origin_changed:"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("To switch"), "{diagnostic}");
    assert!(
        diagnostic.contains("next: azami node delete"),
        "{diagnostic}"
    );
    assert!(
        diagnostic.contains(&format!("next: azami node add '{}'", fixture.peer.origin)),
        "{diagnostic}"
    );
    assert!(
        !diagnostic.contains("--replace") && !diagnostic.contains("legacy"),
        "{diagnostic}"
    );
    assert_eq!(fs::read(saved).unwrap(), before);
    assert!(fixture.peer.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn replacement_that_cannot_stage_in_credential_manager_keeps_the_old_bearer() {
    let fixture = Fixture::new(None, true).await;
    let target = fixture.target();
    OsKeyring.write(&target, &OLD.into()).unwrap();
    // Exceed the native credential blob limit while retaining a valid Azami token.
    fixture.seed(&"x".repeat(4_000)).await;
    let (exit, diagnostic) = fixture.join().await;
    assert_eq!(exit.code(), Some(5), "{diagnostic}");
    assert!(
        diagnostic.starts_with("enrollment_worker_credential_save_unconfirmed"),
        "{diagnostic}"
    );
    assert_eq!(fixture.peer.completed.load(Ordering::SeqCst), 0);
    assert_eq!(
        OsKeyring.read(&target).unwrap().unwrap().expose_secret(),
        OLD
    );
    let pending = snapshot(&fixture.peer.worker_dir.join("credentials"));
    assert_eq!(pending.len(), 2);
    let record = pending.values().find(|bytes| !bytes.is_empty()).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(record).unwrap()["complete_started"],
        false
    );
}

#[tokio::test]
async fn windows_cli_resumes_the_same_node_across_both_commit_boundaries() {
    for after in [
        AfterComplete::WithdrawInspection,
        AfterComplete::PreventOriginWrite,
    ] {
        let fixture = Fixture::new(Some(after), false).await;
        let target = fixture.target();
        let origin_file = fixture.peer.worker_dir.join("worker-origin");
        fixture.seed(BEARER).await;
        let previous_origin = format!("{}\n\n", fixture.peer.origin);
        if matches!(after, AfterComplete::PreventOriginWrite) {
            // The old origin is readable during preflight. Windows refuses
            // atomic replacement of a read-only destination after bearer save.
            fixture.seed_origin(&fixture.peer.origin).await;
            fs::write(&origin_file, &previous_origin).unwrap();
            set_read_only(&origin_file, true);
        }
        let (exit, diagnostic) = fixture.join().await;
        assert!(!exit.success(), "{diagnostic}");
        assert_eq!(fixture.peer.completed.load(Ordering::SeqCst), 1);
        let published = OsKeyring.read(&target).unwrap();
        let pending = snapshot(&fixture.peer.worker_dir.join("credentials"));
        let record = pending.values().find(|bytes| !bytes.is_empty()).unwrap();
        let record: serde_json::Value = serde_json::from_slice(record).unwrap();
        assert_eq!(record["complete_started"], true);
        match after {
            AfterComplete::WithdrawInspection => {
                assert!(published.is_none());
                assert_eq!(
                    fs::read_to_string(&origin_file).unwrap(),
                    format!("{}\n", fixture.peer.origin)
                );
                assert_eq!(record["active"], false);
                fixture
                    .peer
                    .capabilities
                    .lock()
                    .unwrap()
                    .push(WORKER_ENROLLMENT_INSPECTION_CAPABILITY);
            }
            AfterComplete::PreventOriginWrite => {
                assert_eq!(published.unwrap().expose_secret(), BEARER);
                assert_eq!(record["active"], true);
                assert_eq!(fs::read_to_string(&origin_file).unwrap(), previous_origin);
                set_read_only(&origin_file, false);
            }
        }
        let (exit, diagnostic) = fixture.join().await;
        assert!(exit.success(), "{diagnostic}");
        assert!(diagnostic.contains(NODE), "{diagnostic}");
        assert_eq!(
            fs::read_to_string(fixture.profile.path().join("scheduler-fixture-task")).unwrap(),
            "azami-worker-fixture",
        );
        assert_eq!(fixture.peer.completed.load(Ordering::SeqCst), 1);
        assert_eq!(
            OsKeyring.read(&target).unwrap().unwrap().expose_secret(),
            BEARER
        );
        assert_eq!(
            fs::read_to_string(&origin_file).unwrap(),
            format!("{}\n", fixture.peer.origin)
        );
        assert!(
            snapshot(&fixture.peer.worker_dir.join("credentials"))
                .values()
                .all(Vec::is_empty)
        );
    }
}
