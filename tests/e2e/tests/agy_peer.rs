#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{
    io::Write as _,
    process::{Command, Stdio},
};

use serde_json::{Value, json};

#[test]
fn isolated_peer_emits_hook_events_for_the_current_conversation() {
    let directory = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_azami-e2e-peer"))
        .args(["agy-peer", "conversation-a"])
        .env_clear()
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let sent = [
        json!({"prompt": "Test marker A"}),
        json!({"start": "conversation-b"}),
        json!({"prompt": "Test marker B"}),
    ]
    .into_iter()
    .try_for_each(|command| writeln!(input, "{command}"));
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    sent.unwrap();
    let events: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        events,
        [
            json!({"hookEventName":"SessionStart","conversationId":"conversation-a"}),
            json!({"hookEventName":"PreInvocation","conversationId":"conversation-a","lastUserInput":"Test marker A"}),
            json!({"hookEventName":"Stop","conversationId":"conversation-a","fullyIdle":true,"continuationActive":false}),
            json!({"hookEventName":"SessionStart","conversationId":"conversation-b"}),
            json!({"hookEventName":"PreInvocation","conversationId":"conversation-b","lastUserInput":"Test marker B"}),
            json!({"hookEventName":"Stop","conversationId":"conversation-b","fullyIdle":true,"continuationActive":false}),
        ]
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    let path = directory.path().to_owned();
    directory.close().unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn a_hidden_sender_targets_the_explicit_conversation() -> azami_e2e::Result<()> {
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::UnixListener,
        process::Command,
        time::{Duration, timeout},
    };

    let directory = tempfile::tempdir()?;
    let fixture = directory.path().join("agy");
    std::fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &fixture)?;
    let endpoint = directory.path().join("shared.sock");
    let server = UnixListener::bind(&endpoint)?;
    let mut sender = Command::new(fixture);
    sender
        .args(["--server", "--resume", "old-id", "-i", "Test exact input"])
        .env_clear()
        .env("AZAMI_E2E_AGY_SERVER", &endpoint)
        .kill_on_drop(true);
    let observe = async {
        let (stream, _) = server.accept().await?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await?;
        assert_eq!(
            serde_json::from_str::<Value>(&line)?,
            json!({"action":"input","conversation":"old-id","body":"Test exact input"})
        );
        stream.get_mut().write_all(b"{\"accepted\":true}\n").await?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    };
    let (output, ()) = timeout(Duration::from_secs(4), async {
        tokio::try_join!(async { Ok(sender.output().await?) }, observe)
    })
    .await??;
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    Ok(())
}

#[tokio::test]
async fn the_offline_window_exposes_its_own_pid_before_cli_use() -> azami_e2e::Result<()> {
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::UnixListener,
        process::Command,
        time::{Duration, timeout},
    };

    let directory = tempfile::tempdir()?;
    let file = |name| directory.path().join(name);
    let fixture = file("agy");
    std::fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &fixture)?;
    let endpoint = file("shared.sock");
    let server = UnixListener::bind(&endpoint)?;
    let control = UnixListener::bind(file("control.sock"))?;
    let session = uuid::Uuid::new_v4().to_string();
    let child = Command::new(fixture)
        .args(["--server", "--resume", &session])
        .env_clear()
        .env("AZAMI_E2E_AGY_SERVER", &endpoint)
        .env("AZAMI_E2E_TRANSCRIPT", file("conversation.jsonl"))
        .env("AZAMI_E2E_CONTROL", file("control.sock"))
        .env("AZAMI_E2E_PROVIDER_SOCKET", file("provider-socket"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let pid = child.id().expect("the fixture window started");
    let observe = async {
        let reply = async |action: &str, status: Value| {
            let (stream, _) = server.accept().await?;
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await?;
            assert_eq!(serde_json::from_str::<Value>(&line)?["action"], action);
            stream
                .get_mut()
                .write_all(format!("{status}\n").as_bytes())
                .await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        };
        reply("open", json!({"conversation_id":session})).await?;
        let (mut cli, _) = control.accept().await?;
        let marker: Value = serde_json::from_slice(&std::fs::read(file("provider-socket"))?)?;
        assert_eq!(marker, json!([pid, endpoint]));
        cli.write_all(b"{\"exit\":true}\n").await?;
        reply("close", Value::Null).await
    };
    let (output, ()) = timeout(Duration::from_secs(4), async {
        tokio::try_join!(async { Ok(child.wait_with_output().await?) }, observe)
    })
    .await??;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[path = "../../support/pty.rs"]
mod pty;

#[tokio::test]
async fn a_pty_paste_and_concurrent_startup_input_stay_separate() -> azami_e2e::Result<()> {
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
        net::{UnixListener, UnixStream},
        process::Command,
        time::{Duration, timeout},
    };

    async fn next(server: &UnixListener) -> azami_e2e::Result<(UnixStream, Value)> {
        let (stream, _) = server.accept().await?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await?;
        Ok((stream.into_inner(), serde_json::from_str(&line)?))
    }

    let directory = tempfile::tempdir()?;
    let executable = directory.path().join("agy");
    std::fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &executable)?;
    let endpoint = directory.path().join("shared.sock");
    let server = UnixListener::bind(&endpoint)?;
    let command = || {
        let mut child = Command::new(&executable);
        child
            .args(["--server", "--resume", "conversation"])
            .env_clear()
            .env("AZAMI_E2E_AGY_SERVER", &endpoint)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        child
    };
    let (mut master, slave) = pty::open_pty()?;
    let mut sender = command().stdin(slave).spawn()?;
    let mut stdout = BufReader::new(sender.stdout.take().expect("sender stdout"));
    let body = format!("{}TAIL", "x".repeat(1020));
    timeout(Duration::from_secs(4), async {
        let (mut connection, status) = next(&server).await?;
        assert_eq!(
            status,
            json!({"action":"status","conversation":"conversation"})
        );
        connection
            .write_all(b"{\"confirmation_pending\":false}\n")
            .await?;
        let mut ready = String::new();
        stdout.read_line(&mut ready).await?;
        assert_eq!(
            serde_json::from_str::<Value>(&ready)?["confirmation_pending"],
            false
        );
        write!(master, "\x1b[200~{}", &body[..512])?;

        let control = command().args(["-i", "separate control"]).spawn()?;
        let (mut connection, input) = next(&server).await?;
        assert_eq!(
            input,
            json!({"action":"input","conversation":"conversation","body":"separate control"})
        );
        connection.write_all(b"{\"accepted\":true}\n").await?;
        assert!(control.wait_with_output().await?.status.success());

        write!(master, "{}\x1b[201~\r", &body[512..])?;
        let (mut connection, input) = next(&server).await?;
        assert_eq!(
            input,
            json!({"action":"paste","conversation":"conversation","body":body})
        );
        connection.write_all(b"{\"accepted\":true}\n").await?;
        let output = sender.wait_with_output().await?;
        assert!(output.status.success(), "{output:?}");
        assert!(futures_util::FutureExt::now_or_never(server.accept()).is_none());
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;
    Ok(())
}
