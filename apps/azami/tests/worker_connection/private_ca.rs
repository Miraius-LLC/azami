#[path = "code_enrollment_trust.rs"]
mod code_enrollment;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair, KeyUsagePurpose};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tokio::{process::Command, task::JoinHandle, time::timeout};

use crate::{
    pairing_terminal::Terminal,
    support::{ServerListeners, migrate_fixture_ledger},
};

struct FixtureCa(CertifiedIssuer<'static, KeyPair>);

impl FixtureCa {
    fn new() -> Self {
        let mut params = CertificateParams::default();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let key = KeyPair::generate().unwrap();
        Self(CertifiedIssuer::self_signed(params, key).unwrap())
    }

    fn pem(&self) -> String {
        self.0.pem()
    }

    fn leaf(&self, expired: bool) -> (String, String) {
        let mut leaf = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
        if expired {
            leaf.not_after = rcgen::date_time_ymd(2000, 1, 1);
        }
        let key = KeyPair::generate().unwrap();
        let certificate = leaf.signed_by(&key, &self.0).unwrap();
        (certificate.pem(), key.serialize_pem())
    }
}

const BOOTSTRAP: &str = "fixture-local-bootstrap-authority";

struct Server {
    _listeners: ServerListeners,
    task: JoinHandle<std::io::Result<()>>,
    config: PathBuf,
    database: String,
    origin: String,
}

impl Server {
    async fn start(path: &Path, ca: &FixtureCa, expired: bool) -> Self {
        let (listeners, config, database) = server_fixture(path, ca, expired).await;
        let listen = listeners.api_address();
        let task = listeners.start(&config).await;
        Self {
            _listeners: listeners,
            task,
            config,
            database,
            origin: format!("https://{listen}"),
        }
    }
}

async fn server_fixture(
    path: &Path,
    ca: &FixtureCa,
    expired: bool,
) -> (ServerListeners, PathBuf, String) {
    fs::create_dir(path).unwrap();
    let (certificate, private_key) = ca.leaf(expired);
    let cert = path.join("server.pem");
    let key = path.join("server-key.pem");
    fs::write(&cert, certificate).unwrap();
    fs::write(&key, &private_key).unwrap();
    let listeners = ServerListeners::reserve();
    let listen = listeners.api_address();
    let config = path.join("server.toml");
    let database = format!("sqlite://{}?mode=rwc", path.join("ledger.db").display());
    migrate_fixture_ledger(&database).await;
    fs::write(
            &config,
            format!(
                "listen = '{listen}'\nhealth_port = {}\ndatabase_url = '{database}'\ntls_cert = {}\ntls_key = {}\n",
                listeners.health_address().port(),
                serde_json::to_string(&cert).unwrap(),
                serde_json::to_string(&key).unwrap(),
            ),
        )
        .unwrap();
    let runtime = path.join("run");
    fs::create_dir(&runtime).unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    let runtime = fs::canonicalize(runtime).unwrap();
    let mut source = fs::read_to_string(&config).unwrap();
    source.push_str(&format!(
            "\n[enrollment_admin]\nruntime_directory = {}\nhttps_origin = 'https://{listen}'\nbootstrap_sha256 = '{}'\n",
            serde_json::to_string(&runtime).unwrap(),
            hex::encode(Sha256::digest(BOOTSTRAP)),
        ));
    fs::write(&config, source).unwrap();
    (listeners, config, database)
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn azami_command(home: &Path) -> std::process::Command {
    azami_command_at(home, Path::new(env!("CARGO_BIN_EXE_azami")))
}

fn azami_command_at(home: &Path, executable: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(executable);
    command
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"));
    let ca = home.join("trusted.pem");
    if ca.is_file() {
        command.env("SSL_CERT_FILE", ca);
    }
    crate::isolated_service::isolate_service(&mut command, home);
    let runtime = home.join("run");
    if !runtime.exists() {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new().mode(0o700).create(&runtime).unwrap();
    }
    command.env("XDG_RUNTIME_DIR", runtime);
    command.env("PATH", "/usr/bin:/bin");
    command
}

fn azami(home: &Path) -> Command {
    let mut command = Command::from(azami_command(home));
    command.arg("--json").kill_on_drop(true);
    command
}

fn success(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[tokio::test]
async fn local_server_restarts_then_stops_through_its_deployment_socket() {
    exercise_local_server_restart(false).await;
}

#[tokio::test]
async fn local_server_refuses_restart_without_an_executable_and_uses_the_replacement() {
    exercise_local_server_restart(true).await;
}

async fn exercise_local_server_restart(replace_executable: bool) {
    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let path = scratch.path().join("server");
    let (ports, config, _) = server_fixture(&path, &FixtureCa::new(), false).await;
    let instance = path.join("run/enrollment.instance");
    drop(ports);
    let command = |verb: &str, deployment: &Path| {
        let mut command = azami(scratch.path());
        command.args(["server", verb, "--config"]).arg(deployment);
        command
    };
    let launch_path = scratch.path().join("installed-azami");
    let marker = scratch.path().join("replacement-started");
    let mut start = if replace_executable {
        fs::copy(env!("CARGO_BIN_EXE_azami"), &launch_path).unwrap();
        let mut command = azami_command_at(scratch.path(), &launch_path);
        command.env("FIXTURE_AZAMI", env!("CARGO_BIN_EXE_azami"));
        command.env("FIXTURE_MARKER", &marker);
        let mut start = Command::from(command);
        start
            .kill_on_drop(true)
            .args(["server", "start", "--config"])
            .arg(&config);
        start
    } else {
        command("start", &config)
    };
    let mut server = start.stdout(Stdio::null()).spawn().unwrap();
    let wait_for_ready = |previous: Option<Vec<u8>>| {
        let command = &command;
        let config = &config;
        let instance = &instance;
        async move {
            timeout(Duration::from_secs(15), async {
                loop {
                    if command("show", config)
                        .output()
                        .await
                        .unwrap()
                        .status
                        .success()
                        && let Ok(current) = fs::read(instance)
                        && previous.as_ref() != Some(&current)
                    {
                        return current;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("the selected Server reaches readiness with a new instance")
        }
    };
    let first = wait_for_ready(None).await;
    let second = command("start", &config).output().await.unwrap();
    assert_eq!(second.status.code(), Some(1), "{second:?}");
    let stderr = String::from_utf8(second.stderr).unwrap();
    let diagnostic: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(diagnostic["code"], "server_enrollment_admin_busy");
    assert_eq!(
        diagnostic["next_commands"],
        serde_json::json!([format!("azami server show --config '{}'", config.display())])
    );
    let other = path.join("other.toml");
    fs::copy(&config, &other).unwrap();
    let refused = command("stop", &other).output().await.unwrap();
    assert!(!refused.status.success(), "{refused:?}");
    let diagnostic: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(diagnostic["code"], "invalid_configuration");
    assert_eq!(diagnostic["retry_safe"], false);
    assert_eq!(fs::read(&instance).unwrap(), first);
    if replace_executable {
        use std::os::unix::fs::PermissionsExt as _;
        fs::remove_file(&launch_path).unwrap();
        let refused = command("restart", &config).output().await.unwrap();
        assert!(!refused.status.success(), "{refused:?}");
        let diagnostic: Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(diagnostic["code"], "server_restart_unavailable");
        assert_eq!(
            diagnostic["next_commands"],
            serde_json::json!([format!("azami server show --config '{}'", config.display())])
        );
        assert_eq!(fs::read(&instance).unwrap(), first);
        assert!(
            command("show", &config)
                .output()
                .await
                .unwrap()
                .status
                .success()
        );

        // Mark when the new image starts serving, separately from a version probe.
        fs::write(
            &launch_path,
            "#!/bin/sh\nif [ \"$1\" = server ]; then printf 'replacement\\n' > \"$FIXTURE_MARKER\"; fi\nexec \"$FIXTURE_AZAMI\" \"$@\"\n",
        )
        .unwrap();
        fs::set_permissions(&launch_path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let restarted = success(command("restart", &config).output().await.unwrap());
    assert_eq!(
        restarted["result"],
        serde_json::json!({"action":"restart","status":"accepted"})
    );
    let next = wait_for_ready(Some(first)).await;
    if replace_executable {
        assert_eq!(fs::read_to_string(&marker).unwrap(), "replacement\n");
    }
    assert!(server.try_wait().unwrap().is_none());
    assert_eq!(fs::read(&instance).unwrap(), next);
    let stopped = success(command("stop", &config).output().await.unwrap());
    assert_eq!(
        stopped["result"],
        serde_json::json!({"action":"stop","status":"accepted"})
    );
    assert!(
        timeout(Duration::from_secs(15), server.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(!instance.exists());
    assert!(
        !command("show", &config)
            .output()
            .await
            .unwrap()
            .status
            .success()
    );
}

/// A command already waiting must reach the next Server of the same deployment, whether the
/// previous process removed its endpoint or left it behind.
#[tokio::test]
async fn local_administration_waits_for_the_selected_server_to_return() {
    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let path = scratch.path().join("server");
    let (ports, config, _) = server_fixture(&path, &FixtureCa::new(), false).await;
    drop(ports);
    let command = |args: &[&str]| {
        let mut command = azami(scratch.path());
        command
            .arg("server")
            .args(args)
            .arg("--config")
            .arg(&config)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    };
    let start = || {
        command(&["start"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let settled = async |early: &[&str]| {
        let output = timeout(Duration::from_secs(20), command(early).output());
        let (output, server) = tokio::join!(output, async { start() });
        (output.expect("the command settles").unwrap(), server)
    };

    let (listed, mut server) = settled(&["node", "list"]).await;
    assert_eq!(success(listed)["result"]["nodes"], serde_json::json!([]));
    success(command(&["stop"]).output().await.unwrap());
    timeout(Duration::from_secs(15), server.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(!path.join("run/enrollment.instance").exists());

    let (listed, mut server) = settled(&["node", "list"]).await;
    success(listed);
    server.kill().await.unwrap();
    assert!(path.join("run/enrollment.instance").exists());
    assert!(path.join("run/enrollment.sock").exists());

    // Stopping and restarting never wait for a process that starts later.
    for action in ["stop", "restart"] {
        let refused = timeout(Duration::from_secs(8), command(&[action]).output())
            .await
            .expect("the command settles before the waiting budget of the others")
            .unwrap();
        assert!(!refused.status.success(), "{refused:?}");
        let report: Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(report["code"], "client_unavailable");
        assert_eq!(report["retry_safe"], true);
    }
    let mut server = start();
    success(command(&["node", "list"]).output().await.unwrap());
    assert!(server.try_wait().unwrap().is_none());
    server.kill().await.unwrap();
    fs::remove_file(path.join("run/enrollment.sock")).unwrap();
    only_a_read_is_repeated_after_its_reply_is_lost(&path.join("run"), command).await;
}

async fn only_a_read_is_repeated_after_its_reply_is_lost(
    runtime: &Path,
    command: impl Fn(&[&str]) -> Command,
) {
    use azami_server::enrollment_admin::Response;
    use azami_storage::{NodeInventoryPage, code_enrollment::Refusal};
    use std::os::unix::fs::MetadataExt as _;
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

    let socket = runtime.join("enrollment.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let metadata = fs::metadata(&socket).unwrap();
    let instance = runtime.join("enrollment.instance");
    let mut identity: Value = serde_json::from_slice(&fs::read(&instance).unwrap()).unwrap();
    identity["device"] = metadata.dev().into();
    identity["inode"] = metadata.ino().into();
    fs::write(&instance, identity.to_string()).unwrap();

    // Name the selected instance, accept one request, and answer it or leave.
    let exchange = async |reply: Option<Response>| {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        stream
            .write_all(format!("{identity}\n").as_bytes())
            .await
            .unwrap();
        let mut request = String::new();
        stream.read_line(&mut request).await.unwrap();
        if let Some(reply) = reply {
            let reply = format!("{}\n", serde_json::to_string(&reply).unwrap());
            stream.write_all(reply.as_bytes()).await.unwrap();
        }
        serde_json::from_str::<Value>(&request).unwrap()["request"].clone()
    };
    let page = NodeInventoryPage {
        entries: Vec::new(),
        next: None,
    };
    let (listed, ()) = timeout(Duration::from_secs(20), async {
        tokio::join!(command(&["node", "list"]).output(), async {
            let lost = exchange(None).await;
            let draining = Response::Refused(Refusal::RegistryUnavailable);
            assert_eq!(exchange(Some(draining)).await, lost);
            assert_eq!(exchange(Some(Response::Nodes(page))).await, lost);
        })
    })
    .await
    .expect("the read is repeated");
    success(listed.unwrap());

    let (deleted, _) = tokio::join!(
        command(&["node", "delete", "node:fixture"]).output(),
        exchange(None),
    );
    let deleted = deleted.unwrap();
    let report: Value = serde_json::from_slice(&deleted.stderr).unwrap();
    assert_eq!(report["code"], "client_outcome_unknown", "{deleted:?}");
    assert!(
        timeout(Duration::from_millis(200), listener.accept())
            .await
            .is_err(),
        "a change is sent once"
    );
}

#[tokio::test]
async fn server_start_explains_each_enrollment_registry_refusal() {
    use azami_storage::{MigrationMode, Storage};

    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let ca = FixtureCa::new();
    let configured: [u8; 32] = Sha256::digest(BOOTSTRAP).into();
    let fresh = [90; 32];
    for (name, cause, english, japanese) in [
        (
            "awaiting",
            "enrollment_reset_required",
            "waiting for an enrollment reset",
            "リセットが済んでいません",
        ),
        (
            "mismatch",
            "enrollment_reset_bootstrap_mismatch",
            "not the one used for the last enrollment reset",
            "リセットに使った値と違います",
        ),
        (
            "reused",
            "enrollment_bootstrap_reused",
            "already used with this Ledger",
            "以前に使われた値です",
        ),
    ] {
        let path = scratch.path().join(name);
        let (ports, config, database) = server_fixture(&path, &ca, false).await;
        drop(ports);
        let storage = Storage::open_ledger(&database, MigrationMode::Explicit)
            .await
            .unwrap();
        storage
            .configure_enrollment_registry(Some(&configured), None, false)
            .await
            .unwrap();
        storage
            .configure_enrollment_registry(Some(&fresh), None, true)
            .await
            .unwrap();
        if name != "awaiting" {
            assert!(storage.reset_enrollment_registry(&fresh).await.unwrap());
        }
        if name == "reused" {
            storage
                .configure_enrollment_registry(Some(&fresh), None, false)
                .await
                .unwrap();
        }
        drop(storage);
        let digest = hex::encode(configured);
        for (flags, expected) in [
            (&["--lang", "en"][..], english),
            (&["--lang", "ja"][..], japanese),
            (&["--lang", "ja", "--json"][..], english),
        ] {
            let output = Command::from(azami_command(scratch.path()))
                .kill_on_drop(true)
                .args(flags)
                .args(["server", "start", "--config"])
                .arg(&config)
                .output()
                .await
                .unwrap();
            let stdout = String::from_utf8(output.stdout).unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert_eq!(output.status.code(), Some(78), "{stderr}\n{stdout}");
            assert!(stderr.contains(expected), "{expected}: {stderr}");
            for text in [&stdout, &stderr] {
                assert!(!text.contains(&digest), "{text}");
                assert!(!text.contains(&database), "{text}");
            }
            assert!(
                stdout.contains(&format!(r#""cause":"{cause}""#)),
                "{stdout}"
            );
            assert!(!stdout.contains("Server listening"), "{stdout}");
            if flags.contains(&"--json") {
                let report: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
                assert_eq!(report["code"], "server_configuration_invalid");
                assert_eq!(report["cause"], cause);
                assert_eq!(report["retry_safe"], false);
                assert_eq!(
                    report["next_commands"],
                    serde_json::json!([format!(
                        "azami server start --config '{}'",
                        config.display()
                    )])
                );
            }
        }
    }
}

fn import(home: &Path, bundle: &Value, origin: &str) {
    assert_eq!(bundle["result"]["origin"], origin);
    let path = home.join("trusted.pem");
    let pem = bundle["result"]["ca_pem"].as_str().unwrap();
    fs::write(path, pem).unwrap();
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn macos_default_rejects_an_unknown_ca_and_honors_the_file_override() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("client");
    fs::create_dir(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let bearer = "fixture-worker-using-a-private-ca";
    let enrollment =
        azami_client::code_enrollment::CodeEnrollmentClient::new(&server.origin, 4_000)
            .unwrap()
            .with_private_ca(azami_client::CaCertificates::from_pem(ca.pem().as_bytes()).unwrap())
            .unwrap();
    code_enrollment::activate_enrollment(
        &enrollment,
        &server,
        "private-tls-worker",
        &[(
            azami_client::code_enrollment::EnrollmentScope::Worker,
            bearer,
        )],
    )
    .await;
    let target =
        azami_config::CredentialTarget::new(&server.origin, azami_config::CredentialScope::Worker)
            .unwrap();
    azami_config::CredentialStore::new(
        Some(home.join("data/azami/credentials")),
        azami_config::OsKeyring,
    )
    .save_enrollment(&target, Ok(bearer.into()))
    .unwrap();
    let node_add = || {
        let mut command = azami(&home);
        command
            .env("AZAMI_SERVER_URL", &server.origin)
            .args(["node", "add", &server.origin]);
        command
    };

    let rejected = node_add().output().await.unwrap();
    assert_eq!(rejected.status.code(), Some(11), "{rejected:?}");
    let error: Value = serde_json::from_slice(&rejected.stderr).unwrap();
    assert_eq!(error["code"], "client_tls_failed");

    fs::write(home.join("trusted.pem"), ca.pem().as_bytes()).unwrap();
    success(node_add().output().await.unwrap());
}

async fn start_worker(home: &Path, node: &str) {
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let mut worker = azami(home)
        .env("XDG_RUNTIME_DIR", runtime.path())
        .args(["worker", "start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let receipts = home.join("data/azami/hook-receipts");
    let node_file = timeout(Duration::from_secs(8), async {
        loop {
            assert!(worker.try_wait().unwrap().is_none(), "Worker exited");
            if let Ok(entries) = fs::read_dir(&receipts)
                && let Some(path) = entries
                    .flatten()
                    .map(|entry| entry.path().join("node-id"))
                    .find(|path| path.is_file())
            {
                break path;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("Worker connects with saved trust and selects its authenticated Node");
    assert_eq!(fs::read_to_string(&node_file).unwrap(), node);
    worker.kill().await.unwrap();
    fs::remove_file(node_file).unwrap();
}

#[tokio::test]
async fn registered_worker_recovery_and_restart_use_only_the_provisioned_https_origin() {
    use azami_client::{
        CaCertificates,
        code_enrollment::{CodeEnrollmentClient, EnrollmentScope},
    };
    use azami_config::{CredentialScope, CredentialStore, CredentialTarget};

    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let home = root.join("worker");
    fs::create_dir(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&root.join("server"), &ca, false).await;
    let wrong_port = Server::start(&root.join("different-port"), &ca, false).await;
    let expired = Server::start(&root.join("expired"), &ca, true).await;
    let wrong_identity = server.origin.replace("127.0.0.1", "localhost");

    let bundle = serde_json::json!({"result":{"origin":server.origin,"ca_pem":ca.pem()}});

    let client = CodeEnrollmentClient::new(&server.origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem().as_bytes()).unwrap())
        .unwrap();
    let secret = "fixture-worker-private-ca-credential";
    let attempt = code_enrollment::activate_enrollment(
        &client,
        &server,
        "trusted-worker",
        &[(EnrollmentScope::Worker, secret)],
    )
    .await;
    let node = attempt.effects[0].node_id.as_deref().unwrap();
    let store_root = home.join("data/azami/credentials");
    let store = CredentialStore::new(Some(store_root.clone()), azami_config::OsKeyring);
    for origin in [
        &server.origin,
        &wrong_port.origin,
        &wrong_identity,
        &expired.origin,
    ] {
        let target = CredentialTarget::new(origin, CredentialScope::Worker).unwrap();
        store.save_enrollment(&target, Ok(secret.into())).unwrap();
    }

    let snapshot = || {
        fs::read_dir(&store_root)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let value = fs::read(&path).unwrap();
                (path, value)
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = snapshot();
    let origin_path = home.join("config/azami/worker-origin");
    for (origin, pem) in [
        (&server.origin, Some(FixtureCa::new().pem())),
        (&wrong_port.origin, None),
        (&wrong_identity, Some(ca.pem())),
        (&expired.origin, Some(ca.pem())),
    ] {
        if let Some(pem) = pem {
            let alternate = serde_json::json!({"result":{"origin":origin,"ca_pem":pem}});
            import(&home, &alternate, origin);
        }
        let output = azami(&home)
            .args(["node", "add", origin])
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(11), "{output:?}");
        assert!(output.stdout.is_empty());
        let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(diagnostic["code"], "client_tls_failed", "{diagnostic}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains(secret));
        assert!(!origin_path.exists());
        assert!(before == snapshot(), "the saved credentials changed");
    }

    import(&home, &bundle, &server.origin);
    let restored = azami(&home)
        .args(["node", "add", &server.origin, "--executable"])
        .arg(home.join("unavailable-worker"))
        .output()
        .await
        .unwrap();
    assert_eq!(restored.status.code(), Some(5), "{restored:?}");
    assert_eq!(
        azami_config::load_worker_origin(&origin_path).unwrap(),
        server.origin
    );
    start_worker(&home, node).await;
    start_worker(&home, node).await;
}

#[tokio::test]
async fn setup_guides_to_registration_and_saved_private_tls_credential_starts_worker() {
    use std::os::unix::fs::PermissionsExt as _;

    let scratch = tempfile::tempdir_in("/tmp").unwrap();
    let home = scratch.path().join("requester");
    let approver = scratch.path().join("approver");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir(&approver).unwrap();
    let claude = bin.join("claude");
    fs::write(&claude, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();

    let ca = FixtureCa::new();
    let server = Server::start(&scratch.path().join("server"), &ca, false).await;
    let bundle = serde_json::json!({"result":{"origin":server.origin,"ca_pem":ca.pem()}});
    import(&home, &bundle, &server.origin);

    let admin_config = server.config.clone();
    let fixture_home = home.clone();
    let fixture_bin = bin.clone();
    let origin = server.origin.clone();
    let node = tokio::task::spawn_blocking(move || {
        let spawn = |command: &mut std::process::Command, terminal: &Terminal| {
            rustix::termios::tcsetwinsize(
                &terminal.slave,
                rustix::termios::Winsize {
                    ws_row: 24,
                    ws_col: 92,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                },
            )
            .unwrap();
            command
                .stdin(terminal.slave.try_clone().unwrap())
                .stderr(terminal.slave.try_clone().unwrap())
                .stdout(terminal.slave.try_clone().unwrap())
                .spawn()
                .unwrap()
        };
        let mut requester = Terminal::new();
        let mut setup = spawn(
            azami_command(&fixture_home)
                .env("PATH", &fixture_bin)
                .env("AZAMI_SERVER_URL", &origin)
                .args(["--lang", "en", "setup", "--agent", "claude"]),
            &requester,
        );
        requester.wait_output(&mut setup, "Esc Cancel");
        requester.send(b"\r");
        requester.wait_output(&mut setup, "Enter Install and save");
        assert!(!fixture_home.join(".claude/settings.json").exists());
        requester.send(b"\r");
        let command = format!("azami node add '{origin}'");
        let review = requester.wait_output(&mut setup, &command);
        assert!(review.contains("Hooks (claude): ready"), "{review}");
        assert!(requester.finish(setup).status.success());
        assert!(fixture_home.join(".claude/settings.json").is_file());
        assert!(!fixture_home.join("data/azami/credentials").exists());

        let register = |terminal: &Terminal| {
            spawn(
                azami_command(&fixture_home)
                    .env("PATH", &fixture_bin)
                    .args(["--lang", "en", "node", "add", &origin])
                    .arg("--executable")
                    .arg(fixture_home.join("unavailable-worker")),
                terminal,
            )
        };
        let mut first = Terminal::new();
        let mut interrupted = register(&first);
        let initial = first.wait_output(&mut interrupted, "Waiting for approval.");
        interrupted.kill().unwrap();
        interrupted.wait().unwrap();

        let mut requester = Terminal::new();
        let mut setup = register(&requester);
        let issued = requester.wait_output(&mut setup, "Waiting for approval.");
        let approval_code = |text: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix("Approval code "))
                .unwrap()
                .to_owned()
        };
        assert_eq!(approval_code(&initial), approval_code(&issued));
        let field = |prefix: &str| {
            issued
                .lines()
                .find_map(|line| line.strip_prefix(prefix))
                .unwrap_or_else(|| panic!("missing enrollment prompt: {prefix}"))
        };
        let review = |answer: &[u8]| {
            let mut approval = Terminal::new();
            let mut approve = spawn(
                azami_command(&approver)
                    .args(["--lang", "en", "server", "node", "add", "--config"])
                    .arg(&admin_config),
                &approval,
            );
            approval.wait_output(&mut approve, "Approval code:");
            approval.wait_hidden(&mut approve);
            approval.send(format!("{}\r", field("Approval code ")).as_bytes());
            let preview = approval.wait_output(&mut approve, "Any other input exits:");
            approval.wait_hidden(&mut approve);
            approval.send(answer);
            (approval, approve, preview)
        };
        for declined in [b"n\r".as_slice(), b"\r"] {
            let (mut approval, approve, _) = review(declined);
            assert!(!approval.finish(approve).status.success());
        }
        // The code still selects the request, so neither answer approved it.
        let (mut approval, mut approve, preview) = review(b"y\r");
        assert!(preview.contains("Device name (self-reported, unverified)"));
        assert!(
            preview.contains("Approve only a registration you started on the intended machine.")
        );
        approval.wait_output(
            &mut approve,
            "Approved. The requester can finish registration.",
        );
        assert!(approval.finish(approve).status.success());
        // A resumed attempt can have a longer polling delay after a SlowDown.
        let registered =
            requester.wait_output_for(&mut setup, "Register Worker Node ", Duration::from_secs(25));
        // The fixture cannot install a login service for the real account.
        // An unavailable executable leaves the completed enrollment available
        // to the isolated foreground Worker exercised below.
        assert!(!requester.finish(setup).status.success());
        assert!(
            !fixture_home
                .join("Library/LaunchAgents/org.azami.worker.plist")
                .exists()
        );
        registered
            .lines()
            .find_map(|line| line.strip_prefix("Register Worker Node "))
            .unwrap()
            .trim_end_matches('.')
            .to_owned()
    })
    .await
    .unwrap();

    assert_eq!(
        fs::read_to_string(home.join("config/azami/worker-origin"))
            .unwrap()
            .trim(),
        server.origin,
    );
    start_worker(&home, &node).await;
    let repeat = success(
        azami(&home)
            .env("PATH", bin)
            .args(["setup", "--yes", "--agent", "claude"])
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(
        repeat["result"]["registration_commands"],
        serde_json::json!([]),
    );
}
