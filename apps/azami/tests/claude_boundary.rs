#![cfg(all(
    feature = "bundled-herdr",
    any(target_os = "linux", target_os = "macos")
))]

use std::{path::PathBuf, sync::Arc, time::Duration};

use azami_config::{Environment, Invocation, ResolveInputs};
use azami_plugin::{ObservationChange, TargetId, WorkerHost, worker::ReceiptSessionMatch};
use azami_plugin_herdr::HerdrWorkerProvider;
use azami_worker::claude::{ClaudeHost, ConversationBinding};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::{UnixListener, UnixStream},
    time::timeout,
};

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

struct Fixture {
    _directory: tempfile::TempDir,
    socket: PathBuf,
    listener: UnixListener,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let socket = directory.path().join("terminal.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        Self {
            _directory: directory,
            socket,
            listener,
        }
    }

    async fn request(&self, method: &str, result: Value) -> UnixStream {
        let (stream, _) = self.listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(request["method"], method);
        assert!(request["id"].is_string());
        let reply = json!({"id": request["id"], "result": result});
        let mut stream = stream.into_inner();
        stream
            .write_all(format!("{reply}\n").as_bytes())
            .await
            .unwrap();
        stream
    }

    async fn snapshot(&self, panes: Vec<Value>) {
        self.request(
            "session.snapshot",
            json!({"type": "session_snapshot", "snapshot": {"panes": panes}}),
        )
        .await;
    }
}

fn claude_pane(pane: &str, session: &str) -> Value {
    json!({
        "pane_id": pane,
        "agent_session": {"agent": "claude", "source": "herdr:claude", "kind": "id", "value": session},
    })
}

#[tokio::test]
async fn worker_start_with_raw_herdr_observations_never_publishes_unverified_claude() {
    let fixture = Fixture::new();
    let provider = HerdrWorkerProvider::new(fixture.socket.clone());
    let settings = azami_config::resolve(
        ResolveInputs::default(),
        &Environment::default(),
        &Invocation::default(),
    )
    .unwrap();
    let target = TargetId("pane".into());

    timeout(Duration::from_secs(3), async {
        let (active, mut subscription) = tokio::join!(
            azami_worker::start_host(Some(&provider), &settings),
            async {
                let subscription = fixture
                    .request("events.subscribe", json!({"type": "subscription_started"}))
                    .await;
                // Without a Worker qualifier the provider must withhold raw
                // Claude identities without waiting for a foreground reply.
                fixture.snapshot(vec![claude_pane("pane", "raw")]).await;
                subscription
            }
        );
        let mut observations = active.unwrap().unwrap().observations;
        assert!(observations.current_pane(&target).unwrap().session.is_none());
        subscription
            .write_all(b"{\"event\":\"pane_updated\",\"data\":{}}\n")
            .await
            .unwrap();
        let (change, ()) = tokio::join!(
            observations.next_change(),
            async {
                let mut updated = claude_pane("pane", "raw-replacement");
                updated["label"] = json!("Updated pane");
                fixture.snapshot(vec![updated]).await;
            }
        );
        assert!(matches!(change.unwrap(), ObservationChange::PaneUpdated(pane) if pane.session.is_none()));
        assert!(observations.current_pane(&target).unwrap().session.is_none());
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn late_receipt_matches_exactly_one_raw_session_without_a_foreground_query() {
    let fixture = Fixture::new();
    let terminal = HerdrWorkerProvider::new(fixture.socket.clone())
        .host(None)
        .unwrap();
    let host = ClaudeHost::with_terminal(
        Arc::new(terminal),
        ConversationBinding {
            encode: azami_plugin_herdr::claude_binding,
            decode: azami_plugin_herdr::parse_claude_binding,
        },
    );

    for (other_session, expected) in [
        ("blocked", ReceiptSessionMatch::Match),
        ("received", ReceiptSessionMatch::Mismatch),
    ] {
        let (matched, ()) = timeout(HANG_GUARD, async {
            tokio::join!(
                host.receipt_session_match("received", None),
                fixture.snapshot(vec![
                    claude_pane("blocked-peer", other_session),
                    claude_pane("recipient", "received"),
                ])
            )
        })
        .await
        .expect("receipt matching must finish without a reply from the foreground endpoint");
        assert_eq!(matched, Ok(expected));
    }
}
