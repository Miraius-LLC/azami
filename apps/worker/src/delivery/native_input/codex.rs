use std::{path::Path, process::Stdio, time::Instant};

use azami_plugin::worker::NativeRouteRejection;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
};

use super::until;
use crate::diagnostics::{Priority, emit};

pub(super) async fn check_thread(
    executable: &Path,
    session: &str,
    deadline: Instant,
) -> Result<(), NativeRouteRejection> {
    until(deadline, read_thread(executable, session))
        .await
        .ok_or(NativeRouteRejection::DeadlineExpired)?
        .ok_or(NativeRouteRejection::NoEligibleRoute)?
}

async fn read_thread(executable: &Path, session: &str) -> Option<Result<(), NativeRouteRejection>> {
    let mut child = Command::new(executable)
        .args(["app-server", "--listen", "stdio://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    let mut replies = BufReader::new(child.stdout.take()?.take(512 * 1024)).lines();
    input
        .write_all(b"{\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"azami\",\"version\":\"0.0.0\"}}}\n")
        .await
        .ok()?;
    while let Some(line) = replies.next_line().await.ok()? {
        let reply: Value = serde_json::from_str(&line).ok()?;
        if reply["id"] == 1 {
            reply["result"].as_object()?;
            break;
        }
    }
    let request = json!({
        "id": 2,
        "method": "thread/read",
        "params": {"threadId": session, "includeTurns": false}
    });
    input
        .write_all(format!("{{\"method\":\"initialized\"}}\n{request}\n").as_bytes())
        .await
        .ok()?;
    while let Some(line) = replies.next_line().await.ok()? {
        let reply: Value = serde_json::from_str(&line).ok()?;
        if reply["id"] != 2 {
            continue;
        }
        if reply["result"]["thread"]["id"].as_str() == Some(session) {
            return Some(Ok(()));
        }
        let error = &reply["error"];
        if error["code"] == -32600
            && ["thread not loaded: ", "thread not found: "]
                .iter()
                .any(|prefix| {
                    error["message"]
                        .as_str()
                        .and_then(|text| text.strip_prefix(prefix))
                        == Some(session)
                })
        {
            return Some(Err(NativeRouteRejection::CodexThreadMissing));
        }
        return None;
    }
    None
}

pub(super) async fn record_queue_exit(child: &mut Child, delivery: &str, deadline: Instant) {
    let Some(stderr) = child.stderr.take() else {
        return;
    };
    let mut prefix = Vec::new();
    let mut stderr = stderr.take(4096);
    let result = until(deadline, async {
        let drain = async {
            stderr.read_to_end(&mut prefix).await?;
            tokio::io::copy(&mut stderr.into_inner(), &mut tokio::io::sink()).await
        };
        tokio::join!(child.wait(), drain).0
    })
    .await;
    let (exit_code, reason) = match result {
        Some(Ok(status)) if status.success() => return,
        Some(Ok(status)) => (status.code(), stderr_reason(&prefix)),
        Some(Err(_)) => (None, "wait_failed"),
        None => (None, "deadline_expired"),
    };
    let event = json!({
        "event": "codex_queue_failed",
        "delivery_id": delivery,
        "exit_code": exit_code,
        "reason": reason,
    });
    emit(Priority::Cause, format_args!("{event}"));
}

fn stderr_reason(stderr: &[u8]) -> &'static str {
    let stderr = String::from_utf8_lossy(stderr);
    for (phrase, reason) in [
        ("no rollout found", "thread_missing"),
        ("thread not found:", "thread_missing"),
        ("thread not loaded:", "thread_missing"),
        ("does not support thread/queue/add", "queue_unsupported"),
        ("failed to load config", "configuration_unavailable"),
    ] {
        if stderr.contains(phrase) {
            return reason;
        }
    }
    if stderr.is_empty() {
        "stderr_empty"
    } else {
        "stderr_unclassified"
    }
}
