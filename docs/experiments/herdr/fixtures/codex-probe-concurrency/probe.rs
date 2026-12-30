use super::{NativeSocket, codex_loaded_conversation};
use azami_plugin::worker::NativeSessionIdentity;
use futures_util::{SinkExt, StreamExt, stream::FuturesUnordered};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::time::{Instant, sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;

const ROOT: &str = "a0000000-0000-0000-0000-000000000000";

struct Scenario {
    name: &'static str,
    children: usize,
    missing: bool,
    notifications: usize,
    default_page_size: usize,
    child_source: &'static str,
}

struct Trace {
    requests: Vec<(usize, String)>,
    replies: usize,
    notifications: usize,
}

async fn measure(
    scenario: &Scenario,
    delay: Duration,
    cap: Duration,
    total_requests: &AtomicUsize,
) -> (u128, &'static str, Trace) {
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
            target: azami_plugin::TargetId("pane".into()),
            binding: azami_plugin::SessionId(ROOT.into()),
            id: ROOT.into(),
            agent_label: "codex".into(),
        },
    };
    let mut ids = vec![ROOT.to_owned()];
    for n in 1..=scenario.children {
        ids.push(format!("a0000000-0000-0000-0000-{n:012x}"));
    }
    let started = Instant::now();
    let mut trace = Trace {
        requests: vec![],
        replies: 0,
        notifications: 0,
    };
    let client = timeout(cap, codex_loaded_conversation(&endpoint, None, None));
    let server = async {
        let (stream, _) = listener.accept().await.unwrap();
        let wire = tokio_tungstenite::accept_async(stream).await.unwrap();
        let (mut writer, mut reader) = wire.split();
        let mut pending = FuturesUnordered::new();
        let mut completed_wave = 0;
        let mut gone = false;
        loop {
            tokio::select! {
                frame = reader.next() => {
                    let Some(Ok(Message::Text(text))) = frame else { break };
                    let request: Value = serde_json::from_str(&text).unwrap();
                    let method = request["method"].as_str().unwrap();
                    let params = &request["params"];
                    if method == "initialized" { continue; }
                    total_requests.fetch_add(1, Ordering::Relaxed);
                    let mut notifications = 0;
                    let response = match method {
                        "initialize" => json!({"result": {}}),
                        "thread/loaded/list" => {
                            let visible = if gone { &ids[..1] } else { &ids[..] };
                            let offset = params["cursor"].as_str().map_or(0, |v| v.parse::<usize>().unwrap());
                            let limit = params["limit"].as_u64().map_or(scenario.default_page_size, |v| v as usize);
                            let end = (offset + limit).min(visible.len());
                            let next = (end < visible.len()).then(|| end.to_string());
                            notifications = scenario.notifications;
                            json!({"result": {"data": &visible[offset..end], "nextCursor": next}})
                        }
                        "thread/read" => {
                            let id = params["threadId"].as_str().unwrap();
                            assert!(ids.iter().any(|candidate| candidate == id));
                            if id != ROOT && scenario.missing {
                                gone = true;
                                json!({"error": {"code": -32600, "message": "thread not loaded"}})
                            } else {
                                let mut thread = json!({"id": id});
                                if id != ROOT {
                                    thread["parentThreadId"] = json!(ROOT);
                                    thread["source"] = json!({"subAgent": {}});
                                    thread["threadSource"] = json!(scenario.child_source);
                                }
                                json!({"result": {"thread": thread}})
                            }
                        }
                        _ => panic!("unexpected request {method}"),
                    };
                    let mut response = response;
                    response["id"] = request["id"].clone();
                    let wave = completed_wave + 1;
                    trace.requests.push((wave, method.to_owned()));
                    let due = Instant::now() + delay;
                    pending.push(async move {
                        sleep_until(due).await;
                        (wave, notifications, response)
                    });
                }
                Some((wave, notifications, response)) = pending.next(), if !pending.is_empty() => {
                    for _ in 0..notifications {
                        if writer.send(Message::Text(r#"{"method":"turn/started"}"#.into())).await.is_err() {
                            return;
                        }
                        trace.notifications += 1;
                    }
                    if writer.send(Message::Text(response.to_string().into())).await.is_err() {
                        return;
                    }
                    trace.replies += 1;
                    completed_wave = completed_wave.max(wave);
                }
            }
        }
    };
    let board = async {
        server.await;
        std::future::pending::<()>().await;
    };
    let result = tokio::select! {
        result = client => result,
        _ = board => unreachable!(),
    };
    let verdict = match result {
        Ok(Some(id)) => {
            assert_eq!(id, ROOT);
            "accepted"
        }
        Ok(None) => "rejected",
        Err(_) => "timeout",
    };
    (started.elapsed().as_micros(), verdict, trace)
}
#[tokio::test]
async fn sweep_codex_probe_concurrency() {
    let concurrency = std::env::var("AZAMI_PROBE_CONCURRENCY")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let delay = std::env::var("AZAMI_PROBE_DELAY")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let scenario = Scenario {
        name: "one root",
        children: 0,
        missing: false,
        notifications: 0,
        default_page_size: 100,
        child_source: "sub_agent",
    };
    let total_requests = AtomicUsize::new(0);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(2);
    let probes = futures_util::stream::iter((0..16).map(|_| {
        measure(
            &scenario,
            Duration::from_millis(delay),
            Duration::from_millis(150),
            &total_requests,
        )
    }))
    .buffered(concurrency);
    tokio::pin!(probes);
    let mut accepted = 0;
    let mut completed = 0;
    while let Ok(Some((_, verdict, _))) = tokio::time::timeout_at(deadline, probes.next()).await {
        if Instant::now() > deadline {
            break;
        }
        completed += 1;
        accepted += usize::from(verdict == "accepted");
    }
    println!(
        "SWEEP,{concurrency},{delay},{},{accepted},{completed},{}",
        started.elapsed().as_micros(),
        total_requests.load(Ordering::Relaxed),
    );
}
