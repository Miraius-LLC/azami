use std::{
    path::Path,
    time::{Duration, Instant},
};

use azami_plugin::unix_process::{process_stamp, worker_effective_uid};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixStream,
    time::timeout,
};

use super::connect_and_write;

fn encode(method: &str, params: &Value) -> Vec<u8> {
    let mut bytes =
        serde_json::to_vec(&json!({"id": "probe", "method": method, "params": params})).unwrap();
    bytes.push(b'\n');
    bytes
}

async fn query(path: &Path, mode: &str, method: &str, params: &Value) -> (u128, Value) {
    let start = Instant::now();
    let stamp_peer = |stream: &UnixStream| {
        if method == "pane.process_info" {
            let peer = stream.peer_cred().unwrap();
            let uid = worker_effective_uid().unwrap();
            assert_eq!(peer.uid(), uid);
            let pid = u32::try_from(peer.pid().unwrap()).unwrap();
            Some((pid, uid, process_stamp(pid, uid).unwrap().0))
        } else {
            None
        }
    };
    let frame = timeout(Duration::from_secs(3), async {
        let (stream, peer) = if matches!(mode, "before" | "gap-control" | "paused-before") {
            let mut stream = UnixStream::connect(path).await.unwrap();
            let peer = stamp_peer(&stream);
            if matches!(mode, "gap-control" | "paused-before") {
                std::thread::sleep(Duration::from_micros(50));
            }
            stream.write_all(&encode(method, params)).await.unwrap();
            (stream, peer)
        } else {
            let stream = connect_and_write(path, &encode(method, params), None)
                .await
                .unwrap();
            if mode == "paused-after" {
                std::thread::sleep(Duration::from_micros(50));
            }
            let peer = stamp_peer(&stream);
            (stream, peer)
        };
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).await.unwrap();
        if let Some((pid, uid, start)) = peer {
            assert_eq!(process_stamp(pid, uid).unwrap().0, start);
        }
        serde_json::from_str::<Value>(&line).unwrap()
    })
    .await
    .unwrap();
    let ns = start.elapsed().as_nanos();
    assert_eq!(frame["id"], "probe");
    assert!(frame.get("error").is_none());
    assert!(frame["result"]["type"].is_string());
    (ns, frame["result"].clone())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
#[ignore = "requires a real Herdr 0.9.5 socket and reads from it"]
async fn first_request_write_crossover() {
    let endpoint = std::env::var_os("AZAMI_HERDR_FIRST_WRITE_SOCKET").unwrap();
    let path = Path::new(&endpoint);
    if std::env::var_os("AZAMI_HERDR_FIRST_WRITE_PAUSED").is_some() {
        for pair in 1..=100 {
            let order = if pair % 2 == 0 {
                ["paused-before", "paused-after"]
            } else {
                ["paused-after", "paused-before"]
            };
            for (position, mode) in order.into_iter().enumerate() {
                let (ns, reply) = query(path, mode, "session.snapshot", &json!({})).await;
                assert_eq!(reply["type"], "session_snapshot");
                println!(
                    "FIRST_WRITE\tsession.snapshot\tPAUSED\t{pair}\t{}\t{mode}\t{ns}",
                    position + 1
                );
            }
        }
        return;
    }
    let (_, snapshot) = query(path, "before", "session.snapshot", &json!({})).await;
    let pane = snapshot["snapshot"]["panes"][0]["pane_id"]
        .as_str()
        .unwrap();
    let methods = [
        ("session.snapshot", "session_snapshot", json!({})),
        ("pane.get", "pane_info", json!({"pane_id": pane})),
        (
            "pane.process_info",
            "pane_process_info",
            json!({"pane_id": pane}),
        ),
    ];
    for (method, kind, params) in methods {
        for mode in ["before", "after"] {
            let (_, reply) = query(path, mode, method, &params).await;
            assert_eq!(reply["type"], kind);
        }
        for pair in 1..=105 {
            let (cohort, order) = if pair <= 5 {
                ("AA", ["before", "before"])
            } else if pair % 2 == 0 {
                ("AB", ["before", "after"])
            } else {
                ("AB", ["after", "before"])
            };
            for (position, mode) in order.into_iter().enumerate() {
                let (ns, reply) = query(path, mode, method, &params).await;
                assert_eq!(reply["type"], kind);
                if method == "pane.get" {
                    assert_eq!(reply["pane"]["pane_id"], pane);
                }
                if method == "pane.process_info" {
                    assert_eq!(reply["process_info"]["pane_id"], pane);
                }
                println!(
                    "FIRST_WRITE\t{method}\t{cohort}\t{pair}\t{}\t{mode}\t{ns}",
                    position + 1
                );
            }
        }
    }
    for pair in 1..=20 {
        let (ns, reply) = query(path, "gap-control", "session.snapshot", &json!({})).await;
        assert_eq!(reply["type"], "session_snapshot");
        println!("FIRST_WRITE\tsession.snapshot\tGAP\t{pair}\t1\tgap-control\t{ns}");
    }
}
