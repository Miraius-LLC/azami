#![cfg(windows)]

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
        for args in [
            &["operator", "save"][..],
            &["operator", "forget"],
            &["login", &origin],
            &["login", &origin, "--with-worker"],
            &["approve", &origin],
            &["worker", "join", &origin],
            &["worker", "join", &origin, "--code"],
            &["worker", "recover", &origin],
            &["worker", "start"],
            &["worker", "trust-import", "absent.json"],
        ] {
            let mut command = command(root, &origin);
            command.args(args);
            let (exit, report) = diagnostic(command).await;
            assert_eq!(exit, Some(69), "{args:?}: {report}");
            assert_eq!(report["code"], "local_protected_state_unsupported");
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

    let mut explicit = command(root, &origin);
    explicit
        .env("AZAMI_TOKEN", "fixture-operator")
        .args(["team", "list", "--operator"]);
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

    let explicit = || {
        let mut command = command(root, &origin);
        command
            .env("AZAMI_TOKEN", "fixture-operator")
            .args(["team", "list", "--operator"]);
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
