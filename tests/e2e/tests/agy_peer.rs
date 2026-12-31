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
    let attempts = directory.path().join("agy-startup-attempts.jsonl");
    assert_eq!(
        std::fs::read_to_string(&attempts)?,
        "\"Test exact input\"\n"
    );
    sender.env_remove("AZAMI_E2E_AGY_SERVER");
    let refused = timeout(Duration::from_secs(4), sender.output()).await??;
    assert!(!refused.status.success(), "{refused:?}");
    assert_eq!(
        std::fs::read_to_string(&attempts)?,
        "\"Test exact input\"\n\"Test exact input\"\n"
    );
    Ok(())
}

#[tokio::test]
async fn ordinary_window_holds_tcp_and_publishes_status_from_its_child() -> azami_e2e::Result<()> {
    for (shared, resumed) in [(false, false), (true, false), (true, true)] {
        check_ordinary_window(shared, resumed).await?;
    }
    Ok(())
}

async fn check_ordinary_window(shared: bool, resumed: bool) -> azami_e2e::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    use tokio::{
        io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
        net::{TcpListener, UnixListener},
        process::Command,
        time::{Duration, timeout},
    };

    let directory = tempfile::tempdir()?;
    let file = |name| directory.path().join(name);
    let fixture = file("agy");
    std::fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &fixture)?;
    let endpoint = file("shared.sock");
    let server = UnixListener::bind(&endpoint)?;
    let tcp = TcpListener::bind("127.0.0.1:0").await?;
    std::fs::write(
        endpoint.with_extension("tcp"),
        format!("{} {}", std::process::id(), tcp.local_addr()?),
    )?;
    let control = UnixListener::bind(file("control.sock"))?;
    let callback = file("callback");
    std::fs::write(
        &callback,
        "#!/bin/sh\nprintf '%s\\n' \"$PPID\" \"$*\" \"$AZAMI_AGY_STATUS_LINE\" > \"$CALLBACK_META\"\n/bin/cat > \"$CALLBACK_JSON\"\n",
    )?;
    std::fs::set_permissions(&callback, std::fs::Permissions::from_mode(0o700))?;
    let session = resumed.then(|| uuid::Uuid::new_v4().to_string());
    if shared {
        let profile = file(".gemini/antigravity-cli");
        std::fs::create_dir_all(&profile)?;
        std::fs::write(
            profile.join("settings.json"),
            br#"{"sharedServer":"auto-start"}"#,
        )?;
    }
    let mut command = Command::new(fixture);
    if let Some(session) = &session {
        command.args(["--resume", session]);
    }
    let child = command
        .env_clear()
        .env("HOME", directory.path())
        .env("AZAMI_E2E_AGY_SERVER", &endpoint)
        .env("AZAMI_E2E_BINARY", callback)
        .env("CALLBACK_META", file("callback-meta"))
        .env("CALLBACK_JSON", file("callback.json"))
        .env("AZAMI_E2E_TRANSCRIPT", file("conversation.jsonl"))
        .env("AZAMI_E2E_CONTROL", file("control.sock"))
        .env("AZAMI_E2E_PROVIDER_SOCKET", file("provider-socket"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let pid = child.id().expect("the fixture window started");
    let observe = async {
        let request = async |action: &str| {
            let (stream, _) = server.accept().await?;
            let mut stream = BufReader::new(stream);
            let mut line = String::new();
            stream.read_line(&mut line).await?;
            let request: Value = serde_json::from_str(&line)?;
            assert_eq!(request["action"], action);
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((stream.into_inner(), request))
        };
        let (mut stream, opened) = request("open").await?;
        assert_eq!(opened["conversation"], json!(session));
        assert_eq!(opened["attached"], shared);
        stream
            .write_all(format!("{}\n", json!({"conversation_id":session})).as_bytes())
            .await?;
        let (cli, _) = control.accept().await?;
        let mut cli = BufReader::new(cli);
        let marker: Value = serde_json::from_slice(&std::fs::read(file("provider-socket"))?)?;
        assert_eq!(marker, json!([pid, endpoint]));
        let assert_callback = |selection: Value| -> azami_e2e::Result<()> {
            assert_eq!(
                std::fs::read_to_string(file("callback-meta"))?,
                format!("{pid}\nhook-receipt\n1\n")
            );
            let published: Value = serde_json::from_slice(&std::fs::read(file("callback.json"))?)?;
            assert_eq!(
                published,
                json!({"conversation_id":selection,"agent_state":"idle"})
            );
            Ok(())
        };
        assert_callback(json!(session))?;
        let mut connection = if shared {
            let (socket, peer) = tcp.accept().await?;
            assert!(peer.ip().is_loopback());
            assert_eq!(socket.local_addr()?, tcp.local_addr()?);
            assert_eq!(
                socket.try_read(&mut [0]).unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            Some(socket)
        } else {
            assert!(futures_util::FutureExt::now_or_never(tcp.accept()).is_none());
            None
        };

        cli.get_mut()
            .write_all(b"{\"provider_event\":\"clear-session\"}\n")
            .await?;
        let (mut stream, switched) = request("open").await?;
        let new_session = switched["conversation"]
            .as_str()
            .expect("the switched conversation");
        assert_ne!(Some(new_session), session.as_deref());
        stream
            .write_all(format!("{}\n", json!({"conversation_id":new_session})).as_bytes())
            .await?;
        let mut reply = String::new();
        cli.read_line(&mut reply).await?;
        assert_callback(json!(new_session))?;
        assert!(futures_util::FutureExt::now_or_never(tcp.accept()).is_none());

        cli.get_mut().write_all(b"{\"exit\":true}\n").await?;
        let (mut stream, _) = request("close").await?;
        stream.write_all(b"null\n").await?;
        if let Some(socket) = &mut connection {
            assert_eq!(socket.read(&mut [0]).await?, 0);
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    };
    let (output, ()) = timeout(Duration::from_secs(4), async {
        tokio::try_join!(async { Ok(child.wait_with_output().await?) }, observe)
    })
    .await??;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[tokio::test]
async fn the_daemon_owns_a_disposable_loopback_listener() -> azami_e2e::Result<()> {
    use tokio::{
        io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader},
        net::TcpStream,
        process::Command,
        time::{Duration, timeout},
    };

    let directory = tempfile::tempdir()?;
    let fixture = directory.path().join("agy");
    std::fs::hard_link(env!("CARGO_BIN_EXE_azami-e2e-peer"), &fixture)?;
    let endpoint = directory.path().join("shared.sock");
    let mut daemon = Command::new(fixture)
        .args(["server", "run"])
        .env_clear()
        .env("AZAMI_E2E_AGY_SERVER", &endpoint)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    timeout(Duration::from_secs(4), async {
        let mut stdout = BufReader::new(daemon.stdout.take().expect("daemon stdout"));
        let mut line = String::new();
        stdout.read_line(&mut line).await?;
        assert_eq!(line.trim_end(), "Listening");
        let discovery = std::fs::read_to_string(endpoint.with_extension("tcp"))?;
        let (pid, address) = discovery.split_once(' ').expect("daemon discovery");
        assert_eq!(pid.parse::<u32>()?, daemon.id().expect("daemon PID"));
        let address = address.parse::<std::net::SocketAddrV4>()?;
        assert_eq!(*address.ip(), std::net::Ipv4Addr::LOCALHOST);
        let mut stream = TcpStream::connect(address).await?;
        assert_eq!(stream.peer_addr()?, address.into());
        daemon.kill().await?;
        // Some platforms can reset a connection that was still in the accept queue.
        match stream.read(&mut [0]).await {
            Ok(0) => {}
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
            result => panic!("the owned daemon still has a live attachment: {result:?}"),
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;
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
