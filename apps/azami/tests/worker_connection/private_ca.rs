#[path = "code_enrollment_trust.rs"]
mod code_enrollment;

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tokio::{io::AsyncWriteExt as _, process::Command, task::JoinHandle, time::timeout};

use crate::{
    pairing_terminal::{Terminal, finish},
    support::{ServerListeners, migrate_fixture_ledger},
};

const OPERATOR: &str = "fixture-trust-operator";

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

struct Server {
    _listeners: ServerListeners,
    task: JoinHandle<std::io::Result<()>>,
    config: PathBuf,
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
        let operator_digest: String = Sha256::digest(OPERATOR)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        fs::write(
            &config,
            format!(
                "listen = '{listen}'\nhealth_port = {}\ndatabase_url = '{database}'\nclient_token_sha256 = '{operator_digest}'\ntls_cert = {}\ntls_key = {}\ntls_ca = {}\n",
                listeners.health_address().port(),
                serde_json::to_string(&cert).unwrap(),
                serde_json::to_string(&key).unwrap(),
                serde_json::to_string(&ca_file).unwrap(),
            ),
        )
        .unwrap();
        let task = listeners.start(&config).await;
        Self {
            _listeners: listeners,
            task,
            config,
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

async fn issue_pairing(home: &Path, origin: &str) -> (String, String) {
    let mut command = azami_command(home);
    command.args(["--lang", "en", "worker", "pairing", origin]);
    tokio::task::spawn_blocking(move || {
        let mut terminal = Terminal::new();
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(terminal.slave.try_clone().unwrap())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{OPERATOR}").unwrap();
        let output = finish(child);
        assert!(output.status.success(), "{output:?}");
        let presentation = terminal.output();
        let [node, "Pairing input:", input] = presentation.lines().collect::<Vec<_>>()[..] else {
            panic!("pairing did not display the Node and input");
        };
        (
            node.strip_prefix("Node ID: ").unwrap().to_owned(),
            input.to_owned(),
        )
    })
    .await
    .unwrap()
}

fn success(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

async fn import(home: &Path, bundle: &Value, origin: &str) {
    let file = home.join("trust.json");
    fs::write(&file, serde_json::to_vec(bundle).unwrap()).unwrap();
    assert_eq!(
        success(
            azami(home)
                .args(["worker", "trust-import"])
                .arg(file)
                .output()
                .await
                .unwrap()
        )["result"]["origin"],
        origin,
    );
}

async fn join(home: &Path, origin: &str, pairing: &str, replace: bool) -> Output {
    let mut command = azami(home);
    command.args(["worker", "join", origin]);
    if replace {
        command.arg("--replace");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(pairing.as_bytes())
        .await
        .unwrap();
    child.wait_with_output().await.unwrap()
}

async fn reject_join(home: &Path, origin: &str, pairing: &str, replace: bool) {
    let output = join(home, origin, pairing, replace).await;
    assert_eq!(output.status.code(), Some(11), "{output:?}");
    assert!(output.stdout.is_empty());
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "client_tls_failed", "{diagnostic}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains(pairing));
    if !replace {
        assert!(!home.join("config/azami/worker-origin").exists());
        assert!(!home.join("data/azami/credentials").exists());
    }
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
async fn legacy_pairing_and_restart_use_only_the_provisioned_https_origin() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let home = root.join("worker");
    fs::create_dir(&home).unwrap();
    let ca = FixtureCa::new();
    let server = Server::start(&root.join("server"), &ca, false).await;
    let wrong_port = Server::start(&root.join("different-port"), &ca, false).await;
    let expired = Server::start(&root.join("expired"), &ca, true).await;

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

    import(&home, &bundle, &server.origin).await;
    let (node, input) = issue_pairing(&home, &server.origin).await;

    let mut alternate = bundle.clone();
    alternate["result"]["ca_pem"] = FixtureCa::new().pem.into();
    import(&home, &alternate, &server.origin).await;
    reject_join(&home, &server.origin, &input, false).await;

    import(&home, &bundle, &server.origin).await;
    reject_join(&home, &wrong_port.origin, &input, false).await;

    let wrong_identity = server.origin.replace("127.0.0.1", "localhost");
    alternate = bundle.clone();
    alternate["result"]["origin"] = wrong_identity.clone().into();
    import(&home, &alternate, &wrong_identity).await;
    reject_join(&home, &wrong_identity, &input, false).await;

    alternate["result"]["origin"] = expired.origin.clone().into();
    import(&home, &alternate, &expired.origin).await;
    reject_join(&home, &expired.origin, &input, false).await;

    let result = success(join(&home, &server.origin, &input, false).await);
    assert_eq!(result["result"]["node_id"], node);
    start_worker(&home, &node).await;
    start_worker(&home, &node).await;

    let credential_snapshot = || {
        fs::read_dir(home.join("data/azami/credentials"))
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let value = fs::read(&path).unwrap();
                (path, value)
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = credential_snapshot();
    assert_eq!(before.len(), 1);
    alternate = bundle.clone();
    alternate["result"]["ca_pem"] = FixtureCa::new().pem.into();
    import(&home, &alternate, &server.origin).await;
    reject_join(&home, &server.origin, &input, true).await;
    assert!(
        before == credential_snapshot(),
        "the saved credential changed"
    );
    assert_eq!(
        azami_config::load_worker_origin(&home.join("config/azami/worker-origin")).unwrap(),
        server.origin,
    );
}
