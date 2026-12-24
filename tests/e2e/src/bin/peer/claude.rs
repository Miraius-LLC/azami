use std::{env, io, process::Stdio};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader},
    net::UnixListener,
    process::Command,
};

use super::{cli_control, discards_input, invalid, record_input, variable};

#[path = "../../../../support/claude_peer.rs"]
mod registration;

pub(super) async fn serve() -> io::Result<()> {
    let session = env::var("CLAUDE_CODE_SESSION_ID").map_err(io::Error::other)?;
    let socket = variable("AZAMI_E2E_CLAUDE_SOCKET")?;
    let listener = registration::listen(&socket)?;
    registration::register(&variable("HOME")?.join(".claude"), &socket, &session)?;
    tokio::select! {
        result = cli_control() => result,
        result = receive(&listener, &session) => result,
    }
}

async fn receive(listener: &UnixListener, session: &str) -> io::Result<()> {
    loop {
        let (socket, _) = listener.accept().await?;
        let mut line = String::new();
        if BufReader::new(socket).read_line(&mut line).await? == 0 {
            continue;
        }
        let input: Value = serde_json::from_str(&line)?;
        if input["session_id"] != session {
            return Err(invalid());
        }
        if discards_input() {
            continue;
        }
        let body = input["message"]["content"].as_str().ok_or_else(invalid)?;
        record_input(body).await?;
        let mut hook = Command::new(variable("AZAMI_E2E_BINARY")?)
            .arg("hook-receipt")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        hook.stdin
            .take()
            .ok_or_else(invalid)?
            .write_all(
                json!({"hook_event_name":"UserPromptSubmit","session_id":session,"prompt":body})
                    .to_string()
                    .as_bytes(),
            )
            .await?;
        if !hook.wait().await?.success() {
            return Err(io::Error::other("Claude receipt hook failed"));
        }
    }
}
