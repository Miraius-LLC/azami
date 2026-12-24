//! Publish the foreground Claude fixture using its native session registration.

use std::{fs, io, os::unix::fs::PermissionsExt as _, path::Path};

use serde_json::json;
use tokio::net::UnixListener;

pub fn listen(socket: &Path) -> io::Result<UnixListener> {
    if let Some(parent) = socket.parent() {
        fs::create_dir_all(parent)?;
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub fn register(config: &Path, socket: &Path, session: &str) -> io::Result<()> {
    let pid = std::process::id();
    let directory = config.join("sessions");
    fs::create_dir_all(&directory)?;
    let registration = directory.join(format!("{pid}.json"));
    let stage = registration.with_extension("next");
    fs::write(
        &stage,
        json!({"pid": pid, "sessionId": session, "messagingSocketPath": socket}).to_string(),
    )?;
    fs::rename(stage, registration)
}
