#![cfg(windows)]

#[path = "support/fixture_operator.rs"]
mod fixture_operator;

use std::{fs, os::windows::fs::OpenOptionsExt as _, path::Path, process::Stdio, time::Duration};

use serde_json::Value;
use tokio::{net::TcpListener, process::Command, time::timeout};

fn command(root: &Path, origin: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_azami"));
    command
        .env_remove("AZAMI_TOKEN")
        .env("AZAMI_SERVER_URL", origin)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("LOCALAPPDATA", root)
        .current_dir(root)
        .args(["--lang", "en", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn diagnostic(mut command: Command) -> (Option<i32>, Value) {
    let mut child = command.spawn().unwrap();
    // Keep the pipe open so a command that reads input instead of refusing cannot pass.
    let _stdin = child.stdin.take().unwrap();
    let output = timeout(Duration::from_secs(5), child.wait_with_output())
        .await
        .expect("a refusal must not wait for stdin")
        .unwrap();
    assert!(output.stdout.is_empty(), "{output:?}");
    let report = serde_json::from_slice(&output.stderr).expect("JSON diagnostic on stderr");
    (output.status.code(), report)
}

#[cfg(feature = "bundled-herdr")]
#[tokio::test]
async fn plugin_uninstall_preserves_registration_until_manual_worker_exits() {
    use tokio::io::{AsyncBufReadExt as _, BufReader};

    const CHILD: &str = "AZAMI_TEST_HOLD_WINDOWS_WORKER_INSTANCE";
    if std::env::var_os(CHILD).is_some() {
        let state = azami_config::WindowsWorkerServiceState::open(true)
            .unwrap()
            .unwrap();
        let _instance = state.lock_instance().unwrap();
        println!("Worker instance locked");
        let mut release = String::new();
        std::io::stdin().read_line(&mut release).unwrap();
        return;
    }

    let profile = tempfile::tempdir_in(std::env::var_os("LOCALAPPDATA").unwrap()).unwrap();
    let root = profile.path();
    let config = root.join(".config/azami/config.toml");
    let installed = "version = 1\n[plugins.herdr.worker]\nenabled = true\n";
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::create_dir(root.join(".codex")).unwrap();
    fs::create_dir(root.join(".claude")).unwrap();
    fs::write(&config, installed).unwrap();

    let mut holder = Command::new(std::env::current_exe().unwrap());
    holder
        .args([
            "--exact",
            "plugin_uninstall_preserves_registration_until_manual_worker_exits",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("LOCALAPPDATA", root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut holder = holder.spawn().unwrap();
    let mut lines = BufReader::new(holder.stdout.take().unwrap()).lines();
    timeout(Duration::from_secs(5), async {
        while lines
            .next_line()
            .await
            .unwrap()
            .expect("the fixture exited before taking the instance lock")
            != "Worker instance locked"
        {}
    })
    .await
    .unwrap();

    let uninstall = || {
        let mut process = command(root, "https://example.test");
        process
            .env("USERPROFILE", root)
            .env("HOME", root)
            .env("CODEX_HOME", root.join(".codex"))
            .env("CLAUDE_CONFIG_DIR", root.join(".claude"))
            .args(["plugin", "uninstall", "herdr"]);
        process
    };
    let (exit, report) = diagnostic(uninstall()).await;
    assert_eq!(exit, Some(5), "{report}");
    assert_eq!(report["code"], "plugin_worker_stop_unconfirmed");
    assert_eq!(
        report["next_commands"],
        serde_json::json!(["azami plugin uninstall herdr"])
    );
    assert_eq!(fs::read_to_string(&config).unwrap(), installed);

    drop(holder.stdin.take());
    assert!(
        timeout(Duration::from_secs(5), holder.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    let output = uninstall().output().await.unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        fs::read_to_string(config)
            .unwrap()
            .contains("enabled = false")
    );
}

#[tokio::test]
async fn protected_commands_refuse_before_reading_input_or_connecting() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());

    for seeded in [false, true] {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        let preserved = [
            "config/azami/worker-origin",
            "data/azami/credentials/existing",
            "data/azami/credentials/enrollment-existing",
        ];
        if seeded {
            for file in preserved {
                let file = root.join(file);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, b"preserve").unwrap();
            }
        }
        let mut retired = command(root, &origin);
        retired.args(["operator", "save"]);
        let (exit, report) = diagnostic(retired).await;
        assert_eq!(exit, Some(2), "{report}");
        assert_eq!(report["retry_safe"], false);

        let mut forget = command(root, &origin);
        forget.args(["operator", "forget"]);
        let (exit, report) = diagnostic(forget).await;
        assert_eq!(exit, Some(69), "{report}");
        assert_eq!(report["code"], "local_protected_state_unsupported");
        assert_eq!(report["retry_safe"], false);

        for args in [
            &["login", &origin][..],
            &["login", &origin, "--with-worker"],
            &["approve", &origin],
            &["worker", "join", &origin],
        ] {
            let mut request = command(root, &origin);
            request.args(args);
            let (exit, report) = diagnostic(request).await;
            assert_eq!(exit, Some(2), "{args:?}: {report}");
            assert_eq!(report["code"], "enrollment_terminal_required");
            assert_eq!(report["retry_safe"], false);
        }
        let mut invalid = command(root, &origin);
        invalid.args(["worker", "join"]);
        let (exit, report) = diagnostic(invalid).await;
        assert_eq!(exit, Some(2), "{report}");
        assert_eq!(report["code"], "invalid_arguments");

        if seeded {
            for file in preserved {
                assert_eq!(fs::read(root.join(file)).unwrap(), b"preserve");
            }
            assert_eq!(fs::read_dir(root.join("config/azami")).unwrap().count(), 1);
            assert_eq!(
                fs::read_dir(root.join("data/azami/credentials"))
                    .unwrap()
                    .count(),
                2
            );
        } else {
            assert_eq!(fs::read_dir(root).unwrap().count(), 0);
        }
    }
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn explicit_operator_approval_does_not_require_worker_local_app_data() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let mut explicit = command(scratch.path(), &origin);
    explicit
        .env_remove("LOCALAPPDATA")
        .args(["approve", &origin]);
    let (exit, report) = diagnostic(explicit).await;
    assert_eq!(exit, Some(2), "{report}");
    assert_eq!(report["code"], "enrollment_terminal_required");
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn explicit_operator_preserves_matching_private_trust_and_missing_token_diagnostics() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let config = root.join("config");
    let slot = azami_config::worker_trust_path(Some(&config), None, &origin).unwrap();
    fs::create_dir_all(slot.parent().unwrap()).unwrap();
    fs::write(&slot, b"saved trust").unwrap();

    let mut missing = command(root, &origin);
    missing.args(["team", "list", "--operator"]);
    let (exit, report) = diagnostic(missing).await;
    assert_eq!(exit, Some(12), "{report}");
    assert_eq!(report["code"], "client_authentication_failed");

    let _saved = fixture_operator::FixtureOperator::save(root, &origin, "fixture-operator");
    let mut explicit = command(root, &origin);
    explicit.args(["team", "list", "--operator"]);
    let (exit, report) = diagnostic(explicit).await;
    assert_eq!(exit, Some(69), "{report}");
    assert_eq!(report["code"], "local_protected_state_unsupported");
    assert_eq!(fs::read(slot).unwrap(), b"saved trust");
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn explicit_operator_checks_the_ca_at_the_userprofile_config_root() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let config = azami_config::user_config_path(None, Some(root)).unwrap();
    let slot = azami_config::worker_trust_path(None, Some(root), &origin).unwrap();
    fs::create_dir_all(slot.parent().unwrap()).unwrap();
    fs::write(config, format!("version = 1\nserver_url = {origin:?}\n")).unwrap();
    fs::write(&slot, b"saved trust").unwrap();

    let _saved = fixture_operator::FixtureOperator::save(root, &origin, "fixture-operator");
    let mut explicit = command(root, &origin);
    explicit
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("AZAMI_SERVER_URL")
        .env("USERPROFILE", root)
        .args(["team", "list", "--operator"]);
    let (exit, report) = diagnostic(explicit).await;
    assert_eq!(exit, Some(69), "{report}");
    assert_eq!(report["code"], "local_protected_state_unsupported");
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
    assert_eq!(fs::read(slot).unwrap(), b"saved trust");
}

#[tokio::test]
async fn unusable_matching_private_ca_is_not_treated_as_absent() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let slot = azami_config::worker_trust_path(Some(&root.join("config")), None, &origin).unwrap();
    fs::create_dir_all(slot.parent().unwrap()).unwrap();

    let retired = root.join("retired trust");
    fs::create_dir(&retired).unwrap();
    // A junction can represent a broken reference without requiring symlink privileges.
    let junction = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/j"])
        .arg(&slot)
        .arg(&retired)
        .output()
        .await
        .unwrap();
    assert!(junction.status.success(), "{junction:?}");
    fs::remove_dir(&retired).unwrap();
    assert!(fs::symlink_metadata(&slot).is_ok());
    assert_eq!(
        fs::metadata(&slot).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );

    let _saved = fixture_operator::FixtureOperator::save(root, &origin, "fixture-operator");
    let explicit = || {
        let mut command = command(root, &origin);
        command.args(["team", "list", "--operator"]);
        command
    };
    let (exit, report) = diagnostic(explicit()).await;
    assert_eq!(exit, Some(69), "{report}");
    assert_eq!(report["code"], "local_protected_state_unsupported");
    assert_eq!(report["retry_safe"], false);
    assert!(fs::symlink_metadata(&slot).is_ok());
    fs::remove_dir(&slot).unwrap();

    fs::write(&slot, b"saved trust").unwrap();
    let exclusive = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&slot)
        .unwrap();
    assert_eq!(fs::File::open(&slot).unwrap_err().raw_os_error(), Some(32));
    let (exit, report) = diagnostic(explicit()).await;
    assert_eq!(exit, Some(69), "{report}");
    assert_eq!(report["code"], "local_protected_state_unsupported");
    assert_eq!(report["retry_safe"], false);
    drop(exclusive);
    assert_eq!(fs::read(&slot).unwrap(), b"saved trust");
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn native_worker_trust_permits_connection_attempts_and_refuses_invalid_slots() {
    use azami_config::{CredentialKeyring as _, CredentialScope, CredentialTarget, OsKeyring};
    use core::mem::DropGuard;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    // TEMP can deliberately grant other accounts write access. Use the
    // standard user's profile directory, the same boundary as a real Worker.
    let local_app_data = std::env::var_os("LOCALAPPDATA").expect("Windows profile directory");
    let scratch = tempfile::tempdir_in(local_app_data).unwrap();
    let root = scratch.path();
    let target = CredentialTarget::new(&origin, CredentialScope::Worker).unwrap();
    assert!(OsKeyring.read(&target).unwrap().is_none());
    let credential = DropGuard::new(target, |target| {
        let _ = OsKeyring.forget(&target);
    });
    OsKeyring
        .write(&credential, &"fixture-worker-credential".into())
        .unwrap();
    assert!(OsKeyring.read(&credential).unwrap().is_some());
    let mut parameters = rcgen::CertificateParams::default();
    parameters.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let key = rcgen::KeyPair::generate().unwrap();
    // Certificate import stores canonical LF PEM on every platform.
    let pem = parameters
        .self_signed(&key)
        .unwrap()
        .pem()
        .replace("\r\n", "\n");
    let bundle = root.join("trust.json");
    fs::write(
        &bundle,
        serde_json::json!({"result":{"origin":origin,"ca_pem":pem}}).to_string(),
    )
    .unwrap();
    // Cover first publication and replacement with no external handle held.
    for _ in 0..2 {
        let imported = command(root, &origin)
            .args(["worker", "trust-import"])
            .arg(&bundle)
            .output()
            .await
            .unwrap();
        assert!(imported.status.success(), "{imported:?}");
    }

    let directory = root.join("azami").join("worker").join("trust");
    let filename = azami_config::worker_trust_path(Some(root), None, &origin).unwrap();
    let path = directory.join(filename.file_name().unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), pem);

    // A login task must find the saved origin again after sign-in. A working
    // credential for an origin supplied only by this shell cannot substitute.
    let mut install = command(root, &origin);
    install
        .args(["worker", "install", "--executable"])
        .arg(root.join("missing-azami.exe"));
    let (exit, report) = diagnostic(install).await;
    assert_eq!(exit, Some(12), "{report}");
    assert_eq!(report["code"], "client_authentication_failed");
    assert!(!directory.with_file_name("service").exists());

    let start = || {
        let mut cmd = command(root, &origin);
        cmd.args(["worker", "start"]);
        cmd
    };
    let expect_no_connection = || async {
        let (exit, report) = diagnostic(start()).await;
        assert_eq!(exit, Some(11), "{report}");
        assert_eq!(report["code"], "trust_load_failed");
        assert_eq!(report["retry_safe"], false);
        assert!(
            timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
    };

    fs::write(&path, "not a certificate").unwrap();
    expect_no_connection().await;
    fs::write(&path, &pem).unwrap();
    let exclusive = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    expect_no_connection().await;
    let mut refused_write = command(root, &origin);
    refused_write.args(["worker", "trust-import"]).arg(&bundle);
    let (exit, report) = diagnostic(refused_write).await;
    assert_eq!(exit, Some(74), "{report}");
    assert_eq!(report["code"], "trust_save_failed");
    drop(exclusive);
    assert_eq!(fs::read_to_string(&path).unwrap(), pem);
    let mut entries = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    entries.sort_unstable();
    let mut expected = vec![path.file_name().unwrap().to_owned(), "trust.lock".into()];
    expected.sort_unstable();
    assert_eq!(entries, expected);
    fs::remove_file(&path).unwrap();

    let retired = root.join("retired-ca");
    fs::create_dir(&retired).unwrap();
    let junction = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/j"])
        .arg(&path)
        .arg(&retired)
        .output()
        .await
        .unwrap();
    assert!(junction.status.success(), "{junction:?}");
    fs::remove_dir(&retired).unwrap();
    expect_no_connection().await;
    fs::remove_dir(&path).unwrap();

    for saved in [false, true] {
        if saved {
            // Publish through the supported import path again.
            let imported = command(root, &origin)
                .args(["worker", "trust-import"])
                .arg(&bundle)
                .output()
                .await
                .unwrap();
            assert!(imported.status.success(), "{imported:?}");
        }
        let mut child = start().spawn().unwrap();
        let socket = timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("valid and absent CA states permit a verified TLS connection attempt")
            .unwrap();
        drop(socket);
        child.kill().await.unwrap();
    }
}
