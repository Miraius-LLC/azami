use std::{
    fs,
    path::{Path, PathBuf},
};

/// The fixture child records its own startup sockets before reporting ready.
pub struct StartupSockets(pub PathBuf);

impl Drop for StartupSockets {
    fn drop(&mut self) {
        let Ok(sockets) = fs::read_to_string(&self.0) else {
            return;
        };
        for socket in sockets.lines().map(Path::new) {
            if socket.file_name().is_some_and(|name| name == "start.sock")
                && let Some(parent) = socket.parent()
                && parent.parent() == Some(Path::new("/tmp"))
            {
                let _ = fs::remove_file(socket);
                let _ = fs::remove_dir(parent);
            }
        }
    }
}
