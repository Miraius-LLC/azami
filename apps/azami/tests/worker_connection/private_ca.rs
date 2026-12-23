#[path = "code_enrollment_trust.rs"]
mod code_enrollment;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tokio::{process::Command, task::JoinHandle, time::timeout};

use crate::{
    pairing_terminal::{Terminal, finish},
    support::{ServerListeners, migrate_fixture_ledger},
};

struct FixtureCa {
    pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl FixtureCa {
    fn new() -> Self {
        let mut params = CertificateParams::default();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        let key = KeyPair::generate().unwrap();
        let pem = params.self_signed(&key).unwrap().pem();
        Self {
            pem,
            issuer: Issuer::new(params, key),
        }
    }

    fn leaf(&self, expired: bool) -> (String, String) {
        let mut leaf = CertificateParams::new(vec!["127.0.0.1".into()]).unwrap();
        if expired {
            leaf.not_after = rcgen::date_time_ymd(2000, 1, 1);
        }
        let key = KeyPair::generate().unwrap();
        let certificate = leaf.signed_by(&key, &self.issuer).unwrap();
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
        fs::create_dir(path).unwrap();
        let (certificate, private_key) = ca.leaf(expired);
        let cert = path.join("server.pem");
        let key = path.join("server-key.pem");
        let ca_file = path.join("ca.pem");
        fs::write(&cert, certificate).unwrap();
        fs::write(&key, &private_key).unwrap();
        // A mixed input file must still export only the public CA cert.
        fs::write(&ca_file, format!("{}{private_key}", ca.pem)).unwrap();
        let listeners = ServerListeners::reserve();
        let listen = listeners.api_address();
        let config = path.join("server.toml");
        let database = format!("sqlite://{}?mode=rwc", path.join("ledger.db").display());
        migrate_fixture_ledger(&database).await;
        fs::write(
            &config,
            format!(
                "listen = '{listen}'\nhealth_port = {}\ndatabase_url = '{database}'\ntls_cert = {}\ntls_key = {}\ntls_ca = {}\n",
                listeners.health_address().port(),
                serde_json::to_string(&cert).unwrap(),
                serde_json::to_string(&key).unwrap(),
                serde_json::to_string(&ca_file).unwrap(),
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

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn azami_command(home: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_azami"));
    command
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"));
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

fn import(home: &Path, bundle: &Value, origin: &str) {
    assert_eq!(bundle["result"]["origin"], origin);
    let path = azami_config::worker_trust_path(Some(&home.join("config")), None, origin).unwrap();
    let pem = bundle["result"]["ca_pem"].as_str().unwrap();
    azami_config::save_worker_trust(&path, pem.as_bytes()).unwrap();
}

#[tokio::test]
async fn node_add_rejects_a_ca_export_for_another_origin_before_writing_or_connecting() {
    use std::net::TcpListener;

    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let existing = FixtureCa::new().pem;
    let trust = azami_config::worker_trust_path(Some(&home.join("config")), None, &origin).unwrap();
    azami_config::save_worker_trust(&trust, existing.as_bytes()).unwrap();
    let file = home.join("trust.json");
    fs::write(
        &file,
        serde_json::json!({"result":{"origin":"https://different.example","ca_pem":FixtureCa::new().pem}}).to_string(),
    )
    .unwrap();
    let output = azami(home)
        .args(["node", "add", &origin, "--ca"])
        .arg(&file)
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(11), "{output:?}");
    assert!(output.stdout.is_empty());
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "trust_import_invalid");
    assert_eq!(fs::read_to_string(&trust).unwrap(), existing);
    assert!(!home.join("data").exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );

    fs::write(
        &file,
        serde_json::json!({"result":{"origin":origin,"ca_pem":FixtureCa::new().pem}}).to_string(),
    )
    .unwrap();
    let output = azami(home)
        .args(["node", "add", &origin, "--ca"])
        .arg(&file)
        .output()
        .await
        .unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "enrollment_terminal_required");
    assert_eq!(fs::read_to_string(&trust).unwrap(), existing);
    assert!(!home.join("data").exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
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

    let bundle = success(
        azami(&home)
            .args(["server", "trust-export", &server.origin, "--config"])
            .arg(&server.config)
            .output()
            .await
            .unwrap(),
    );
    assert_eq!(bundle["result"]["origin"], server.origin);
    assert_eq!(
        bundle["result"]["ca_pem"]
            .as_str()
            .unwrap()
            .replace("\r\n", "\n"),
        ca.pem.replace("\r\n", "\n"),
    );

    let client = CodeEnrollmentClient::new(&server.origin, 4_000)
        .unwrap()
        .with_private_ca(CaCertificates::from_pem(ca.pem.as_bytes()).unwrap())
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
    let store = CredentialStore::new(Some(store_root.clone()), code_enrollment::FileOnly);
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
        (&server.origin, Some(FixtureCa::new().pem)),
        (&wrong_port.origin, None),
        (&wrong_identity, Some(ca.pem.clone())),
        (&expired.origin, Some(ca.pem.clone())),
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

    let server = Server::start(&scratch.path().join("server"), &FixtureCa::new(), false).await;
    let bundle = success(
        azami(&approver)
            .args(["server", "trust-export", &server.origin, "--config"])
            .arg(&server.config)
            .output()
            .await
            .unwrap(),
    );
    let trust_file = home.join("trust.json");
    fs::write(&trust_file, serde_json::to_vec(&bundle).unwrap()).unwrap();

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
        assert!(finish(setup).status.success());
        assert!(fixture_home.join(".claude/settings.json").is_file());
        assert!(!fixture_home.join("data/azami/credentials").exists());

        let register = |terminal: &Terminal| {
            spawn(
                azami_command(&fixture_home)
                    .env("PATH", &fixture_bin)
                    .args(["--lang", "en", "node", "add", &origin, "--ca"])
                    .arg(&trust_file)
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
        approval.wait_output(&mut approve, "Leave it blank to exit:");
        approval.wait_hidden(&mut approve);
        approval.send(format!("{}\r", field("Verification phrase ")).as_bytes());
        approval.wait_output(
            &mut approve,
            "Approved. The requester can finish registration.",
        );
        assert!(finish(approve).status.success());
        // A resumed attempt can have a longer polling delay after a SlowDown.
        let registered =
            requester.wait_output_for(&mut setup, "Register Worker Node ", Duration::from_secs(25));
        // The fixture cannot install a login service for the real account.
        // An unavailable executable leaves the completed enrollment available
        // to the isolated foreground Worker exercised below.
        assert!(!finish(setup).status.success());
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
    let trust =
        azami_config::worker_trust_path(Some(&home.join("config")), None, &server.origin).unwrap();
    assert_eq!(
        fs::read_to_string(trust).unwrap().replace("\r\n", "\n"),
        bundle["result"]["ca_pem"]
            .as_str()
            .unwrap()
            .replace("\r\n", "\n")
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
