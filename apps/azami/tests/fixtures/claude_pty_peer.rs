//! Foreground terminal peer for the native delivery fixtures.

use super::*;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;

pub(super) const ROOT: &str = "AZAMI_TEST_CLAUDE_PTY_PEER_ROOT";
pub(super) const RECEIPTS: &str = "AZAMI_TEST_CLAUDE_PTY_PEER_RECEIPTS";

#[tokio::test]
async fn entry() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    rustix::process::setsid().unwrap();
    rustix::process::ioctl_tiocsctty(std::io::stdin()).unwrap();
    let pid = std::process::id();
    let config = root.join("home/.claude");
    let sessions = config.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let socket = managed_fixture_socket_name(&root, pid);
    fs::create_dir_all(socket.parent().unwrap()).unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
    let registration = sessions.join(format!("{pid}.json"));
    let stage = registration.with_extension("next");
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    let mut published = String::new();
    let receipts = std::env::var_os(RECEIPTS).is_some();
    let request = root.join("claude-cli-request");
    let capture = root.join("claude-inputs");
    loop {
        let session = fs::read_to_string(root.join("claude-session")).unwrap();
        let session = session.trim();
        if published != session {
            fs::write(
                &stage,
                json!({"pid": pid, "sessionId": session, "messagingSocketPath": socket})
                    .to_string(),
            )
            .unwrap();
            fs::rename(&stage, &registration).unwrap();
            fs::write(root.join("claude-registered"), pid.to_string()).unwrap();
            published = session.to_owned();
        }
        if receipts && request.exists() {
            let args: Vec<String> = serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
            fs::remove_file(&request).unwrap();
            let output = timeout(
                Duration::from_secs(10),
                Command::new(CURRENT)
                    .arg("--json")
                    .args(args)
                    .env("CLAUDE_CODE_SESSION_ID", session)
                    .kill_on_drop(true)
                    .output(),
            )
            .await
            .unwrap()
            .unwrap();
            let response = root.join("claude-cli-response");
            let staged_response = response.with_extension("next");
            fs::write(
                &staged_response,
                json!({
                    "status": output.status.code(),
                    "stdout": String::from_utf8(output.stdout).unwrap(),
                    "stderr": String::from_utf8(output.stderr).unwrap(),
                })
                .to_string(),
            )
            .unwrap();
            fs::rename(staged_response, response).unwrap();
        }
        let acceptance = tokio::select! {
            () = async { terminate.recv().await; } => break,
            result = timeout(Duration::from_millis(50), listener.accept()) => result,
        };
        let Ok(Ok((peer, _))) = acceptance else {
            continue;
        };
        let mut line = String::new();
        let size = timeout(
            Duration::from_secs(2),
            BufReader::new(peer).read_line(&mut line),
        )
        .await
        .unwrap()
        .unwrap();
        if size == 0 {
            continue;
        }
        let offer: Value = serde_json::from_str(&line).unwrap();
        let mut journal = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&capture)
            .unwrap();
        writeln!(journal, "{offer}").unwrap();
        if receipts && offer["session_id"] == session {
            let mut child = Command::new(CURRENT)
                .arg("hook-receipt")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(
                    json!({
                        "hook_event_name": "UserPromptSubmit",
                        "session_id": session,
                        "prompt": offer["message"]["content"],
                    })
                    .to_string()
                    .as_bytes(),
                )
                .await
                .unwrap();
            let _ = child.wait().await.unwrap();
        }
    }
}
