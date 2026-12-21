//! Verified local routes for Codex launched by Azami in an ordinary terminal.

use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write as _},
    num::NonZeroU64,
    os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
};

use azami_plugin::{
    SessionId, TargetId,
    claude_process::{parent_process, process_arguments, process_stamp},
    worker::{NativeSessionIdentity, NativeSocket},
};

use super::terminal::TerminalWindow;

const RECORD: &str = "launch.json";

fn uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn private_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_dir() && meta.uid() == uid() && meta.mode() & 0o777 == 0o700)
}

pub(super) fn root() -> PathBuf {
    Path::new("/tmp").join(format!("azami-codex-native-{}", uid()))
}

pub(super) fn prepare() -> io::Result<PathBuf> {
    let root = root();
    match DirBuilder::new().mode(0o700).create(&root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if private_directory(&root) {
        Ok(root)
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

pub(super) fn clean(directory: &Path) {
    if directory.parent() == Some(root().as_path()) && private_directory(directory) {
        let _ = fs::remove_file(directory.join(RECORD));
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Launch {
    guardian: u32,
    tui: u32,
    server: u32,
    tui_start: NonZeroU64,
    server_start: NonZeroU64,
    thread: String,
}

pub(super) fn publish(directory: &Path, server: u32, tui: u32) -> io::Result<()> {
    if directory.parent() != Some(root().as_path()) || !private_directory(directory) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let guardian = std::process::id();
    let stamp = |pid| {
        process_stamp(pid, uid())
            .filter(|(_, parent)| *parent == guardian)
            .map(|(start, _)| start)
            .ok_or(io::ErrorKind::NotFound)
    };
    let Some(thread) = resumed_thread(tui) else {
        // Only an explicit resume with a native thread ID names a conversation.
        return Ok(());
    };
    let launch = Launch {
        guardian,
        tui,
        server,
        tui_start: stamp(tui)?,
        server_start: stamp(server)?,
        thread,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(directory.join(RECORD))?;
    file.write_all(&serde_json::to_vec(&launch)?)
}

fn resumed_thread(tui: u32) -> Option<String> {
    let args = process_arguments(tui)?;
    args.windows(2).find_map(|pair| {
        let thread = pair[1].to_str()?;
        (pair[0] == "resume" && crate::native_input::codex_thread_id(thread))
            .then(|| thread.to_owned())
    })
}

pub(super) struct Route {
    pub identity: NativeSessionIdentity,
    pub socket: NativeSocket,
    server: u32,
    tui: u32,
}

fn read(directory: &Path) -> Option<Route> {
    if !private_directory(directory) {
        return None;
    }
    let record = directory.join(RECORD);
    let meta = fs::symlink_metadata(&record).ok()?;
    if !meta.is_file() || meta.uid() != uid() || meta.mode() & 0o777 != 0o600 || meta.len() > 1024 {
        return None;
    }
    let launch = serde_json::from_slice::<Launch>(&fs::read(record).ok()?).ok()?;
    let path = directory.join("app.sock");
    let address = format!("unix://{}", path.display());
    let tui_args = process_arguments(launch.tui)?;
    let server_args = process_arguments(launch.server)?;
    let guardian_args = process_arguments(launch.guardian)?;
    if !guardian_args
        .get(1)
        .is_some_and(|arg| arg == "--azami-codex-guardian")
        || guardian_args.get(2).map(Path::new) != Some(directory)
        || tui_args.get(1).is_none_or(|arg| arg != "--remote")
        || tui_args.get(2).is_none_or(|arg| arg != address.as_str())
        || server_args.get(1).is_none_or(|arg| arg != "app-server")
        || server_args.get(2).is_none_or(|arg| arg != "--listen")
        || server_args.get(3).is_none_or(|arg| arg != address.as_str())
        || resumed_thread(launch.tui).as_deref() != Some(launch.thread.as_str())
        || process_stamp(launch.tui, uid()) != Some((launch.tui_start, launch.guardian))
        || process_stamp(launch.server, uid()) != Some((launch.server_start, launch.guardian))
    {
        return None;
    }
    let target = TargetId(TerminalWindow::foreground(launch.tui, uid())?.id());
    let identity = NativeSessionIdentity {
        target: target.clone(),
        binding: SessionId(launch.thread.clone()),
        agent_label: "codex".into(),
        id: launch.thread,
    };
    Some(Route {
        identity: identity.clone(),
        socket: NativeSocket {
            path,
            process_id: launch.server,
            process_generation: launch.server_start,
            #[cfg(target_os = "macos")]
            identity: identity.clone(),
        },
        server: launch.server,
        tui: launch.tui,
    })
}

pub(super) fn routes() -> impl Iterator<Item = Route> {
    let root = root();
    private_directory(&root)
        .then(|| fs::read_dir(root).ok())
        .flatten()
        .into_iter()
        .flatten()
        .filter_map(|entry| read(&entry.ok()?.path()))
}

pub(super) fn at(directory: &Path) -> Option<Route> {
    let root = root();
    (directory.parent() == Some(root.as_path()) && private_directory(&root))
        .then(|| read(directory))
        .flatten()
}

pub(super) fn caller(mut pid: u32) -> Option<Route> {
    let candidates = routes().collect::<Vec<_>>();
    for _ in 0..12 {
        if candidates
            .iter()
            .any(|route| route.server == pid || route.tui == pid)
        {
            return candidates
                .into_iter()
                .find(|route| route.server == pid || route.tui == pid);
        }
        pid = parent_process(pid)?;
    }
    None
}
