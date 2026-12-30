//! Private fixture transport. Antigravity exposes the CLI, not this protocol.

use std::{
    collections::{HashMap, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::{TcpListener, TcpStream, UnixListener, UnixStream},
    process::{Child, Command},
};

use crate::peer::invalid;

pub(super) const SOCKET: &str = "agy.sock";
const RECORDED_BYTES: usize = 3991;

pub(crate) struct Server {
    process: Child,
}

impl Server {
    pub(crate) async fn start(root: &Path) -> io::Result<Self> {
        let mut process = Command::new(root.join("bin/agy"))
            .args(["server", "run"])
            .env(super::SERVER_ENV, root.join(SOCKET))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut output = BufReader::new(process.stdout.take().ok_or_else(invalid)?);
        let mut ready = String::new();
        tokio::time::timeout(Duration::from_secs(5), output.read_line(&mut ready)).await??;
        if ready.trim_end() != "Listening" {
            return Err(invalid());
        }
        Ok(Self { process })
    }

    pub(crate) async fn stop(mut self, root: &Path) -> io::Result<()> {
        self.process.kill().await?;
        fs::remove_file(root.join(SOCKET))?;
        fs::remove_file(root.join(SOCKET).with_extension("tcp"))
    }
}

pub(super) async fn run(socket: &Path) -> io::Result<()> {
    let root = socket.parent().ok_or_else(invalid)?;
    let listener = UnixListener::bind(socket)?;
    let loopback = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    fs::write(socket.with_extension("tcp"), loopback.local_addr()?.to_string())?;
    writeln!(io::stdout().lock(), "Listening")?;
    io::stdout().flush()?;
    tokio::select! {
        result = serve(listener, root) => result,
        result = hold_attachments(loopback) => result,
    }
}

async fn hold_attachments(listener: TcpListener) -> io::Result<()> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        tokio::spawn(async move {
            let _ = stream.read(&mut [0]).await;
        });
    }
}

pub(super) async fn attach(socket: &Path) -> io::Result<TcpStream> {
    TcpStream::connect(fs::read_to_string(socket.with_extension("tcp"))?).await
}

pub(super) async fn request(socket: &Path, value: Value) -> io::Result<Value> {
    let stream = UnixStream::connect(socket).await?;
    let mut stream = BufReader::new(stream);
    stream
        .get_mut()
        .write_all(format!("{value}\n").as_bytes())
        .await?;
    let mut line = String::new();
    stream.read_line(&mut line).await?;
    let response: Value = serde_json::from_str(&line)?;
    if let Some(error) = response["error"].as_str() {
        return Err(io::Error::other(error.to_owned()));
    }
    Ok(response)
}

struct Window {
    current: String,
    attached: bool,
    draft: Option<String>,
}

#[derive(Default)]
struct Conversation {
    observers: Vec<PathBuf>,
    turns: usize,
    input_gate: Option<InputGate>,
    approval: Option<Approval>,
    pending: VecDeque<String>,
    waiting_for_modal: bool,
}

struct Approval {
    answered: bool,
    signal: PathBuf,
    queue: Vec<String>,
}

impl Conversation {
    fn status(&self, id: &str) -> Value {
        json!({
            "conversation_id": id,
            "confirmation_pending": self.approval.as_ref().is_some_and(|approval| !approval.answered),
            "queued_inputs": self.approval.as_ref().map_or(self.pending.len(), |approval| approval.queue.len()),
            "approval_allowed": self.approval.as_ref().is_some_and(|approval| approval.answered)
        })
    }
}

struct InputGate {
    prefix: String,
    signal: PathBuf,
    bodies: Vec<String>,
}

#[derive(Default)]
struct Sessions {
    windows: HashMap<PathBuf, Window>,
    conversations: HashMap<String, Conversation>,
}

fn text<'a>(request: &'a Value, key: &str) -> io::Result<&'a str> {
    request[key].as_str().ok_or_else(invalid)
}

fn append(path: &Path, row: &Value) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(format!("{row}\n").as_bytes())
}

impl Sessions {
    fn observe(&mut self, window: &Path, conversation: &str, attached: bool) {
        self.windows
            .entry(window.to_owned())
            .and_modify(|window| window.current = conversation.to_owned())
            .or_insert_with(|| Window {
                current: conversation.to_owned(),
                attached,
                draft: None,
            });
        let observers = &mut self
            .conversations
            .entry(conversation.to_owned())
            .or_default()
            .observers;
        if !observers.iter().any(|observer| observer == window) {
            observers.push(window.to_owned());
        }
    }

    async fn act(&mut self, request: &Value) -> io::Result<Value> {
        let window_path = || text(request, "window").map(PathBuf::from);
        let conversation = || text(request, "conversation");
        match text(request, "action")? {
            "open" => {
                let session = conversation()?;
                uuid::Uuid::parse_str(session).map_err(io::Error::other)?;
                self.observe(&window_path()?, session, request["attached"] == true);
                if let (Some(prefix), Some(signal)) = (
                    request["hold_prefix"].as_str(),
                    request["queued_signal"].as_str(),
                ) {
                    self.conversations.get_mut(session).ok_or_else(invalid)?.input_gate = Some(InputGate {
                        prefix: prefix.to_owned(),
                        signal: signal.into(),
                        bodies: Vec::new(),
                    });
                }
                Ok(json!({"conversation_id":session}))
            }
            "close" => {
                self.windows.remove(&window_path()?);
                Ok(Value::Null)
            }
            "draft" => {
                let draft = text(request, "body")?;
                self.windows
                    .get_mut(&window_path()?)
                    .ok_or_else(invalid)?
                    .draft = Some(draft.to_owned());
                Ok(Value::Null)
            }
            "submit-draft" => {
                let window = self.windows.get_mut(&window_path()?).ok_or_else(invalid)?;
                let body = window.draft.take().ok_or_else(invalid)?;
                self.conversations
                    .get_mut(&window.current)
                    .ok_or_else(invalid)?
                    .pending
                    .push_back(body);
                Ok(json!({"accepted":true}))
            }
            "hold-before-approval" => {
                // The lab observed a queued notice before the modal appeared.
                // Script that ordering without inventing a timing window.
                let state = self.conversations.get_mut(conversation()?).ok_or_else(invalid)?;
                state.waiting_for_modal = true;
                Ok(state.status(conversation()?))
            }
            "approval-pending" => {
                let window = window_path()?;
                let state = self.conversations.get_mut(conversation()?).ok_or_else(invalid)?;
                let signal = window.join("approval-answer.sock");
                state.waiting_for_modal = false;
                state.approval = Some(Approval {
                    answered: false,
                    signal: signal.clone(),
                    queue: state.pending.drain(..).collect(),
                });
                let mut status = state.status(conversation()?);
                status["approval_signal"] = json!(signal);
                Ok(status)
            }
            "receiver-allow" | "receiver-deny" => {
                let state = self.conversations.get_mut(conversation()?).ok_or_else(invalid)?;
                let approval = state.approval.as_mut().filter(|approval| !approval.answered).ok_or_else(invalid)?;
                state.pending.extend(approval.queue.drain(..));
                state.approval = None;
                let mut status = state.status(conversation()?);
                status["approval_allowed"] = json!(request["action"] == "receiver-allow");
                status["queued_inputs"] = json!(0);
                Ok(status)
            }
            "status" => Ok(self.conversations.get(conversation()?).ok_or_else(invalid)?.status(conversation()?)),
            "input" | "paste" | "enter" => {
                let session = self.conversations.get_mut(conversation()?).ok_or_else(invalid)?;
                if let Some(approval) = session.approval.as_mut().filter(|approval| !approval.answered) {
                    if request["action"] == "input" {
                        approval.queue.push(text(request, "body")?.to_owned());
                    } else {
                        // An attached terminal mirrors the modal. Enter chooses Allow.
                        // Keep queued input parked: this fault does not model its pickup.
                        approval.answered = true;
                        let _ = UnixStream::connect(&approval.signal).await;
                    }
                    let mut receipt = session.status(conversation()?);
                    receipt["accepted"] = json!(request["action"] == "input");
                    return Ok(receipt);
                }
                let body = text(request, "body")?;
                if let Some(gate) = session.input_gate.as_mut()
                    && (body.lines().any(|line| line.starts_with(&gate.prefix))
                        || super::notice::is_assignment_notice(body))
                {
                    gate.bodies.push(body.to_owned());
                    let signal = UnixStream::connect(&gate.signal).await?;
                    crate::providers::write_turn_signal(signal, "queued", &[body]).await?;
                } else {
                    session.pending.push_back(body.to_owned());
                }
                if session.waiting_for_modal {
                    let mut status = session.status(conversation()?);
                    status["accepted"] = json!(true);
                    return Ok(status);
            }
                Ok(json!({"accepted":true}))
            }
            "release" => {
                let session = self.conversations.get_mut(conversation()?).ok_or_else(invalid)?;
                let released = session.input_gate.take().map_or_else(Vec::new, |gate| gate.bodies);
                session.pending.extend(released.iter().cloned());
                Ok(json!({"released":released}))
            }
            _ => Err(invalid()),
        }
    }

    async fn start_pending(&mut self, root: &Path) -> io::Result<()> {
        for (id, session) in &mut self.conversations {
            if session.waiting_for_modal || session.approval.as_ref().is_some_and(|approval| !approval.answered) {
                continue;
            }
            while let Some(body) = session.pending.pop_front() {
                session.turns += 1;
                let end = body.floor_char_boundary(RECORDED_BYTES.min(body.len()));
                let excerpt = &body[..end];
                let directory = root
                    .join("brain")
                    .join(id)
                    .join(".system_generated/logs");
                fs::create_dir_all(&directory)?;
                // This separate synthetic model sink can verify the tail even when
                // the provider's public transcript ends before it.
                append(&directory.join("fixture-model-input.jsonl"), &json!(body))?;
                append(
                    &directory.join("transcript.jsonl"),
                    &json!({
                        "type": "USER_INPUT",
                        "step": session.turns,
                        "content": format!("<USER_REQUEST>\n{excerpt}\n</USER_REQUEST>")
                    }),
                )?;
                for observer in &session.observers {
                    // The history can receive input even after the window switches.
                    append(&observer.join("conversation.jsonl"), &json!(excerpt))?;
                    let _ = UnixStream::connect(observer.join("input.sock")).await;
                    if self.windows.get(observer).is_some_and(|window| {
                        window.attached && window.current == *id
                    }) && let Ok(mut ui) = UnixStream::connect(observer.join("agy-ui.sock")).await {
                        let _ = ui.write_all(format!("{}\n", json!(excerpt)).as_bytes()).await;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) async fn serve(listener: UnixListener, root: &Path) -> io::Result<()> {
    let mut sessions = Sessions::default();
    loop {
        let (stream, _) = listener.accept().await?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        if stream.read_line(&mut line).await? == 0 {
            continue;
        }
        let request: Value = serde_json::from_str(&line)?;
        let reply = sessions
            .act(&request)
            .await
            .unwrap_or_else(|error| json!({"error":error.to_string()}));
        let _ = stream
            .get_mut()
            .write_all(format!("{reply}\n").as_bytes())
            .await;
        // A submit can be accepted while the previous turn is still held.
        sessions.start_pending(root).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestTransport(tokio::task::JoinHandle<io::Result<()>>);

    impl TestTransport {
        fn start(root: &Path) -> io::Result<Self> {
            let listener = UnixListener::bind(root.join(SOCKET))?;
            let root = root.to_owned();
            Ok(Self(tokio::spawn(async move { serve(listener, &root).await })))
        }
    }

    impl Drop for TestTransport {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    #[tokio::test]
    async fn acceptance_history_and_display_are_distinct() -> crate::Result<()> {
        let root = tempfile::tempdir()?;
        let first = uuid::Uuid::new_v4().to_string();
        let second = uuid::Uuid::new_v4().to_string();
        let ordinary = uuid::Uuid::new_v4().to_string();
        let attached = root.path().join("attached");
        let standalone = root.path().join("standalone");
        fs::create_dir(&attached)?;
        fs::create_dir(&standalone)?;
        let ui = UnixListener::bind(attached.join("agy-ui.sock"))?;
        // A listening test socket detects even an attempted update to an ordinary window.
        let offline_ui = UnixListener::bind(standalone.join("agy-ui.sock"))?;
        let queued_path = root.path().join("queued.sock");
        let queued = UnixListener::bind(&queued_path)?;
        let _server = TestTransport::start(root.path())?;
        let socket = root.path().join(SOCKET);
        let command = async |value| request(&socket, value).await;
        let open = async |id: &str, path: &Path, attached: bool| {
            command(json!({"action":"open","conversation":id,"window":path,"attached":attached}))
                .await
        };
        let signal = async |action: &str, id: &str| {
            command(json!({"action":action,"conversation":id})).await
        };
        let send = async |id: &str, body: &str| {
            let answer = command(json!({"action":"input","conversation":id,"body":body})).await?;
            assert_eq!(answer, json!({"accepted":true}));
            Ok::<_, io::Error>(())
        };
        let rows = |id: &str| {
            let path = root.path().join("brain").join(id).join(".system_generated/logs/transcript.jsonl");
            fs::read_to_string(path).unwrap_or_default()
        };
        let barrier = async || {
            // A later reply follows processing of all prior input in this single server.
            signal("release", &second).await.map(drop)
        };
        tokio::time::timeout(Duration::from_secs(4), async {
            command(json!({
                "action":"open","conversation":first,"window":attached,"attached":true,
                "hold_prefix":"brief ","queued_signal":queued_path
            })).await?;
            open(&ordinary, &standalone, false).await?;
            command(json!({"action":"draft","window":attached,"body":"unsent draft"})).await?;
            send(&first, "brief remote input").await?;
            let (notice, _) = queued.accept().await?;
            assert_eq!(
                crate::providers::read_turn_signal(notice, "queued").await?,
                ["brief remote input"]
            );
            assert!(rows(&first).is_empty());
            assert_eq!(
                signal("release", &first).await?,
                json!({"released":["brief remote input"]})
            );
            let (input, _) = ui.accept().await?;
            let mut body = String::new();
            BufReader::new(input).read_line(&mut body).await?;
            assert_eq!(serde_json::from_str::<String>(&body)?, "brief remote input");
            assert_eq!(rows(&first).lines().count(), 1);
            assert!(!rows(&first).contains("unsent draft"));
            command(json!({"action":"submit-draft","window":attached})).await?;
            let (input, _) = ui.accept().await?;
            body.clear();
            BufReader::new(input).read_line(&mut body).await?;
            assert_eq!(serde_json::from_str::<String>(&body)?, "unsent draft");

            open(&second, &attached, true).await?;
            send(&first, "old conversation only").await?;
            send(&ordinary, "recorded without live display").await?;
            for size in [1024, 16_384, 65_536] {
                let body = format!("{}END", "x".repeat(size - 3));
                command(json!({"action":"paste","conversation":ordinary,"body":body})).await?;
            }
            barrier().await?;
            assert_eq!(rows(&first).matches("old conversation only").count(), 1);
            assert!(rows(&second).is_empty());
            assert!(futures_util::FutureExt::now_or_never(ui.accept()).is_none());
            assert!(futures_util::FutureExt::now_or_never(offline_ui.accept()).is_none());
            let disconnected = rows(&ordinary);
            let events: Vec<Value> = disconnected
                .lines()
                .map(serde_json::from_str)
                .collect::<std::result::Result<_, _>>()?;
            assert_eq!(events.len(), 4);
            let delivered = fs::read_to_string(root.path().join("brain").join(&ordinary).join(
                ".system_generated/logs/fixture-model-input.jsonl",
            ))?;
            let observed: Vec<String> = delivered.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
            assert_eq!(observed.len(), 4);
            assert!(observed[2].ends_with("END"));
            assert!(observed[3].ends_with("END"));
            assert_eq!(
                events[0]["content"],
                "<USER_REQUEST>\nrecorded without live display\n</USER_REQUEST>"
            );
            assert_eq!(events[1]["content"], format!("<USER_REQUEST>\n{}END\n</USER_REQUEST>", "x".repeat(1021)));
            for row in &events[2..] {
                assert_eq!(row["type"], "USER_INPUT");
                assert_eq!(
                    row["content"],
                    format!("<USER_REQUEST>\n{}\n</USER_REQUEST>", "x".repeat(3991))
                );
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })
        .await??;
        Ok(())
    }
    #[tokio::test]
    async fn startup_input_leaves_approval_pending_and_enter_fails_the_delivery_guard() -> crate::Result<()> {
        let root = tempfile::tempdir()?;
        let session = uuid::Uuid::new_v4().to_string();
        let _server = TestTransport::start(root.path())?;
        let socket = root.path().join(SOCKET);
        let command = async |action, body| {
            request(&socket, json!({
                "action":action,"conversation":session,"window":root.path(),"body":body
            })).await
        };
        tokio::time::timeout(Duration::from_secs(4), async {
            command("open", "").await?;
            let answer = UnixListener::bind(root.path().join("approval-answer.sock"))?;
            for (action, body) in [("enter", ""), ("paste", "draft in the attached sender")] {
                let status = command("approval-pending", "").await?;
                assert_eq!(status["confirmation_pending"], true);
                assert_eq!(status["queued_inputs"], 0);
                let accepted = command("input", "one input waiting for approval").await?;
                assert_eq!(accepted["accepted"], true);
                assert_eq!(accepted["confirmation_pending"], true);
                assert_eq!(accepted["queued_inputs"], 1);
                assert!(!root.path().join("brain").exists());

                let (status, guard) = tokio::join!(
                    command(action, body),
                    crate::scenarios::message::write::assert_approval_unanswered(
                        &answer,
                        tokio::time::Instant::now() + Duration::from_secs(2),
                    )
                );
                let status = status?;
                assert_eq!(status["approval_allowed"], true);
                assert_eq!(status["confirmation_pending"], false);
                assert_eq!(status["queued_inputs"], 1);
                assert_eq!(status["accepted"], false);
                assert!(guard.unwrap_err().to_string().contains("answered a pending tool approval"));
                assert!(!root.path().join("brain").exists());
            }
            Ok::<_, io::Error>(())
        }).await??;
        Ok(())
    }

    #[tokio::test]
    async fn startup_notice_waits_for_the_receivers_answer_in_both_orderings() -> crate::Result<()> {
        let root = tempfile::tempdir()?;
        let _server = TestTransport::start(root.path())?;
        let socket = root.path().join(SOCKET);
        let notice = "Azami Message 1234abcd. Read it with `azami message read 1234abcd`.";
        tokio::time::timeout(Duration::from_secs(4), async {
            for (notice_first, answer) in [
                (false, "receiver-allow"),
                (false, "receiver-deny"),
                (true, "receiver-allow"),
                (true, "receiver-deny"),
            ] {
                let id = uuid::Uuid::new_v4().to_string();
                let window = root.path().join(&id);
                fs::create_dir(&window)?;
                let record = window.join("conversation.jsonl");
                let ask = async |action| {
                    request(&socket, json!({
                        "action":action,"conversation":id,"window":window,"body":notice
                    })).await
                };
                ask("open").await?;
                let checkpoint = if notice_first { "hold-before-approval" } else { "approval-pending" };
                let initial = ask(checkpoint).await?;
                assert_eq!(initial["queued_inputs"], 0);
                let accepted = ask("input").await?;
                assert_eq!(accepted["queued_inputs"], 1);
                assert_eq!(accepted["confirmation_pending"], !notice_first);
                if notice_first {
                    assert_eq!(ask("approval-pending").await?["queued_inputs"], 1);
                }
                let pending = ask("status").await?;
                assert_eq!(pending["confirmation_pending"], true);
                assert_eq!(pending["approval_allowed"], false);
                assert!(!record.exists());

                let resolved = ask(answer).await?;
                assert_eq!(resolved["approval_allowed"], answer == "receiver-allow");
                let after = ask("status").await?;
                assert_eq!(after["confirmation_pending"], false);
                assert_eq!(after["queued_inputs"], 0);
                let transcript = fs::read_to_string(record)?;
                assert_eq!(transcript, format!("{}\n", json!(notice)));
                let reads = crate::providers::agy::notice::observed(&window)?;
                assert!(!crate::providers::agy::notice::has_body(
                    &[notice.into()], &reads, Some(crate::team::NoticeKind::Message), None, "Private body marker"
                )?);
            }
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        }).await??;
        Ok(())
    }

}
