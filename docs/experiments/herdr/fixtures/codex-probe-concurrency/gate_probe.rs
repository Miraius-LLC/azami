use super::{NativeSocket, codex_loaded_conversation};
use azami_plugin::worker::NativeSessionIdentity;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    cell::RefCell, collections::BTreeMap, os::unix::fs::PermissionsExt, rc::Rc, time::Duration,
};
use tokio::time::{Instant, sleep_until, timeout_at};
use tokio_tungstenite::tungstenite::Message;

const ROOT: &str = "a0000000-0000-0000-0000-000000000000";

#[derive(Default)]
struct Stats {
    sent: BTreeMap<(usize, u64), (&'static str, Instant)>,
    requests: [usize; 16],
    received: Vec<(usize, &'static str, u128)>,
}

tokio::task_local! {
    static TRACE: (usize, Rc<RefCell<Stats>>);
}

pub(super) fn trace_request(line: &str) {
    let at = Instant::now();
    let _ = TRACE.try_with(|(pane, trace)| {
        let frame: Value = serde_json::from_str(line).unwrap();
        let Some(id) = frame["id"].as_u64() else {
            return;
        };
        let method = match frame["method"].as_str().unwrap() {
            "initialize" => "initialize",
            "thread/loaded/list" => "list",
            "thread/read" => "read",
            method => panic!("unexpected method {method}"),
        };
        let mut trace = trace.borrow_mut();
        trace.requests[*pane] += 1;
        assert!(trace.sent.insert((*pane, id), (method, at)).is_none());
    });
}

pub(super) fn trace_reply(frame: &Value) {
    let at = Instant::now();
    let _ = TRACE.try_with(|(pane, trace)| {
        let mut trace = trace.borrow_mut();
        let id = frame["id"].as_u64().unwrap();
        let (method, sent) = trace.sent.remove(&(*pane, id)).unwrap();
        trace
            .received
            .push((*pane, method, at.duration_since(sent).as_micros()));
    });
}

async fn measure(pane: usize, scenario: u64, deadline: Instant, trace: Rc<RefCell<Stats>>) -> bool {
    let cap = deadline.min(Instant::now() + Duration::from_millis(150));
    if Instant::now() >= cap {
        return false;
    }
    let directory = tempfile::tempdir_in("/tmp").unwrap();
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = directory.path().join("app.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let process_id = std::process::id();
    let uid = rustix::process::geteuid().as_raw();
    let endpoint = NativeSocket {
        path,
        process_id,
        process_generation: azami_plugin::claude_process::process_stamp(process_id, uid)
            .unwrap()
            .0,
        #[cfg(target_os = "macos")]
        identity: NativeSessionIdentity {
            target: azami_plugin::TargetId(format!("p{pane:02}")),
            binding: azami_plugin::SessionId(ROOT.into()),
            id: ROOT.into(),
            agent_label: "codex".into(),
        },
    };
    let client = TRACE.scope(
        (pane, trace),
        timeout_at(cap, codex_loaded_conversation(&endpoint, None, None)),
    );
    let server = async {
        let (stream, _) = listener.accept().await.unwrap();
        let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
        while let Some(Ok(Message::Text(text))) = wire.next().await {
            let request: Value = serde_json::from_str(&text).unwrap();
            let received = Instant::now();
            let method = request["method"].as_str().unwrap();
            let result = match method {
                "initialize" => json!({}),
                "initialized" => continue,
                "thread/loaded/list" => json!({"data": [ROOT], "nextCursor": null}),
                "thread/read" => {
                    assert_eq!(request["params"]["threadId"], ROOT);
                    json!({"thread": {"id": ROOT}})
                }
                _ => panic!("unexpected App Server method {method}"),
            };
            let delay_ms = if scenario == 200 {
                if pane < 14 && method == "thread/read" {
                    200
                } else {
                    5
                }
            } else {
                scenario
            };
            sleep_until(received + Duration::from_millis(delay_ms)).await;
            if wire
                .send(Message::Text(
                    json!({"id": request["id"], "result": result})
                        .to_string()
                        .into(),
                ))
                .await
                .is_err()
            {
                break;
            }
        }
        std::future::pending::<()>().await;
    };
    tokio::select! {
        result = client => result.ok().flatten().as_deref() == Some(ROOT),
        _ = server => unreachable!(),
    }
}

#[tokio::test]
async fn sweep_codex_adoption_gate() {
    let concurrency: usize = std::env::var("AZAMI_PROBE_CONCURRENCY")
        .unwrap()
        .parse()
        .unwrap();
    let scenario: u64 = std::env::var("AZAMI_PROBE_DELAY").unwrap().parse().unwrap();
    let trace = Rc::new(RefCell::new(Stats::default()));
    let start = Instant::now();
    let deadline = start + Duration::from_secs(2);
    let probes = futures_util::stream::iter(
        (0..16).map(|pane| measure(pane, scenario, deadline, trace.clone())),
    )
    .buffered(concurrency);
    tokio::pin!(probes);
    let (mut ready, mut complete) = (0, 0);
    while let Ok(Some(accepted)) = timeout_at(deadline, probes.next()).await {
        if Instant::now() > deadline {
            break;
        }
        ready += usize::from(accepted);
        complete += 1;
    }
    let elapsed = start.elapsed().as_micros();
    let trace = trace.borrow();
    let sent = trace.requests.iter().sum::<usize>();
    let attempted = trace.requests.iter().filter(|&&count| count > 0).count();
    let requests = trace
        .requests
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join("|");
    let replies = trace
        .received
        .iter()
        .map(|(pane, method, us)| format!("{pane}:{method}:{us}"))
        .collect::<Vec<_>>()
        .join("|");
    println!(
        "SWEEP,{concurrency},{scenario},{elapsed},{ready},{complete},{sent},{attempted},{requests},{replies}"
    );
}
