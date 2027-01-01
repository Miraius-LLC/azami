//! Input for a Codex app server that an Azami launcher still holds.

use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

use azami_plugin::NonSubmissionReason;

use super::{
    codex_connection::{CodexConnection, LocalStream, selectable_codex_conversation, until},
    input_write::{InputDeadline, InputWriteOutcome},
};

/// One input for the conversation that its recipient has open.
pub struct LaunchedCodexInput<'a> {
    pub conversation: &'a str,
    pub text: &'a str,
    /// Identifies this input in Codex history when the attempt is reconciled.
    pub message_id: &'a str,
    pub deadline: Instant,
    /// The same deadline on the host clock that advances during sleep.
    pub suspend_deadline: Duration,
}

/// What one attempt established about its input.
#[derive(Debug, PartialEq, Eq)]
pub enum CodexSubmission {
    /// Codex did not take the input, so another attempt cannot repeat it.
    NotSubmitted(NonSubmissionReason),
    /// Codex queued the input. This is not a Receipt.
    Queued,
    /// Codex may have the input. Reconcile it before any other attempt.
    Uncertain,
}

/// Submit to the server at a registered socket if it still shows the conversation.
///
/// Windows does not identify the process behind a local socket. `registered` must
/// report whether the launch is still registered and its original processes still run.
pub async fn submit_to_launched_codex(
    socket: &Path,
    registered: impl Fn() -> bool,
    input: LaunchedCodexInput<'_>,
) -> CodexSubmission {
    let fence = InputDeadline {
        io: input.deadline,
        suspend: input.suspend_deadline,
    };
    let refused = |reason| {
        CodexSubmission::NotSubmitted(if fence.expired() {
            NonSubmissionReason::DeadlineExpired
        } else {
            reason
        })
    };
    let opened = until(input.deadline, async {
        let mut connection = CodexConnection::over(connect(socket).await.ok()?)
            .await
            .ok()?;
        connection.initialize().await?;
        let conversation =
            selectable_codex_conversation(&mut connection, None, &mut 19, None).await?;
        Some((connection, conversation))
    })
    .await
    .flatten();
    let Some((mut connection, conversation)) = opened else {
        return refused(NonSubmissionReason::RejectedBeforeInput);
    };
    if conversation != input.conversation {
        return refused(NonSubmissionReason::SessionMismatch);
    }
    // Check this after connecting. Codex holds its socket until it exits, so a launch that
    // still runs now was also the server when this connection opened.
    if !registered() {
        return refused(NonSubmissionReason::AgentMissing);
    }
    const QUEUE_ID: u64 = 2;
    let queue = serde_json::json!({
        "id": QUEUE_ID,
        "method": "thread/queue/add",
        "params": {
            "threadId": input.conversation,
            "input": [{"type": "text", "text": input.text, "text_elements": []}],
            "clientUserMessageId": input.message_id,
        },
    })
    .to_string();
    match connection
        .send_input(&queue, input.deadline, Some(fence))
        .await
    {
        InputWriteOutcome::Sent => {}
        InputWriteOutcome::ExpiredBeforeInput => {
            return CodexSubmission::NotSubmitted(NonSubmissionReason::DeadlineExpired);
        }
        InputWriteOutcome::Uncertain => return CodexSubmission::Uncertain,
    }
    // The new turn can send many notifications before this reply.
    let reply = until(
        input.deadline,
        connection.read_matching(usize::MAX, |frame| frame["id"] == QUEUE_ID),
    )
    .await;
    match reply {
        Some(Ok(reply)) if reply["error"].is_object() && reply.get("result").is_none() => {
            CodexSubmission::NotSubmitted(NonSubmissionReason::RejectedBeforeInput)
        }
        Some(Ok(reply)) if reply.get("result").is_some() && reply.get("error").is_none() => {
            CodexSubmission::Queued
        }
        _ => CodexSubmission::Uncertain,
    }
}

#[cfg(unix)]
async fn connect(path: &Path) -> io::Result<LocalStream> {
    LocalStream::connect(path).await
}

/// Connect without a readiness driver for local sockets, which Tokio lacks on Windows.
#[cfg(windows)]
async fn connect(path: &Path) -> io::Result<LocalStream> {
    use socket2::{Domain, SockAddr, Socket, Type};

    let address = SockAddr::unix(path)?;
    let socket = tokio::task::spawn_blocking(move || {
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        socket.connect(&address)?;
        socket.set_nonblocking(true)?;
        io::Result::Ok(socket)
    })
    .await
    .map_err(io::Error::other)??;
    LocalStream::from_std(socket.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt as _, StreamExt as _};
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio_tungstenite::tungstenite::Message;

    const OPEN: &str = "a0000000-0000-0000-0000-000000000000";
    const OTHER: &str = "b0000000-0000-0000-0000-000000000000";

    struct Listener {
        #[cfg(unix)]
        socket: tokio::net::UnixListener,
        #[cfg(windows)]
        socket: socket2::Socket,
        path: std::path::PathBuf,
        _directory: tempfile::TempDir,
    }

    impl Listener {
        fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("app.sock");
            #[cfg(unix)]
            let socket = tokio::net::UnixListener::bind(&path).unwrap();
            #[cfg(windows)]
            let socket = {
                use socket2::{Domain, SockAddr, Socket, Type};
                let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
                socket.bind(&SockAddr::unix(&path).unwrap()).unwrap();
                socket.listen(1).unwrap();
                socket
            };
            Self {
                socket,
                path,
                _directory: directory,
            }
        }

        async fn accept(&self) -> LocalStream {
            #[cfg(unix)]
            return self.socket.accept().await.unwrap().0;
            #[cfg(windows)]
            {
                let socket = self.socket.try_clone().unwrap();
                let (peer, _) = tokio::task::spawn_blocking(move || socket.accept())
                    .await
                    .unwrap()
                    .unwrap();
                peer.set_nonblocking(true).unwrap();
                LocalStream::from_std(peer.into()).unwrap()
            }
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Answer {
        Accept,
        Refuse,
        /// Read the input and close without a reply.
        Close,
        /// Close after only part of the input has arrived.
        CloseMidway,
        /// Never report which conversations are loaded.
        Silent,
    }

    /// Serve one connection and return the inputs that arrived whole.
    async fn serve(
        listener: &Listener,
        loaded: &[&str],
        answer: Answer,
        after_conversation: impl Fn(),
    ) -> Vec<Value> {
        let mut inputs = Vec::new();
        let mut wire = tokio_tungstenite::accept_async(listener.accept().await)
            .await
            .unwrap();
        let mut unread = loaded.len();
        while let Some(Ok(Message::Text(request))) = wire.next().await {
            let request: Value = serde_json::from_str(&request).unwrap();
            let result = match request["method"].as_str().unwrap() {
                "initialize" => json!({}),
                "initialized" => continue,
                "thread/loaded/list" if answer == Answer::Silent => continue,
                "thread/loaded/list" => json!({"data": loaded}),
                "thread/read" => {
                    unread -= 1;
                    if unread == 0 {
                        after_conversation();
                    }
                    json!({"thread": {"id": request["params"]["threadId"]}})
                }
                "thread/queue/add" => {
                    inputs.push(request["params"].clone());
                    match answer {
                        Answer::Close => return inputs,
                        Answer::Refuse => {
                            let reply = json!({"id": request["id"], "error": {"code": -32600}});
                            wire.send(Message::text(reply.to_string())).await.unwrap();
                            continue;
                        }
                        _ => {}
                    }
                    for _ in 0..100 {
                        wire.send(Message::text(r#"{"method":"item/updated"}"#))
                            .await
                            .unwrap();
                    }
                    json!({})
                }
                method => panic!("unexpected {method}"),
            };
            let reply = json!({"id": request["id"], "result": result});
            wire.send(Message::text(reply.to_string())).await.unwrap();
            if answer == Answer::CloseMidway && unread == 0 {
                wire.get_mut().read_exact(&mut [0; 1000]).await.unwrap();
                return inputs;
            }
        }
        inputs
    }

    async fn submit(
        loaded: &[&str],
        answer: Answer,
        text: &str,
        registered: &AtomicBool,
        end_after_conversation: bool,
    ) -> (CodexSubmission, Vec<Value>) {
        let listener = Listener::new();
        let limit = Duration::from_secs(if answer == Answer::Silent { 1 } else { 10 });
        let client = submit_to_launched_codex(
            &listener.path,
            || registered.load(Ordering::Relaxed),
            LaunchedCodexInput {
                conversation: OPEN,
                text,
                message_id: "message",
                deadline: Instant::now() + limit,
                suspend_deadline: Duration::MAX,
            },
        );
        let server = serve(&listener, loaded, answer, || {
            if end_after_conversation {
                registered.store(false, Ordering::Relaxed);
            }
        });
        tokio::join!(client, server)
    }

    #[tokio::test]
    async fn the_open_conversation_receives_the_input_once() {
        let (outcome, inputs) = submit(&[OPEN], Answer::Accept, "hello", &true.into(), false).await;
        assert_eq!(outcome, CodexSubmission::Queued);
        let [input] = inputs.as_slice() else {
            panic!("{inputs:?}");
        };
        assert_eq!(input["threadId"], OPEN);
        assert_eq!(input["input"][0]["text"], "hello");
        assert_eq!(input["clientUserMessageId"], "message");
    }

    #[tokio::test]
    async fn another_or_an_ambiguous_conversation_receives_nothing() {
        for (loaded, reason) in [
            // The user ran /new, and Codex has unloaded the previous conversation.
            (&[OTHER][..], NonSubmissionReason::SessionMismatch),
            // Both stay loaded for a moment after /new.
            (&[OPEN, OTHER], NonSubmissionReason::RejectedBeforeInput),
            (&[], NonSubmissionReason::RejectedBeforeInput),
        ] {
            let (outcome, inputs) =
                submit(loaded, Answer::Accept, "hello", &true.into(), false).await;
            assert_eq!(outcome, CodexSubmission::NotSubmitted(reason), "{loaded:?}");
            assert!(inputs.is_empty(), "{loaded:?}");
        }
    }

    #[tokio::test]
    async fn a_launch_that_ends_after_connecting_receives_nothing() {
        let (outcome, inputs) = submit(&[OPEN], Answer::Accept, "hello", &true.into(), true).await;
        assert_eq!(
            outcome,
            CodexSubmission::NotSubmitted(NonSubmissionReason::AgentMissing)
        );
        assert!(inputs.is_empty());
    }

    #[tokio::test]
    async fn only_an_explicit_refusal_allows_another_attempt_after_writing() {
        // Exceed the socket buffers so the partial write is still in progress.
        let long = "x".repeat(4 << 20);
        for (answer, text, expected, arrived) in [
            (
                Answer::Refuse,
                "hello",
                CodexSubmission::NotSubmitted(NonSubmissionReason::RejectedBeforeInput),
                1,
            ),
            (Answer::Close, "hello", CodexSubmission::Uncertain, 1),
            (Answer::CloseMidway, &long, CodexSubmission::Uncertain, 0),
        ] {
            let (outcome, inputs) = submit(&[OPEN], answer, text, &true.into(), false).await;
            assert_eq!(outcome, expected);
            assert_eq!(inputs.len(), arrived);
        }
    }

    #[tokio::test]
    async fn a_server_that_does_not_answer_receives_nothing() {
        let (outcome, inputs) = submit(&[OPEN], Answer::Silent, "hello", &true.into(), false).await;
        assert_eq!(
            outcome,
            CodexSubmission::NotSubmitted(NonSubmissionReason::DeadlineExpired)
        );
        assert!(inputs.is_empty());
    }

    #[tokio::test]
    async fn local_sockets_carry_both_directions_and_end_of_file() {
        let listener = Listener::new();
        let (client, mut server) = tokio::join!(connect(&listener.path), listener.accept());
        let mut client = client.unwrap();
        // Exceed the socket buffers so both sides must wait for readiness.
        let body = vec![7; 1 << 20];
        let (reply, received) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(
                async {
                    client.write_all(&body).await.unwrap();
                    client.shutdown().await.unwrap();
                    let mut reply = Vec::new();
                    client.read_to_end(&mut reply).await.unwrap();
                    reply
                },
                async {
                    let mut received = Vec::new();
                    server.read_to_end(&mut received).await.unwrap();
                    server.write_all(b"accepted").await.unwrap();
                    server.shutdown().await.unwrap();
                    received
                }
            )
        })
        .await
        .unwrap();
        assert_eq!(reply, b"accepted");
        assert_eq!(received, body);
    }
}
