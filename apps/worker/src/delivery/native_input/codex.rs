use std::{
    path::Path,
    time::{Duration, Instant},
};

use azami_plugin::worker::NativeRouteRejection;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::UnixStream;
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use super::until;
use crate::diagnostics::{Priority, emit};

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

pub(super) enum QueueReply {
    Accepted,
    Refused,
    Uncertain,
}

pub(super) fn record_queue_reply(reply: Option<Value>, delivery: &str) -> QueueReply {
    let refused = reply.as_ref().is_some_and(|reply| {
        reply.get("result").is_none() && reply.get("error").is_some_and(Value::is_object)
    });
    let reason = match reply {
        Some(reply) if reply.get("result").is_some() && reply.get("error").is_none() => {
            return QueueReply::Accepted;
        }
        Some(reply) => reply["error"]["message"]
            .as_str()
            .map_or("unclassified", |message| {
                if [
                    "no rollout found",
                    "thread not found:",
                    "thread not loaded:",
                ]
                .iter()
                .any(|phrase| message.contains(phrase))
                {
                    "thread_missing"
                } else {
                    "unclassified"
                }
            }),
        None => "reply_unavailable",
    };
    let event = json!({
        "event": "codex_queue_failed",
        "delivery_id": delivery,
        "reason": reason,
    });
    emit(Priority::Cause, format_args!("{event}"));
    if refused {
        QueueReply::Refused
    } else {
        QueueReply::Uncertain
    }
}
