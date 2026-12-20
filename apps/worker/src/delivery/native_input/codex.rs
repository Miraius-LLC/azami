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

pub(super) fn latest_turn_request(session: &str) -> String {
    json!({
        "id": 3,
        "method": "thread/turns/list",
        "params": {
            "threadId": session,
            "limit": 1,
            "sortDirection": "desc",
            "itemsView": "notLoaded",
        },
    })
    .to_string()
}

pub(super) fn compatible_turn_request(session: &str) -> String {
    json!({
        "id": 5,
        "method": "thread/read",
        "params": {"threadId": session, "includeTurns": true},
    })
    .to_string()
}

pub(super) fn compatible_active_turn_id(reply: &Value, session: &str) -> Option<String> {
    let thread = &reply["result"]["thread"];
    if reply.get("error").is_some()
        || thread["id"].as_str() != Some(session)
        || thread["status"]["type"] != "active"
    {
        return None;
    }
    let turn = thread["turns"].as_array()?.last()?;
    let id = turn["id"].as_str().filter(|id| !id.is_empty())?;
    (turn["status"] == "inProgress").then(|| id.to_owned())
}

pub(super) fn active_turn_id(reply: &Value) -> Option<String> {
    if reply.get("error").is_some() {
        return None;
    }
    let turn = reply["result"]["data"].as_array()?.first()?;
    let id = turn["id"].as_str().filter(|id| !id.is_empty())?;
    (turn["status"] == "inProgress").then(|| id.to_owned())
}

/// Only an explicit refusal proves the steer did not accept the input.
pub(super) fn steer_was_refused(reply: Option<&Value>, expected: &str) -> bool {
    let Some(error) = reply
        .filter(|reply| reply.get("result").is_none())
        .and_then(|reply| reply.get("error"))
    else {
        return false;
    };
    if error["code"].as_i64() != Some(-32600) {
        return false;
    }
    let message = error["message"].as_str().unwrap_or_default();
    let mismatch = format!("expected active turn id `{expected}` but found `");
    let wrong_turn = message
        .strip_prefix(&mismatch)
        .and_then(|rest| rest.strip_suffix('`'))
        .is_some_and(|actual| !actual.is_empty() && actual != expected && !actual.contains('`'));
    let non_steerable = &error["data"]["codexErrorInfo"]["activeTurnNotSteerable"];
    message == "no active turn to steer"
        || wrong_turn
        || matches!(
            non_steerable["turnKind"].as_str(),
            Some("review" | "compact")
        )
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum QueueReply {
    Accepted,
    AwaitingPickup,
    FoundInHistory,
    Refused,
    Uncertain,
    EndpointUnavailable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ThreadStatus {
    Idle,
    Active,
    NotLoaded,
}

impl ThreadStatus {
    pub(super) fn parse(status: &Value) -> Option<Self> {
        match status["type"].as_str()? {
            "idle" => Some(Self::Idle),
            "active" => Some(Self::Active),
            "notLoaded" => Some(Self::NotLoaded),
            _ => None,
        }
    }

    pub(super) fn is_loaded(self) -> bool {
        matches!(self, Self::Idle | Self::Active)
    }
}

pub(super) fn is_loaded_notification(message: &Value, session: &str) -> bool {
    message["method"] == "thread/status/changed"
        && message["params"]["threadId"] == session
        && ThreadStatus::parse(&message["params"]["status"]).is_some_and(ThreadStatus::is_loaded)
}

pub(super) async fn thread_status(
    connection: &mut super::CodexConnection,
    session: &str,
    loaded: &mut bool,
) -> Option<ThreadStatus> {
    connection
        .send(
            &json!({
                "id": 6, "method": "thread/read",
                "params": {"threadId": session, "includeTurns": false}
            })
            .to_string(),
        )
        .await?;
    let reply = connection
        .read_reply_with(6, |message| {
            *loaded |= is_loaded_notification(message, session)
        })
        .await
        .ok()?;
    if reply.get("error").is_some() {
        return None;
    }
    let thread = &reply["result"]["thread"];
    if thread["id"].as_str()? != session {
        return None;
    }
    ThreadStatus::parse(&thread["status"])
}

pub(super) enum SubmissionEvidence {
    Queued,
    InHistory,
    Idle,
    Busy,
}

/// Read the live queue on both sides of history, so a submission moving
/// from the queue into a turn can be recognized in either place.
pub(super) async fn find_submission(
    connection: &mut super::CodexConnection,
    session: &str,
    delivery: &str,
    reference: &str,
) -> Option<SubmissionEvidence> {
    let mut request_id = 3;
    let mut incomplete = false;
    let mut busy = false;
    for read_history in [false, true, false] {
        if read_history {
            let result = read(
                connection,
                &mut request_id,
                "thread/read",
                json!({"threadId": session, "includeTurns": true}),
            )
            .await;
            match result
                .and_then(|result| history_has_submission(&result, session, delivery, reference))
            {
                Some(evidence @ (SubmissionEvidence::Queued | SubmissionEvidence::InHistory)) => {
                    return Some(evidence);
                }
                Some(SubmissionEvidence::Idle) => {}
                Some(SubmissionEvidence::Busy) => busy = true,
                None => incomplete = true,
            }
        } else {
            match queue_has_submission(connection, &mut request_id, session, delivery, reference)
                .await
            {
                Some(evidence @ (SubmissionEvidence::Queued | SubmissionEvidence::InHistory)) => {
                    return Some(evidence);
                }
                Some(SubmissionEvidence::Idle) => {}
                Some(SubmissionEvidence::Busy) => busy = true,
                None => incomplete = true,
            }
        }
    }
    (!incomplete).then_some(if busy {
        SubmissionEvidence::Busy
    } else {
        SubmissionEvidence::Idle
    })
}

async fn read(
    connection: &mut super::CodexConnection,
    request_id: &mut u64,
    method: &str,
    params: Value,
) -> Option<Value> {
    let id = *request_id;
    *request_id += 1;
    connection
        .send(&json!({"id": id, "method": method, "params": params}).to_string())
        .await?;
    let mut reply = connection.reply(id).await?;
    if reply.get("error").is_some() {
        return None;
    }
    reply.as_object_mut()?.remove("result")
}

async fn queue_has_submission(
    connection: &mut super::CodexConnection,
    request_id: &mut u64,
    session: &str,
    delivery: &str,
    reference: &str,
) -> Option<SubmissionEvidence> {
    let mut cursor = Value::Null;
    let mut cursors = std::collections::HashSet::new();
    let mut empty = true;
    loop {
        let result = read(
            connection,
            request_id,
            "thread/queue/list",
            json!({"threadId": session, "cursor": cursor}),
        )
        .await?;
        let entries = result.get("data")?.as_array()?;
        empty &= entries.is_empty();
        for entry in entries {
            if entry.get("clientUserMessageId").and_then(Value::as_str) == Some(delivery)
                || content_has_reference(entry.get("input")?, reference)?
            {
                return Some(SubmissionEvidence::Queued);
            }
        }
        cursor = match result.get("nextCursor") {
            None | Some(Value::Null) => {
                return Some(if empty {
                    SubmissionEvidence::Idle
                } else {
                    SubmissionEvidence::Busy
                });
            }
            Some(Value::String(next)) if cursors.insert(next.clone()) => {
                Value::String(next.clone())
            }
            _ => return None,
        };
    }
}

fn history_has_submission(
    result: &Value,
    session: &str,
    delivery: &str,
    reference: &str,
) -> Option<SubmissionEvidence> {
    let thread = result.get("thread")?;
    if thread.get("id")?.as_str()? != session {
        return None;
    }
    let mut partial = false;
    for turn in thread.get("turns")?.as_array()? {
        if turn.get("itemsView").is_some_and(|view| view != "full") {
            partial = true;
        }
        for item in turn.get("items")?.as_array()? {
            if item.get("type")?.as_str()? == "userMessage"
                && (item.get("clientId").and_then(Value::as_str) == Some(delivery)
                    || content_has_reference(item.get("content")?, reference)?)
            {
                return Some(SubmissionEvidence::InHistory);
            }
        }
    }
    match thread["status"]["type"].as_str()? {
        "active" => Some(SubmissionEvidence::Busy),
        "idle" if !partial => Some(SubmissionEvidence::Idle),
        _ => None,
    }
}

fn content_has_reference(content: &Value, reference: &str) -> Option<bool> {
    for input in content.as_array()? {
        if input.get("type")?.as_str()? == "text"
            && !reference.is_empty()
            && azami_message::DeliveryFrame::reference(input.get("text")?.as_str()?)
                == Some(reference)
        {
            return Some(true);
        }
    }
    Some(false)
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
