use std::{
    path::Path,
    sync::atomic::{AtomicU8, Ordering},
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

pub(super) fn protected_socket_path(alias: &Path) -> std::io::Result<std::path::PathBuf> {
    use sha2::{Digest as _, Sha256};
    use std::{io::ErrorKind, os::unix::ffi::OsStrExt as _};

    let directory = alias.parent().ok_or(ErrorKind::InvalidInput)?;
    let name = alias.file_name().ok_or(ErrorKind::InvalidInput)?;
    let alias = directory.canonicalize()?.join(name);
    let hash = Sha256::digest(alias.as_os_str().as_bytes());
    let uid = rustix::process::geteuid().as_raw();
    Ok(Path::new("/tmp")
        .canonicalize()?
        .join(format!("codex-daemon-{uid}/{}", hex::encode(hash))))
}

pub(super) async fn resolve_protected_alias(
    alias: &Path,
) -> std::io::Result<Option<std::path::PathBuf>> {
    use std::{
        io::ErrorKind,
        os::unix::fs::{FileTypeExt as _, MetadataExt as _},
    };
    let target = match tokio::fs::read_link(alias).await {
        Ok(path) => path,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let endpoint = protected_socket_path(alias)?;
    if target != endpoint {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let parent = endpoint.parent().ok_or(ErrorKind::InvalidInput)?;
    let metadata = match tokio::fs::symlink_metadata(parent).await {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let uid = rustix::process::geteuid().as_raw();
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o777 != 0o700 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    match tokio::fs::symlink_metadata(&endpoint).await {
        Ok(metadata) if metadata.file_type().is_socket() && metadata.uid() == uid => {
            Ok(Some(endpoint))
        }
        Ok(_) => Err(ErrorKind::PermissionDenied.into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) async fn verify_window_socket_path(
    window: &azami_plugin::worker::NativeSocket,
) -> std::io::Result<std::path::PathBuf> {
    use std::{
        io::ErrorKind,
        os::unix::fs::{FileTypeExt as _, MetadataExt as _},
    };
    let uid = rustix::process::geteuid().as_raw();
    let parent = window.path.parent().ok_or(ErrorKind::InvalidInput)?;
    let directory = tokio::fs::symlink_metadata(parent).await?;
    if !window.path.is_absolute()
        || !directory.is_dir()
        || directory.uid() != uid
        || directory.mode() & 0o777 != 0o700
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let socket = tokio::fs::symlink_metadata(&window.path).await?;
    if socket.file_type().is_symlink() {
        return resolve_protected_alias(&window.path)
            .await?
            .ok_or_else(|| ErrorKind::NotFound.into());
    }
    if !socket.file_type().is_socket() || socket.uid() != uid {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(window.path.clone())
}

pub(super) fn verify_window_peer(
    stream: &UnixStream,
    window: &azami_plugin::worker::NativeSocket,
) -> std::io::Result<()> {
    use std::io::ErrorKind;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use azami_plugin::claude_process::{process_stamp, verify_claude_peer};
        let uid = rustix::process::geteuid().as_raw();
        if verify_claude_peer(stream, window.process_id, uid).is_ok()
            && process_stamp(window.process_id, uid)
                .is_some_and(|(stamp, _)| stamp == window.process_generation)
        {
            return Ok(());
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = (stream, window);
    Err(ErrorKind::PermissionDenied.into())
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
    if stream.peer_cred().ok()?.uid() != rustix::process::getuid().as_raw() {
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

pub(super) fn latest_turn_request(session: &str, id: u64) -> String {
    json!({
        "id": id,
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
pub(super) use super::super::codex_steer_refusal as steer_refusal;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum QueueReply {
    NotLoaded,
    Accepted,
    AwaitingPickup,
    Busy,
    TurnPending,
    FoundInHistory,
    NoPickup,
    ReconciliationIncomplete,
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

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Active => "active",
            Self::NotLoaded => "notLoaded",
        }
    }

    pub(super) fn is_loaded(self) -> bool {
        matches!(self, Self::Idle | Self::Active)
    }
}

pub(super) async fn thread_status(
    connection: &mut super::CodexConnection,
    session: &str,
) -> Option<ThreadStatus> {
    read_thread_status(connection, &mut 6, session).await
}

async fn read_thread_status(
    connection: &mut super::CodexConnection,
    request_id: &mut u64,
    session: &str,
) -> Option<ThreadStatus> {
    let result = read(
        connection,
        request_id,
        "thread/read",
        json!({"threadId": session, "includeTurns": false}),
    )
    .await?;
    let thread = &result["thread"];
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
    history_scans: &AtomicU8,
    (mut activity, checked_turn): (Option<ThreadStatus>, bool),
) -> Option<SubmissionEvidence> {
    const MAX_HISTORY_SCANS_PER_OFFER: u8 = 2;
    let mut request_id = 3;
    let mut incomplete = false;
    let mut busy = false;
    let mut skipped_history = false;
    for read_history in [false, true, false]
        .into_iter()
        .skip(usize::from(checked_turn))
    {
        if read_history {
            // A positive live queue check stays cheap. Bound requests that
            // replay a legacy rollout even if the thread reports busy.
            if history_scans
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |scans| {
                    (scans < MAX_HISTORY_SCANS_PER_OFFER).then(|| scans + 1)
                })
                .is_err()
            {
                incomplete = true;
                skipped_history = true;
                continue;
            }
            match read_history_evidence(connection, &mut request_id, session, delivery, reference)
                .await
            {
                Some(evidence @ (SubmissionEvidence::Queued | SubmissionEvidence::InHistory)) => {
                    return Some(evidence);
                }
                Some(SubmissionEvidence::Idle) => activity = Some(ThreadStatus::Idle),
                Some(SubmissionEvidence::Busy) => activity = Some(ThreadStatus::Active),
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
    if skipped_history && activity.is_none() && delivery.starts_with("delivery:message:") {
        activity = read_thread_status(connection, &mut request_id, session).await;
    }
    if activity == Some(ThreadStatus::Active) || (busy && !incomplete) {
        Some(SubmissionEvidence::Busy)
    } else if incomplete {
        None
    } else {
        Some(SubmissionEvidence::Idle)
    }
}

async fn read(
    connection: &mut super::CodexConnection,
    request_id: &mut u64,
    method: &str,
    params: Value,
) -> Option<Value> {
    let mut reply = read_reply(connection, request_id, method, params).await?;
    if reply.get("error").is_some() {
        return None;
    }
    reply.as_object_mut()?.remove("result")
}

async fn read_reply(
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
    connection.reply(id).await
}

pub(super) async fn latest_turn_has_input(
    connection: &mut super::CodexConnection,
    session: &str,
    input_id: &str,
) -> bool {
    let result = read(
        connection,
        &mut 7,
        "thread/turns/list",
        json!({"threadId": session, "limit": 1, "sortDirection": "desc", "itemsView": "summary"}),
    )
    .await;
    result
        .as_ref()
        .and_then(|result| result["data"].as_array()?.first())
        .and_then(|turn| turn_has_submission(turn, input_id, ""))
        == Some(true)
}

async fn read_history_evidence(
    connection: &mut super::CodexConnection,
    request_id: &mut u64,
    session: &str,
    delivery: &str,
    reference: &str,
) -> Option<SubmissionEvidence> {
    // A full thread/read can exceed the socket's reply limit even when a
    // recent input is visible in a small page of turn summaries.
    let mut cursor = Value::Null;
    let mut cursors = std::collections::HashSet::new();
    let mut complete = true;
    for page in 0..8 {
        let reply = read_reply(
            connection,
            request_id,
            "thread/turns/list",
            json!({
                "threadId": session, "limit": 16, "cursor": cursor,
                "sortDirection": "desc", "itemsView": "summary"
            }),
        )
        .await?;
        if page == 0 && reply["error"]["code"] == -32601 {
            let result = read(
                connection,
                request_id,
                "thread/read",
                json!({"threadId": session, "includeTurns": true}),
            )
            .await?;
            return history_has_submission(&result, session, delivery, reference);
        }
        let result = reply.get("result")?;
        for turn in result["data"].as_array()? {
            match turn_has_submission(turn, delivery, reference) {
                Some(true) => return Some(SubmissionEvidence::InHistory),
                Some(false) if turn["itemsView"] == "full" => {}
                _ => complete = false,
            }
        }
        cursor = match result.get("nextCursor") {
            Some(Value::String(next)) if !next.is_empty() && cursors.insert(next.clone()) => {
                Value::String(next.clone())
            }
            None | Some(Value::Null) if complete => {
                return match read_thread_status(connection, request_id, session).await? {
                    ThreadStatus::Idle => Some(SubmissionEvidence::Idle),
                    ThreadStatus::Active => Some(SubmissionEvidence::Busy),
                    ThreadStatus::NotLoaded => None,
                };
            }
            _ => return None,
        };
    }
    None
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
        if turn_has_submission(turn, delivery, reference)? {
            return Some(SubmissionEvidence::InHistory);
        }
    }
    match thread["status"]["type"].as_str()? {
        "active" => Some(SubmissionEvidence::Busy),
        "idle" if !partial => Some(SubmissionEvidence::Idle),
        _ => None,
    }
}

fn turn_has_submission(turn: &Value, delivery: &str, reference: &str) -> Option<bool> {
    for item in turn.get("items")?.as_array()? {
        if item.get("type")?.as_str()? == "userMessage"
            && (item.get("clientId").and_then(Value::as_str) == Some(delivery)
                || content_has_reference(item.get("content")?, reference)?)
        {
            return Some(true);
        }
    }
    Some(false)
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

/// Return whether Codex refused to queue this input before storing it. Codex can report an
/// internal error after it stores the input, so only these codes prove that it did not.
fn queue_refused(reply: &Value) -> bool {
    const INVALID_REQUEST: i64 = -32600;
    const METHOD_NOT_FOUND: i64 = -32601;
    const INVALID_PARAMS: i64 = -32602;
    const OVERLOADED: i64 = -32001;
    reply.get("result").is_none()
        && matches!(
            reply["error"]["code"].as_i64(),
            Some(INVALID_REQUEST | METHOD_NOT_FOUND | INVALID_PARAMS | OVERLOADED)
        )
}

pub(super) fn record_queue_reply(reply: Option<Value>, delivery: &str) -> QueueReply {
    let refused = reply.as_ref().is_some_and(queue_refused);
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

#[cfg(test)]
#[tokio::test]
async fn a_dedicated_alias_does_not_redirect_to_another_owned_socket() {
    use azami_plugin::worker::NativeSocket;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use std::num::NonZeroU64;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let directory = tempfile::tempdir_in("/tmp").unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = directory.path().join("app.sock");
    let other = directory.path().join("other.sock");
    let _unused = std::os::unix::net::UnixListener::bind(&other).unwrap();
    symlink(other, &path).unwrap();
    let hint = NativeSocket {
        path,
        process_id: crate::SYNTHETIC_PID,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        process_generation: NonZeroU64::MIN,
        #[cfg(target_os = "macos")]
        identity: tests::identity(),
    };
    assert_eq!(
        verify_window_socket_path(&hint).await.unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied,
    );
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::super::{
        AgentCatalog, CodexQueue, CodexReconciliation, Command, Delivery, DeliveryAction,
        DeliveryPurpose, DirectInput, DirectWindowError, HostFuture, NativeSessionIdentity,
        NativeSocket, NonSubmissionReason, SessionId, Submission, SubmissionOutcome, TargetId,
        WorkerHost, submit_codex, try_direct_input_with,
    };
    use super::*;
    use azami_plugin::worker::{HostUnavailable, ObservationSubscription};
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };
    const SESSION: &str = "e7393f7a-5df7-4984-a32e-5e805aa92377";
    const BINDING: &str = "opaque-binding";
    const WINDOW: &str = "window";
    const LISTENER_READY: &str = "Codex fixture listening";

    #[cfg(target_os = "macos")]
    pub(super) fn identity() -> NativeSessionIdentity {
        NativeSessionIdentity {
            target: TargetId("pane".into()),
            binding: SessionId(BINDING.into()),
            agent_label: "codex".into(),
            id: SESSION.into(),
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    struct DedicatedCodexHost {
        socket: azami_plugin::worker::NativeSocket,
        change_session: bool,
        check_socket: bool,
        observations: AtomicUsize,
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    impl WorkerHost for DedicatedCodexHost {
        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("the fixture must not submit through the terminal");
        }

        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            panic!("dedicated Codex uses the live target lookup")
        }

        fn native_sessions_at<'a>(
            &'a self,
            target: &'a TargetId,
        ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
            let observed = self.observations.fetch_add(1, Ordering::Relaxed);
            let id = if self.change_session && observed > 0 {
                "replacement"
            } else {
                SESSION
            };
            Box::pin(std::future::ready(Ok(vec![NativeSessionIdentity {
                target: target.clone(),
                binding: SessionId(BINDING.into()),
                agent_label: "codex".into(),
                id: id.into(),
            }])))
        }

        fn window_id_at<'a>(
            &'a self,
            _target: &'a TargetId,
        ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
            Box::pin(std::future::ready(Ok(Some(WINDOW.into()))))
        }

        fn native_socket_for_window<'a>(
            &'a self,
            _identity: &'a NativeSessionIdentity,
            _window_id: &'a str,
        ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
            Box::pin(async move {
                if self.check_socket
                    && tokio::fs::symlink_metadata(&self.socket.path)
                        .await
                        .is_err()
                {
                    return Err(NativeRouteRejection::SocketMissing);
                }
                Ok(Some(self.socket.clone()))
            })
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_codex_checks_the_peer_and_loaded_thread_before_input() {
        use azami_plugin::claude_process::process_stamp;
        use serde_json::Value;
        use std::{os::unix::fs::PermissionsExt as _, process::Stdio};
        use tokio::io::{AsyncBufReadExt as _, BufReader};

        let uid = rustix::process::geteuid().as_raw();

        for (case, requests) in [
            (
                "active",
                vec![
                    "initialize",
                    "initialized",
                    "thread/read",
                    "thread/turns/list",
                    "thread/loaded/list",
                    "thread/read",
                    "turn/steer",
                ],
            ),
            (
                "changed",
                vec![
                    "initialize",
                    "initialized",
                    "thread/read",
                    "thread/turns/list",
                    "thread/loaded/list",
                    "thread/read",
                ],
            ),
            (
                "other-thread",
                vec!["initialize", "initialized", "thread/read"],
            ),
            ("unloaded", vec!["initialize", "initialized", "thread/read"]),
            (
                "shared-closed",
                vec!["initialize", "initialized", "thread/read"],
            ),
            (
                "shared-foreground",
                vec![
                    "initialize",
                    "initialized",
                    "thread/read",
                    "thread/queue/add",
                ],
            ),
            (
                "window-changed-queue",
                vec![
                    "initialize",
                    "initialized",
                    "thread/read",
                    "thread/loaded/list",
                    "thread/read",
                ],
            ),
            (
                "window-changed-steer",
                vec![
                    "initialize",
                    "initialized",
                    "thread/read",
                    "thread/turns/list",
                    "thread/loaded/list",
                    "thread/read",
                ],
            ),
            ("other-launcher", vec![]),
            ("rebound-path", vec![]),
            ("wrong-generation", vec![]),
            ("missing", vec![]),
            (
                "held-missing",
                vec!["initialize", "initialized", "thread/read"],
            ),
        ] {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
                .unwrap();
            let path = directory.path().join("app.sock");
            let original_listener = (case == "rebound-path").then(|| {
                let listener = tokio::net::UnixListener::bind(&path).unwrap();
                std::fs::remove_file(&path).unwrap();
                listener
            });
            let mut listener = (!matches!(case, "missing" | "held-missing")).then(|| {
                Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "delivery::native_input::codex::tests::dedicated_codex_listener_fixture",
                        "--nocapture",
                    ])
                    .stdout(Stdio::piped())
                    .env("AZAMI_CODEX_FIXTURE_DIRECTORY", directory.path())
                    .env("AZAMI_CODEX_FIXTURE_CASE", case)
                    .kill_on_drop(true)
                    .spawn()
                    .unwrap()
            });
            let budget = Instant::now() + Duration::from_secs(5);
            let mut listener_output = listener
                .as_mut()
                .map(|child| BufReader::new(child.stdout.take().unwrap()).lines());
            if let Some(output) = &mut listener_output {
                // The socket path can exist before listen(2) has completed.
                let ready = until(budget, async {
                    while let Some(line) = output.next_line().await? {
                        if line == LISTENER_READY {
                            return Ok::<_, std::io::Error>(true);
                        }
                    }
                    Ok(false)
                })
                .await;
                assert!(
                    matches!(ready, Some(Ok(true))),
                    "listener did not start for {case}: {ready:?}"
                );
            }
            let process_id = if matches!(case, "other-launcher" | "rebound-path") {
                std::process::id()
            } else {
                listener
                    .as_ref()
                    .and_then(tokio::process::Child::id)
                    .unwrap_or(std::process::id())
            };
            let (mut process_generation, _) = process_stamp(process_id, uid).unwrap();
            if case == "wrong-generation" {
                process_generation = process_generation.saturating_add(1);
            }
            let fallback = directory.path().join("fallback");
            crate::delivery::executable_fixture::write_executable(
                &fallback,
                "#!/bin/sh\n: > \"$(dirname \"$0\")/stdio-started\"\n",
                0o700,
            );
            let endpoint = CodexQueue {
                executable: fallback,
                socket: Some(path.clone()),
                window: (!case.starts_with("shared-")).then_some(NativeSocket {
                    path,
                    process_id,
                    process_generation,
                    #[cfg(target_os = "macos")]
                    identity: identity(),
                }),
            };
            let session = SessionId(SESSION.into());
            if matches!(case, "active" | "changed" | "unloaded") {
                let offer = Delivery {
                    action: DeliveryAction::DirectHandOff.into(),
                    purpose: DeliveryPurpose::TeamMessage.into(),
                    delivery_id: "delivery:dedicated".into(),
                    window_id: Some(WINDOW.into()),
                    pane_id: "pane".into(),
                    expected_session_id: BINDING.into(),
                    ..Delivery::default()
                };
                let host = DedicatedCodexHost {
                    socket: endpoint.window.clone().unwrap(),
                    change_session: case == "changed",
                    check_socket: false,
                    observations: AtomicUsize::new(0),
                };
                let result = try_direct_input_with(
                    &host,
                    &AgentCatalog::bundled().unwrap(),
                    &offer,
                    &TargetId(offer.pane_id.clone()),
                    "Dedicated input",
                    (
                        budget,
                        CodexReconciliation::None,
                        false,
                        &super::super::CodexDeliveryProbe::default(),
                        None,
                        None,
                    ),
                    (
                        async |_: &str, _: Instant| panic!("must not select the shared route"),
                        |_: &str, _| true,
                        || async { Ok(()) },
                    ),
                )
                .await;
                match (case, result) {
                    ("active", Ok(DirectInput::Native(_, SubmissionOutcome::Uncertain)))
                    | ("changed", Err(DirectWindowError::Unavailable))
                    | ("unloaded", Ok(DirectInput::CodexThreadMissing)) => {}
                    _ => panic!("unexpected dedicated outcome for {case}"),
                }
            } else {
                let shared = case.starts_with("shared-");
                let delivery = if shared {
                    "delivery:message:fixture"
                } else {
                    "delivery:dedicated"
                };
                let result = submit_codex::<NonSubmissionReason, _>(
                    &endpoint,
                    SESSION,
                    delivery,
                    (Some(delivery), case != "window-changed-queue", false),
                    Submission {
                        target: &TargetId("pane".into()),
                        expected_session: &session,
                        text: "Dedicated input",
                        deadline: budget,
                    },
                    (
                        (|| false, None),
                        async || {
                            if directory.path().join("window-changed").exists() {
                                Err(NonSubmissionReason::RejectedBeforeInput)
                            } else {
                                Ok(())
                            }
                        },
                        None,
                        (
                            shared || case == "held-missing",
                            std::future::ready(Ok(case == "shared-foreground")),
                        ),
                    ),
                    None,
                )
                .await;
                if case == "shared-foreground" {
                    assert_eq!(result, Ok(QueueReply::AwaitingPickup));
                } else if case == "shared-closed" {
                    assert_eq!(result, Ok(QueueReply::NotLoaded));
                } else if case == "held-missing" {
                    assert_eq!(result, Ok(QueueReply::NotLoaded));
                    let host = DedicatedCodexHost {
                        socket: endpoint.window.clone().unwrap(),
                        change_session: false,
                        check_socket: false,
                        observations: AtomicUsize::new(0),
                    };
                    let catalog = AgentCatalog::bundled().unwrap();
                    let check = || {
                        super::super::check_codex_delivery(
                            &host,
                            &catalog,
                            ("pane", WINDOW, SESSION),
                        )
                    };
                    assert_eq!(
                        check().await,
                        None,
                        "a missing socket leaves the hold eligible for another check"
                    );
                    let available = tokio::net::UnixListener::bind(&host.socket.path).unwrap();
                    let fixture = tokio::spawn(serve_codex_fixture(
                        available,
                        directory.path().join("socket-requests"),
                        "active".into(),
                    ));
                    assert_eq!(check().await, Some(true));
                    until(budget, fixture).await.unwrap().unwrap();
                } else {
                    assert_eq!(result, Err(NonSubmissionReason::RejectedBeforeInput));
                }
            }
            if let Some(listener) = &mut listener {
                assert!(
                    until(budget, listener.wait())
                        .await
                        .unwrap()
                        .unwrap()
                        .success(),
                    "{case}"
                );
            }
            drop(original_listener);
            assert!(!directory.path().join("stdio-started").exists(), "{case}");
            let observed = std::fs::read_to_string(directory.path().join("socket-requests"))
                .unwrap_or_default();
            assert_eq!(
                observed
                    .lines()
                    .map(
                        |line| serde_json::from_str::<Value>(line).unwrap()["method"]
                            .as_str()
                            .unwrap()
                            .to_owned()
                    )
                    .collect::<Vec<_>>(),
                requests,
                "{case}"
            );
        }
    }

    #[tokio::test]
    async fn legacy_handoff_defers_a_missing_dedicated_listener_and_recovers_once() {
        use super::super::{
            handle_offer_with, runtime_catalog,
            tests::{admit, bind_ack, deferral_ack, delivery_deferral_request, offer},
        };
        use crate::delivery::{
            DeliveryInputGate,
            tests::{append_fixture_field, connect_fixture_worker},
        };
        use azami_plugin::claude_process::process_stamp;
        use std::os::unix::fs::PermissionsExt as _;

        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let dedicated_path = directory.path().join("dedicated.sock");
        let shared_path = directory.path().join("shared.sock");
        let shared = tokio::net::UnixListener::bind(&shared_path).unwrap();
        let dedicated_log = directory.path().join("dedicated.log");
        let before_input_log = directory.path().join("before-input.log");
        let shared_log = directory.path().join("shared.log");
        let process_id = std::process::id();
        let uid = rustix::process::geteuid().as_raw();
        let host = DedicatedCodexHost {
            socket: NativeSocket {
                path: dedicated_path.clone(),
                process_id,
                process_generation: process_stamp(process_id, uid).unwrap().0,
                #[cfg(target_os = "macos")]
                identity: identity(),
            },
            change_session: false,
            check_socket: true,
            observations: AtomicUsize::new(0),
        };
        let catalog = runtime_catalog(azami_i18n::Language::English).unwrap();
        let find_shared = async |_: &str, _: Instant| {
            Ok(CodexQueue {
                executable: PathBuf::new(),
                socket: Some(shared_path.clone()),
                window: None,
            })
        };
        let run = async |offer: Delivery, responses| {
            let (worker, server) = connect_fixture_worker(responses).await;
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            handle_offer_with(
                &host,
                &catalog,
                &worker,
                &gate,
                offer,
                Duration::from_secs(3),
                &find_shared,
            )
            .await
            .unwrap();
            server.await.unwrap()
        };
        let scenario = async {
            let first = run(offer(), vec![deferral_ack()]).await;
            assert_eq!(first, [delivery_deferral_request(b" \x038\x06")]);

            // Lose the path after opening the selected socket and checking the thread.
            // The input path must actually ask the provider again before queue/add.
            let dedicated = tokio::net::UnixListener::bind(&dedicated_path).unwrap();
            let (after_selection, ()) = tokio::join!(
                run(offer(), vec![bind_ack(), admit(), deferral_ack()]),
                serve_codex_fixture(dedicated, before_input_log.clone(), "legacy-lost".into()),
            );
            let mut detail = b" \x03".to_vec();
            append_fixture_field(&mut detail, 0x2a, b"admission");
            append_fixture_field(&mut detail, 0x32, b"\x08\x01\x10\x03");
            assert_eq!(after_selection[2], delivery_deferral_request(&detail));
            assert!(!dedicated_path.exists());

            for case in ["legacy-second-conversation", "legacy-lost-probe"] {
                let dedicated = tokio::net::UnixListener::bind(&dedicated_path).unwrap();
                let log = directory.path().join(case);
                let (requests, ()) = tokio::join!(
                    run(offer(), vec![bind_ack(), admit(), deferral_ack()]),
                    serve_codex_fixture(dedicated, log.clone(), case.into()),
                );
                assert_eq!(requests.len(), 3, "{case} must not record a Receipt");
                assert!(requests[2].starts_with(&delivery_deferral_request(b"")));
                let requests = std::fs::read_to_string(log).unwrap();
                assert!(requests.contains("thread/loaded/list"));
                assert!(!requests.contains("thread/queue/add"));
                std::fs::remove_file(&dedicated_path).unwrap();
            }

            let dedicated = tokio::net::UnixListener::bind(&dedicated_path).unwrap();
            let mut check = offer();
            check.action = DeliveryAction::CheckRecovery.into();
            check.recovery_check_id = "check".into();
            let mut ready = Vec::new();
            append_fixture_field(&mut ready, 0x0a, b"delivery");
            append_fixture_field(&mut ready, 0x12, b"generation");
            append_fixture_field(&mut ready, 0x1a, b"check");
            ready.extend([0x20, 1]);
            assert_eq!(
                run(
                    check,
                    vec![(
                        "/azami.v1.WorkerService/ReportDeliveryRecovery",
                        "200 OK",
                        "application/proto",
                        b"
\x05check"
                            .to_vec(),
                    )]
                )
                .await,
                [ready]
            );
            let mut successor = offer();
            successor.delivery_id = "delivery:recovered".into();
            let (_, ()) = tokio::join!(
                run(successor, vec![bind_ack(), admit()]),
                serve_codex_fixture(dedicated, dedicated_log.clone(), "legacy".into()),
            );
            assert_eq!(
                check_thread(
                    &shared_path,
                    SESSION,
                    Instant::now() + Duration::from_secs(3)
                )
                .await,
                Ok(true)
            );
        };
        let scenario = Box::pin(scenario);
        tokio::time::timeout(Duration::from_secs(8), async {
            tokio::join!(
                serve_codex_fixture(shared, shared_log.clone(), "legacy".into()),
                scenario,
            );
        })
        .await
        .unwrap();
        let input_count = |path| {
            std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .filter(|line| line.contains("thread/queue/add"))
                .count()
        };
        assert_eq!(input_count(before_input_log), 0);
        assert_eq!(input_count(shared_log), 0);
        assert_eq!(input_count(dedicated_log), 1);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn dedicated_codex_listener_fixture() {
        let Some(directory) = std::env::var_os("AZAMI_CODEX_FIXTURE_DIRECTORY").map(PathBuf::from)
        else {
            return;
        };
        let case = std::env::var("AZAMI_CODEX_FIXTURE_CASE").unwrap();
        let listener = tokio::net::UnixListener::bind(directory.join("app.sock")).unwrap();
        {
            use std::io::Write as _;

            let mut output = std::io::stdout().lock();
            writeln!(output, "\n{LISTENER_READY}").unwrap();
            output.flush().unwrap();
        }
        serve_codex_fixture(listener, directory.join("socket-requests"), case).await;
    }

    async fn serve_codex_fixture(
        listener: tokio::net::UnixListener,
        log_path: PathBuf,
        case: String,
    ) {
        use futures_util::{SinkExt as _, StreamExt as _};
        use serde_json::{Value, json};
        use std::io::Write as _;
        use tokio_tungstenite::tungstenite::Message;

        let (mut stream, _) = tokio::time::timeout(Duration::from_secs(4), listener.accept())
            .await
            .unwrap()
            .unwrap();
        if matches!(
            case.as_str(),
            "other-launcher" | "rebound-path" | "wrong-generation"
        ) {
            use tokio::io::AsyncReadExt as _;
            assert_eq!(stream.read(&mut [0]).await.unwrap(), 0);
            return;
        }
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut log = std::fs::File::create(&log_path).unwrap();
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            writeln!(log, "{text}").unwrap();
            let request: Value = serde_json::from_str(&text).unwrap();
            if case.starts_with("window-changed-")
                && request["method"] == "thread/read"
                && request["params"]["includeTurns"] == false
                && request["id"] == 21
            {
                // The old connection still answers for the same conversation.
                // Move the window while this final conversation reply is pending.
                std::fs::write(log_path.with_file_name("window-changed"), []).unwrap();
            }
            let result = match request["method"].as_str().unwrap() {
                "initialize" => json!({}),
                "initialized" => continue,
                "thread/loaded/list" => match case.as_str() {
                    "legacy-lost-probe" => return,
                    "legacy-second-conversation" => {
                        json!({"data":[SESSION,"01234567-89ab-cdef-0123-456789abcdef"]})
                    }
                    _ => json!({"data":[SESSION]}),
                },
                "thread/read" => {
                    if case == "legacy-lost" && log_path.with_file_name("dedicated.sock").exists() {
                        std::fs::remove_file(log_path.with_file_name("dedicated.sock")).unwrap();
                    }
                    json!({"thread": {
                        "id": if case == "other-thread" { json!("other") } else { request["params"]["threadId"].clone() },
                        "status": {"type": if case == "unloaded" || case.starts_with("shared-") { "notLoaded" } else { "active" }}
                    }})
                }
                "thread/queue/add" => {
                    assert_eq!(request["params"]["threadId"], SESSION);
                    if case == "legacy" {
                        assert!(
                            request["params"]["input"][0]["text"]
                                .as_str()
                                .unwrap()
                                .contains("assignment body")
                        );
                    } else {
                        assert_eq!(case, "shared-foreground");
                        assert_eq!(
                            request["params"]["clientUserMessageId"],
                            "delivery:message:fixture"
                        );
                    }
                    json!({})
                }
                "thread/turns/list" => {
                    json!({"data": [{"id": "turn", "status": "inProgress"}]})
                }
                "turn/steer" => {
                    assert_eq!(
                        request["params"]["clientUserMessageId"],
                        "delivery:dedicated"
                    );
                    assert_eq!(request["params"]["input"][0]["text"], "Dedicated input");
                    json!({"turnId": "turn"})
                }
                method => panic!("unexpected request {method}"),
            };
            socket
                .send(Message::Text(
                    json!({"id": request["id"], "result": result})
                        .to_string()
                        .into(),
                ))
                .await
                .unwrap();
        }
    }
}
