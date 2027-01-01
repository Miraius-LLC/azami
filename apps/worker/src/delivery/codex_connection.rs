//! One connection to a Codex app server, shared by every route that submits to it.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    io,
    time::Instant,
};

use tokio::time::timeout_at;

use super::input_write::{InputDeadline, InputWriteOutcome, InputWriter};

#[cfg(unix)]
pub(super) type LocalStream = tokio::net::UnixStream;
/// Tokio has no Windows type for local sockets. Its TCP stream carries the same readiness
/// and bytes. Do not use its TCP addresses or options.
#[cfg(windows)]
pub(super) type LocalStream = tokio::net::TcpStream;

pub(super) async fn until<T>(deadline: Instant, operation: impl Future<Output = T>) -> Option<T> {
    if Instant::now() >= deadline {
        return None;
    }
    timeout_at(deadline.into(), operation).await.ok()
}

pub(crate) fn codex_thread_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

/// Return the ID of the request this frame answers. Codex numbers its own requests too.
pub(super) fn reply_id(frame: &serde_json::Value) -> Option<u64> {
    if frame.get("method").is_some() {
        return None;
    }
    frame["id"].as_u64()
}

/// What a reply to `thread/queue/add` establishes about its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QueueAnswer {
    Accepted,
    /// Codex refused the input before storing it.
    Refused,
    Uncertain,
}

impl QueueAnswer {
    /// Codex can report an internal error after it stores the input, so only these codes
    /// prove that it did not.
    pub(super) fn read(reply: Option<&serde_json::Value>) -> Self {
        const INVALID_REQUEST: i64 = -32600;
        const METHOD_NOT_FOUND: i64 = -32601;
        const INVALID_PARAMS: i64 = -32602;
        const OVERLOADED: i64 = -32001;
        let Some(reply) = reply else {
            return Self::Uncertain;
        };
        match (reply.get("result"), reply.get("error")) {
            (Some(_), None) => Self::Accepted,
            (None, Some(error))
                if matches!(
                    error["code"].as_i64(),
                    Some(INVALID_REQUEST | METHOD_NOT_FOUND | INVALID_PARAMS | OVERLOADED)
                ) =>
            {
                Self::Refused
            }
            _ => Self::Uncertain,
        }
    }
}

pub(super) fn codex_conversation_changed(frame: &serde_json::Value) -> bool {
    matches!(
        frame["method"].as_str(),
        Some("thread/started" | "thread/closed")
    )
}

pub(super) async fn selectable_codex_conversation(
    connection: &mut CodexConnection,
    expected: Option<&str>,
    request_id: &mut u64,
    mut signals: Option<&mut (bool, bool)>,
) -> Option<String> {
    let mut reply = async |connection: &mut CodexConnection,
                           single: Option<u64>,
                           reads: &BTreeMap<u64, &str>| {
        // The caller bounds the probe by time. Busy children can emit many notifications.
        connection
            .read_matching(usize::MAX, |frame| {
                if let Some((_, changed)) = signals.as_deref_mut() {
                    *changed |= codex_conversation_changed(frame);
                }
                reply_id(frame).is_some_and(|id| single == Some(id) || reads.contains_key(&id))
            })
            .await
            .ok()
    };
    let mut conversation = None;
    let mut cursor = None;
    let mut seen_cursors = BTreeSet::new();
    let mut checked = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut confirming = false;
    let mut root_still_loaded = false;
    loop {
        *request_id += 1;
        connection
            .send(
                &serde_json::json!({
                    "id":request_id, "method":"thread/loaded/list", "params":{"cursor":cursor}
                })
                .to_string(),
            )
            .await?;
        let mut reads = BTreeMap::new();
        let response = reply(connection, Some(*request_id), &reads).await?;
        let result = response.get("result")?;
        for id in result.get("data")?.as_array()? {
            let id = id.as_str().filter(|id| codex_thread_id(id))?;
            if confirming {
                if missing.contains(id) || !checked.contains(id) {
                    return None;
                }
                root_still_loaded |= conversation.as_deref() == Some(id);
                continue;
            }
            checked.insert(id.to_owned());
            if expected == Some(id) {
                if conversation.replace(id.to_owned()).is_some() {
                    if let Some((waiting, _)) = &mut signals {
                        *waiting = true;
                    }
                    return None;
                }
                continue;
            }
            *request_id += 1;
            connection
                .send(
                    &serde_json::json!({
                        "id":request_id, "method":"thread/read",
                        "params":{"threadId":id,"includeTurns":false}
                    })
                    .to_string(),
                )
                .await?;
            reads.insert(*request_id, id);
        }
        while !reads.is_empty() {
            let response = reply(connection, None, &reads).await?;
            let id = reads.remove(&response["id"].as_u64()?)?;
            if response.get("error").is_some() {
                missing.insert(id.to_owned());
                continue;
            }
            let thread = &response["result"]["thread"];
            if thread["id"].as_str() != Some(id) {
                return None;
            }
            let source = thread["threadSource"].as_str();
            if matches!(source, Some("thread_title" | "tui_side_chat"))
                || !thread["parentThreadId"].is_null()
                || thread["source"].get("subAgent").is_some()
            {
                continue;
            }
            if conversation.replace(id.to_owned()).is_some() {
                if let Some((waiting, _)) = &mut signals {
                    *waiting = true;
                }
                return None;
            }
        }
        match &result["nextCursor"] {
            serde_json::Value::Null if !confirming && !missing.is_empty() => {
                confirming = true;
                seen_cursors.clear();
                cursor = None;
            }
            serde_json::Value::Null => break,
            serde_json::Value::String(next) if seen_cursors.insert(next.clone()) => {
                cursor = Some(next.clone());
            }
            _ => return None,
        }
    }
    if confirming && conversation.is_some() && !root_still_loaded {
        return None;
    }
    if conversation.is_none()
        && let Some((empty, _)) = signals
    {
        *empty = true;
    }
    conversation
}

type CodexSocket = tokio_tungstenite::WebSocketStream<InputWriter<LocalStream>>;

pub(super) struct CodexStdio {
    _child: tokio::process::Child,
    input: InputWriter<tokio::process::ChildStdin>,
    output: tokio::io::BufReader<tokio::process::ChildStdout>,
}

pub(super) enum CodexConnection {
    #[cfg_attr(
        windows,
        expect(dead_code, reason = "every Windows server has a socket")
    )]
    Stdio(Box<CodexStdio>),
    Socket(Box<CodexSocket>),
}

impl CodexConnection {
    pub(super) const MAX_REPLY_BYTES: usize = 1024 * 1024;

    /// Start a server that serves only this connection.
    #[cfg(unix)]
    pub(super) fn start(executable: &std::path::Path) -> Option<Self> {
        let mut child = tokio::process::Command::new(executable)
            .args(["app-server", "--stdio"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let input = child.stdin.take()?;
        let output = tokio::io::BufReader::new(child.stdout.take()?);
        Some(Self::Stdio(Box::new(CodexStdio {
            _child: child,
            input: InputWriter::new(input),
            output,
        })))
    }

    /// Open the protocol on a stream whose peer the caller verifies.
    pub(super) async fn over(stream: LocalStream) -> io::Result<Self> {
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(Self::MAX_REPLY_BYTES))
            .max_frame_size(Some(Self::MAX_REPLY_BYTES));
        let (socket, _) = tokio_tungstenite::client_async_with_config(
            "ws://localhost/",
            InputWriter::new(stream),
            Some(config),
        )
        .await
        .map_err(io::Error::other)?;
        Ok(Self::Socket(Box::new(socket)))
    }

    pub(super) async fn send(&mut self, json: &str) -> Option<()> {
        use futures_util::SinkExt as _;
        use tokio::io::AsyncWriteExt as _;

        match self {
            Self::Stdio(stdio) => {
                stdio.input.write_all(json.as_bytes()).await.ok()?;
                stdio.input.write_all(b"\n").await.ok()
            }
            Self::Socket(socket) => socket
                .send(tokio_tungstenite::tungstenite::Message::Text(
                    json.to_owned().into(),
                ))
                .await
                .ok(),
        }
    }

    pub(super) fn begin_input(&mut self, deadline: InputDeadline) {
        match self {
            Self::Stdio(stdio) => stdio.input.begin(deadline, false),
            Self::Socket(socket) => socket.get_mut().begin(deadline, false),
        }
    }

    pub(super) fn finish_input(&mut self, sent: bool) -> InputWriteOutcome {
        match self {
            Self::Stdio(stdio) => stdio.input.finish(sent),
            Self::Socket(socket) => socket.get_mut().finish(sent),
        }
    }

    pub(super) async fn send_input(
        &mut self,
        json: &str,
        deadline: Instant,
        input_deadline: Option<InputDeadline>,
    ) -> InputWriteOutcome {
        if let Some(fence) = input_deadline {
            self.begin_input(fence);
        }
        let sent = matches!(
            until(deadline, async {
                use tokio::io::AsyncWriteExt as _;

                self.send(json).await?;
                if input_deadline.is_some()
                    && let Self::Stdio(stdio) = self
                {
                    stdio.input.flush().await.ok()?;
                }
                Some(())
            })
            .await,
            Some(Some(()))
        );
        if input_deadline.is_some() {
            self.finish_input(sent)
        } else if sent {
            InputWriteOutcome::Sent
        } else {
            InputWriteOutcome::Uncertain
        }
    }

    pub(super) async fn read_matching(
        &mut self,
        limit: usize,
        mut matches: impl FnMut(&serde_json::Value) -> bool,
    ) -> io::Result<serde_json::Value> {
        use futures_util::StreamExt as _;
        use std::io::{Error, ErrorKind};
        use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _};
        use tokio_tungstenite::tungstenite::{Error as SocketError, Message};

        for _ in 0..limit {
            let value: serde_json::Value = match self {
                Self::Stdio(stdio) => {
                    let mut line = Vec::new();
                    let mut bounded = (&mut stdio.output).take(Self::MAX_REPLY_BYTES as u64);
                    if bounded.read_until(b'\n', &mut line).await? == 0 {
                        return Err(ErrorKind::UnexpectedEof.into());
                    }
                    if !line.ends_with(b"\n") {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    serde_json::from_slice(&line)?
                }
                Self::Socket(socket) => {
                    let frame = socket
                        .next()
                        .await
                        .ok_or(ErrorKind::UnexpectedEof)?
                        .map_err(|error| match error {
                            SocketError::Capacity(_) => Error::new(ErrorKind::InvalidData, error),
                            SocketError::Io(error) => error,
                            _ => Error::other(error),
                        })?;
                    match frame {
                        Message::Text(text) => serde_json::from_str(text.as_str())?,
                        Message::Close(_) => return Err(ErrorKind::UnexpectedEof.into()),
                        _ => continue,
                    }
                }
            };
            if matches(&value) {
                return Ok(value);
            }
        }
        Err(ErrorKind::InvalidData.into())
    }

    pub(super) async fn initialize(&mut self) -> Option<()> {
        self.send(r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"azami","version":"1"},"capabilities":{"experimentalApi":true}}}"#).await?;
        let reply = self
            .read_matching(usize::MAX, |frame| reply_id(frame) == Some(1))
            .await
            .ok()?;
        if reply.get("result").is_none() || reply.get("error").is_some() {
            return None;
        }
        self.send(r#"{"method":"initialized"}"#).await
    }
}
