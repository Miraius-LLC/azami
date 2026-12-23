#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixListener,
    process::Command,
    time::timeout,
};

#[tokio::test]
async fn owned_stdio_registers_before_worker_approval_and_relays_only_typed_requests() {
    let path = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
    let socket = path.path().join("owned.sock");
    let worker = UnixListener::bind(&socket).unwrap();
    let reference = [49_u8; 32];
    let mut adapter = Command::new(env!("CARGO_BIN_EXE_azami"))
        .arg("--azami-owned-mcp")
        .env_clear()
        .env("AZAMI_OWNED_MCP_ENDPOINT", socket)
        .env("AZAMI_OWNED_MCP_REFERENCE", hex::encode(reference))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = adapter.stdin.take().unwrap();
    let mut output = BufReader::new(adapter.stdout.take().unwrap());

    timeout(Duration::from_secs(10), async {
        let (mut pipe, _) = worker.accept().await.unwrap();
        let len = pipe.read_u16().await.unwrap() as usize;
        let mut hello = vec![0; len];
        pipe.read_exact(&mut hello).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&hello).unwrap(),
            json!({"kind":"tool","key":reference}),
        );

        for line in [
            br#"{"jsonrpc":"2.0","method":"initialize","id":1}"#.as_slice(),
            br#"{"jsonrpc":"2.0","method":"tools/list","id":2}"#.as_slice(),
        ] {
            input.write_all(line).await.unwrap();
            input.write_all(b"\n").await.unwrap();
            let mut response = String::new();
            output.read_line(&mut response).await.unwrap();
            let response: Value = serde_json::from_str(&response).unwrap();
            assert!(response.get("result").is_some(), "{response}");
        }
        input.write_all(
            b"{\"jsonrpc\":\"2.0\",\"method\":\"tools/call\",\"id\":3,\"params\":{\"name\":\"task_result\",\"arguments\":{\"task_id\":\"task:fixture\",\"body\":\"done\"}}}\n",
        ).await.unwrap();
        assert!(pipe.try_read(&mut [0]).is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock));
        pipe.write_u8(1).await.unwrap();
        let len = pipe.read_u32().await.unwrap() as usize;
        let mut request = vec![0; len];
        pipe.read_exact(&mut request).await.unwrap();
        let request: Value = serde_json::from_slice(&request).unwrap();
        assert_eq!(request, json!({"operation":"task_result","task_id":"task:fixture","body":"done"}));
        let written = serde_json::to_vec(&Ok::<_, ()>(json!({"report_id":"report:fixture"}))).unwrap();
        pipe.write_u32(written.len().try_into().unwrap()).await.unwrap();
        pipe.write_all(&written).await.unwrap();
        let mut response = String::new();
        output.read_line(&mut response).await.unwrap();
        let response: Value = serde_json::from_str(&response).unwrap();
        let reply: Value = serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(reply, json!({"report_id":"report:fixture"}));

        drop(pipe);
        input.write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"tools/call\",\"id\":4,\"params\":{\"name\":\"task_list\",\"arguments\":{}}}\n").await.unwrap();
        let mut unavailable = String::new();
        output.read_line(&mut unavailable).await.unwrap();
        let unavailable: Value = serde_json::from_str(&unavailable).unwrap();
        assert_eq!(unavailable["id"], 4);
        assert_eq!(unavailable["result"]["isError"], true);
        drop(input);
        assert_eq!(output.read_line(&mut String::new()).await.unwrap(), 0);
        let mut stderr = adapter.stderr.take().unwrap();
        assert!(adapter.wait().await.unwrap().success());
        let mut diagnostics = Vec::new();
        stderr.read_to_end(&mut diagnostics).await.unwrap();
        assert!(diagnostics.is_empty());
    }).await.unwrap();
}
