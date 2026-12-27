use std::{net::TcpListener, path::Path, process::Stdio, time::Duration};

fn command(root: &Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_azami"));
    command
        .env_remove("AZAMI_TOKEN")
        .env_remove("AZAMI_SERVER_URL")
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("LOCALAPPDATA", root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .current_dir(root)
        .args(["--lang", "en", "--json"])
        .kill_on_drop(true);
    command
}

#[tokio::test]
async fn retired_worker_pairing_and_piped_credentials_leave_local_state_untouched() {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    for (args, exit, code) in [
        (&["worker", "pairing", &origin][..], 2, "invalid_arguments"),
        (&["worker", "join", &origin][..], 2, "invalid_arguments"),
        (
            &["worker", "trust-import", "fixture.json"][..],
            2,
            "invalid_arguments",
        ),
        (
            &["server", "trust-export", &origin][..],
            2,
            "invalid_arguments",
        ),
        (
            &["node", "add", &origin, "--ca", "fixture.pem"][..],
            2,
            "invalid_arguments",
        ),
        (
            &["login", &origin, "--with-worker"][..],
            2,
            "invalid_arguments",
        ),
        (&["login", &origin][..], 2, "invalid_arguments"),
        (
            &["node", "add", &origin, "--with-worker"][..],
            2,
            "invalid_arguments",
        ),
        (
            &["node", "add", &origin, "--yes"][..],
            2,
            "invalid_arguments",
        ),
        (&["setup", "--replace"][..], 2, "invalid_arguments"),
        (
            &["node", "add", &origin][..],
            2,
            "enrollment_terminal_required",
        ),
        (&["operator", "revoke-self"][..], 2, "invalid_arguments"),
        (
            &["worker", "revoke", &origin, "1234"][..],
            2,
            "invalid_arguments",
        ),
    ] {
        let mut child = command(root.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // The writer remains open, so reading a secret from stdin would hang.
        let stdin = child.stdin.take().unwrap();
        let output = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
            .await
            .expect("the command must not read stdin")
            .unwrap();
        drop(stdin);
        assert_eq!(output.status.code(), Some(exit), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty());
        let report: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(report["code"], code, "{args:?}: {report}");
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}
