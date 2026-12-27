//! Explicit discovery must not fall back to Operator configuration or expose secrets.
use std::process::Command;

#[test]
fn missing_local_pane_is_failure_without_operator_fallback() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        vec!["member", "show"],
        vec!["member", "list"],
        vec!["member", "show", "coordinator"],
        vec!["task", "list"],
        vec!["member", "add", "helper@pane", "--team", "run:x"],
        vec!["task", "write", "task:x", "--kind", "result"],
        vec!["task", "write", "--kind", "result"],
        vec!["task", "read"],
        vec!["team", "show"],
        vec!["team", "list"],
        vec!["pane", "list"],
    ] {
        for prefix in [vec![], vec!["--lang", "ja"], vec!["--json"]] {
            let output = Command::new(env!("CARGO_BIN_EXE_azami"))
                .env_clear()
                .env("HOME", home.path())
                .env("USERPROFILE", home.path())
                .env("AZAMI_TOKEN", "secret-operator-sentinel")
                .env("AZAMI_SERVER_URL", "not-a-valid-url")
                .current_dir(home.path())
                .args(&prefix)
                .args(&args)
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(!error.contains("secret-operator-sentinel"));
            assert!(!error.contains("not-a-valid-url"));
            assert!(
                error.contains("client_member_credential_rejected"),
                "{error}"
            );
            if prefix == ["--json"] {
                let value: serde_json::Value = serde_json::from_str(&error).unwrap();
                assert!(
                    value["next_commands"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                );
            }
        }
    }
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn reconnect_lookup_preserves_command_id_after_an_unverified_caller() {
    use azami_worker::hook_receipts::socket_path_for_runtime;
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::UnixListener,
        time::{Duration, timeout},
    };

    let home = tempfile::tempdir_in("/tmp").unwrap();
    let socket = socket_path_for_runtime(Some(home.path())).unwrap();
    std::fs::create_dir(socket.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(socket).unwrap();
    let client = tokio::process::Command::new(env!("CARGO_BIN_EXE_azami"))
        .env_clear()
        .env("HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .args([
            "--json",
            "member",
            "move",
            "reviewer",
            "--command-id",
            "reconnect-original",
        ])
        .kill_on_drop(true)
        .output();
    let worker = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut input = Vec::new();
        stream.read_to_end(&mut input).await.unwrap();
        let request: serde_json::Value = serde_json::from_slice(&input).unwrap();
        assert_eq!(request["reconnect"]["command"], "reconnect-original");
        assert_eq!(request["reconnect"]["lookup"], true);
        assert_eq!(request["reconnect"]["member"], "reviewer");
        stream
            .write_all(br#"{"status":"caller_unverified"}"#)
            .await
            .unwrap();
    };
    let (output, ()) = timeout(Duration::from_secs(10), async {
        tokio::join!(client, worker)
    })
    .await
    .unwrap();
    let output = output.unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], "reconnect_caller_unverified");
    assert_eq!(
        diagnostic["next_commands"],
        serde_json::json!(["azami member move 'reviewer' --command-id 'reconnect-original'"])
    );
}
