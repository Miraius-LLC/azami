use std::{
    ffi::OsString,
    io::Read as _,
    os::unix::fs::FileTypeExt as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use azami_plugin::worker::NativeRouteRejection;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{io::AsyncReadExt, net::UnixStream, process::Child};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use super::until;
use crate::diagnostics::{Priority, emit};

// A wrapper can select a different remote only for the queue subcommand.
pub(super) fn daemon_socket(executable: &Path) -> Option<PathBuf> {
    let mut magic = [0; 4];
    std::fs::File::open(executable)
        .ok()?
        .read_exact(&mut magic)
        .ok()?;
    if !matches!(
        &magic,
        b"\x7fELF"
            | b"\xcf\xfa\xed\xfe"
            | b"\xfe\xed\xfa\xcf"
            | b"\xca\xfe\xba\xbe"
            | b"\xca\xfe\xba\xbf"
    ) {
        return None;
    }
    let home = std::env::var_os("CODEX_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".codex")))?;
    let socket = home
        .canonicalize()
        .ok()?
        .join("app-server-control/app-server-control.sock");
    std::fs::metadata(&socket)
        .ok()?
        .file_type()
        .is_socket()
        .then_some(socket)
}

pub(super) fn remote(socket: &Path) -> OsString {
    let mut endpoint = OsString::from("unix://");
    endpoint.push(socket);
    endpoint
}

pub(super) async fn check_thread(
    socket: &Path,
    session: &str,
    deadline: Instant,
) -> Result<bool, NativeRouteRejection> {
    let cutoff = deadline.min(Instant::now() + Duration::from_millis(150));
    let observation = until(cutoff, read_thread(socket, session)).await;
    match observation {
        Some(Some(result)) => result.map(|()| true),
        other => {
            let reason = if other.is_none() {
                "deadline_expired"
            } else {
                "unavailable"
            };
            let event = json!({"event": "codex_route_probe_inconclusive", "reason": reason});
            emit(Priority::Routine, format_args!("{event}"));
            Ok(false)
        }
    }
}

async fn read_thread(socket: &Path, session: &str) -> Option<Result<(), NativeRouteRejection>> {
    let stream = UnixStream::connect(socket).await.ok()?;
    if stream.peer_cred().ok()?.uid() != nix::unistd::Uid::current().as_raw() {
        return None;
    }
    let limit = Some(512 * 1024);
    let config = WebSocketConfig::default()
        .max_message_size(limit)
        .max_frame_size(limit);
    let (mut connection, _) = client_async_with_config("ws://localhost", stream, Some(config))
        .await
        .ok()?;
    connection
        .send(Message::Text(
            json!({
                "id": 1, "method": "initialize",
                "params": {"clientInfo": {"name": "azami", "version": "0.0.0"}}
            })
            .to_string()
            .into(),
        ))
        .await
        .ok()?;
    response(&mut connection, 1).await?["result"].as_object()?;
    for request in [
        json!({"method": "initialized"}),
        json!({"id": 2, "method": "thread/read", "params": {"threadId": session, "includeTurns": false}}),
    ] {
        connection
            .send(Message::Text(request.to_string().into()))
            .await
            .ok()?;
    }
    let reply = response(&mut connection, 2).await?;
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
    None
}

async fn response(connection: &mut WebSocketStream<UnixStream>, id: i64) -> Option<Value> {
    while let Some(message) = connection.next().await {
        if let Message::Text(text) = message.ok()? {
            let reply: Value = serde_json::from_str(text.as_str()).ok()?;
            if reply["id"] == id {
                return Some(reply);
            }
        }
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
