#![cfg(windows)]

use std::{fs, path::Path, process::Stdio, time::Duration};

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
            &["node", "add", &origin][..],
            &["node", "add", &origin, "--replace"],
        ] {
            let mut request = command(root, &origin);
            request.args(args);
            let (exit, report) = diagnostic(request).await;
            assert_eq!(exit, Some(2), "{args:?}: {report}");
            assert_eq!(report["code"], "enrollment_terminal_required");
            assert_eq!(report["retry_safe"], false);
        }
        for args in [
            &["login", &origin][..],
            &["node", "add", &origin, "--with-worker"],
        ] {
            let mut invalid = command(root, &origin);
            invalid.args(args);
            let (exit, report) = diagnostic(invalid).await;
            assert_eq!(exit, Some(2), "{args:?}: {report}");
            assert_eq!(report["code"], "invalid_arguments");
        }

        if seeded {
            for file in preserved {
                assert_eq!(fs::read(root.join(file)).unwrap(), b"preserve");
            }
            assert_eq!(fs::read_dir(root).unwrap().count(), 2);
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
async fn explicit_operator_with_no_credential_refuses_before_connecting() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let mut missing = command(root, &origin);
    missing.args(["team", "list", "--operator"]);
    let (exit, report) = diagnostic(missing).await;
    assert_eq!(exit, Some(12), "{report}");
    assert_eq!(report["code"], "client_authentication_failed");
    assert!(
        timeout(Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
}
