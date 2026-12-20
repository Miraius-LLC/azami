//! Herdr's Windows pane and foreground process query.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use azami_plugin::{
    TargetId,
    windows_process::{LocalPipe, Process, connect_peer, image, local_pipe},
    worker::WindowsForeground,
};
use serde::Deserialize;
use tokio::io::{
    AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, BufReader,
};

fn pipe_path(socket: &Path) -> PathBuf {
    if let Some(name) = socket.to_str()
        && socket.is_absolute()
        && !name.starts_with(r"\\")
    {
        return PathBuf::from(format!(r"\\.\pipe\{name}"));
    }
    socket.to_owned()
}

/// Herdr can return its cached shell-only process snapshot for this long.
pub const FOREGROUND_CACHE_INTERVAL: Duration = Duration::from_millis(250);

/// A Herdr Windows endpoint and its expected server image.
pub struct WindowsTerminalHost {
    pipe: PathBuf,
    image: (u64, u64),
}

impl WindowsTerminalHost {
    /// Resolve the local Herdr pipe and pin its configured executable image.
    ///
    /// # Errors
    /// Returns an error for a nonlocal endpoint or inaccessible executable.
    pub fn new(socket: &Path, executable: &Path) -> io::Result<Self> {
        let pipe = pipe_path(socket);
        local_pipe(&pipe)?;
        Ok(Self {
            pipe,
            image: image(executable)?,
        })
    }

    /// Authenticate the Herdr endpoint before performing any pane query.
    ///
    /// # Errors
    /// Returns an error if the pipe or its local server identity is unavailable.
    pub fn open(&self) -> io::Result<AuthenticatedTerminal> {
        let (pipe, peer) = connect_peer(&self.pipe, self.image)?;
        if pipe.peer_process_id()? != peer.pid || !peer.running() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(AuthenticatedTerminal { pipe, peer })
    }
}

/// One connection to the authenticated Herdr process.
pub struct AuthenticatedTerminal {
    pipe: LocalPipe,
    peer: Process,
}

impl AuthenticatedTerminal {
    /// Return the peer PID and birth time before any pane query.
    pub fn instance(&self) -> (u32, u64) {
        (self.peer.pid, self.peer.birth)
    }

    /// Split the pane query and the liveness check of the same pinned peer.
    pub fn observe(
        self,
        pane: TargetId,
    ) -> (
        impl Future<Output = io::Result<WindowsForeground>> + Send,
        impl Fn() -> bool + Send + Sync,
    ) {
        let Self { pipe, peer } = self;
        (foreground(pipe, pane), move || peer.running())
    }
}

/// Read pane facts over a terminal connection already authenticated by the caller.
///
/// # Errors
/// Returns an error if the reply is unavailable or is for a different request or pane.
async fn foreground(
    mut pipe: impl AsyncRead + AsyncWrite + Unpin,
    pane: TargetId,
) -> io::Result<WindowsForeground> {
    let request = serde_json::json!({
        "id": "owned-pane", "method": "pane.process_info", "params": {"pane_id": pane.0}
    });
    pipe.write_all(format!("{request}\n").as_bytes()).await?;
    let mut bytes = Vec::new();
    BufReader::new(pipe)
        .take(64 * 1024)
        .read_until(b'\n', &mut bytes)
        .await?;
    let reply: PaneReply = serde_json::from_slice(&bytes)?;
    let info = reply.result.process_info;
    if reply.id != "owned-pane"
        || reply.result.kind != "pane_process_info"
        || info.pane_id != pane.0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(WindowsForeground {
        shell_pid: info.shell_pid,
        pids: info
            .foreground_processes
            .into_iter()
            .map(|entry| entry.pid)
            .collect(),
    })
}

#[derive(Deserialize)]
struct PaneReply {
    id: String,
    result: PaneResult,
}

#[derive(Deserialize)]
struct PaneResult {
    #[serde(rename = "type")]
    kind: String,
    process_info: PaneProcessInfo,
}

#[derive(Deserialize)]
struct PaneProcessInfo {
    pane_id: String,
    shell_pid: u32,
    foreground_processes: Vec<Foreground>,
}

#[derive(Deserialize)]
struct Foreground {
    pid: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn foreground_facts_require_the_requested_reply_and_pane() {
        for (id, kind, pane) in [
            ("owned-pane", "pane_process_info", "pane"),
            ("other", "pane_process_info", "pane"),
            ("owned-pane", "other", "pane"),
            ("owned-pane", "pane_process_info", "other"),
        ] {
            let (client, server) = tokio::io::duplex(1024);
            let reply = async {
                let mut wire = BufReader::new(server);
                let mut line = String::new();
                wire.read_line(&mut line).await.unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(request["params"]["pane_id"], "pane");
                let response = serde_json::json!({
                    "id": id, "result": {
                        "type": kind,
                        "process_info": {
                            "pane_id": pane, "shell_pid": 1,
                            "foreground_processes": [{"pid": 2}]
                        }
                    }
                });
                wire.get_mut()
                    .write_all(format!("{response}\n").as_bytes())
                    .await
                    .unwrap();
            };
            let (facts, ()) = tokio::join!(foreground(client, TargetId("pane".into())), reply);
            if (id, kind, pane) == ("owned-pane", "pane_process_info", "pane") {
                let facts = facts.unwrap();
                assert_eq!(facts.shell_pid, 1);
                assert_eq!(facts.pids, [2]);
            } else {
                assert_eq!(facts.err().unwrap().kind(), io::ErrorKind::PermissionDenied);
            }
        }
    }
}
