//! JSON-line framing and conversation startup for a Codex App Server.

use std::{io, time::Duration};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt},
    time::timeout,
};

const SHUTDOWN: Duration = Duration::from_secs(2);
const MAX_FRAME: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[cfg(windows)]
    #[error("The Codex foreground client requires a terminal.")]
    Terminal,
    #[error("Could not start Codex App Server. Check that codex is installed and on PATH.")]
    Launch(#[source] io::Error),
    #[error("Could not open a new Codex thread before the startup deadline.")]
    Startup,
    #[error("The Codex App Server connection ended or returned an unsupported response.")]
    Connection,
    #[cfg(windows)]
    #[error("Could not verify the Codex conversation and its tools with the Worker.")]
    OwnedWorker,
    #[error("Could not read or write the terminal.")]
    Console(#[source] io::Error),
}

pub(super) struct Connection<I, O> {
    pub(super) input: I,
    pub(super) output: O,
    pub(super) frame: Vec<u8>,
    pub(super) next_id: u64,
}

impl<I: AsyncWrite + Unpin, O: AsyncBufRead + Unpin> Connection<I, O> {
    pub(super) async fn send(&mut self, value: Value) -> Result<(), Error> {
        let bytes = encode_frame(&value)?;
        timeout(SHUTDOWN, self.input.write_all(&bytes))
            .await
            .map_err(|_| Error::Connection)?
            .map_err(|_| Error::Connection)
    }

    pub(super) async fn request(&mut self, method: &str, params: Value) -> Result<u64, Error> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "id": id, "method": method, "params": params }))
            .await?;
        Ok(id)
    }

    pub(super) async fn receive(&mut self) -> Result<Value, Error> {
        receive_frame(&mut self.output, &mut self.frame).await
    }

    pub(super) async fn response(&mut self, id: u64) -> Result<Value, Error> {
        loop {
            let message = self.receive().await?;
            if message["method"].is_string() && !message["id"].is_null() {
                self.reject_request(&message["id"]).await?;
            } else if message["id"].as_u64() == Some(id) {
                return message.get("result").cloned().ok_or(Error::Connection);
            }
        }
    }

    pub(super) async fn reject_request(&mut self, id: &Value) -> Result<(), Error> {
        self.send(json!({
            "id": id,
            "error": {"code": -32601, "message": "Unsupported foreground client request"}
        }))
        .await
    }

    pub(super) async fn start(&mut self) -> Result<String, Error> {
        let init = self
            .request(
                "initialize",
                json!({ "clientInfo": { "name": "azami", "version": env!("CARGO_PKG_VERSION") } }),
            )
            .await?;
        self.response(init).await?;
        self.send(json!({ "method": "initialized" })).await?;
        let id = self.request("thread/start", json!({})).await?;
        self.response(id).await?["thread"]["id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 128 && !id.chars().any(char::is_control))
            .map(str::to_owned)
            .ok_or(Error::Startup)
    }
}

pub(super) fn encode_frame(value: &Value) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec(value).map_err(|_| Error::Connection)?;
    if bytes.len() >= MAX_FRAME {
        return Err(Error::Connection);
    }
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) async fn receive_frame(
    output: &mut (impl AsyncBufRead + Unpin),
    frame: &mut Vec<u8>,
) -> Result<Value, Error> {
    loop {
        let bytes = output.fill_buf().await.map_err(|_| Error::Connection)?;
        if bytes.is_empty() {
            return Err(Error::Connection);
        }
        let end = bytes.iter().position(|byte| *byte == b'\n');
        let consumed = end.map_or(bytes.len(), |index| index + 1);
        if frame.len() + consumed > MAX_FRAME {
            return Err(Error::Connection);
        }
        frame.extend_from_slice(&bytes[..consumed]);
        output.consume(consumed);
        if end.is_some() {
            let message = serde_json::from_slice(frame).map_err(|_| Error::Connection);
            frame.clear();
            return message;
        }
    }
}
