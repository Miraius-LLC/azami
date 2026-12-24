//! Verified local routes for Codex launched by Azami in an ordinary terminal.

use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write as _},
    num::NonZeroU64,
    os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    time::Duration,
};

use azami_plugin::{
    SessionId, TargetId,
    claude_process::{parent_process, process_arguments, process_stamp},
    worker::{NativeSessionIdentity, NativeSocket},
};

use sha2::{Digest as _, Sha256};

use super::terminal::TerminalWindow;

const RECORD: &str = "launch.json";
const STARTUP_THREAD_PROBE: (u32, Duration, Duration) =
    (42, Duration::from_millis(15), Duration::from_millis(250));

fn uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

fn private_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_dir() && meta.uid() == uid() && meta.mode() & 0o777 == 0o700)
}

pub(super) fn root(receipt: &Path, credentials: &Path, origin: &str) -> PathBuf {
    let mut hash = Sha256::new();
    for part in [
        receipt.as_os_str(),
        credentials.as_os_str(),
        origin.as_ref(),
    ] {
        let bytes = part.as_encoded_bytes();
        hash.update(bytes.len().to_le_bytes());
        hash.update(bytes);
    }
    // Keep the address below the macOS Unix socket path limit.
    let digest = hash.finalize();
    let prefix = u64::from_be_bytes(digest[..8].try_into().expect("SHA-256 prefix"));
    let suffix = u16::from_be_bytes(digest[8..10].try_into().expect("SHA-256 suffix"));
    Path::new("/tmp").join(format!("azami-cn-{}-{prefix:016x}{suffix:04x}", uid()))
}

pub(super) fn is_launch(directory: &Path) -> bool {
    let prefix = format!("azami-cn-{}-", uid());
    directory.parent().is_some_and(|parent| {
        parent.parent() == Some(Path::new("/tmp"))
            && parent
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix(&prefix))
                .is_some_and(|id| id.len() == 20 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
            && private_directory(parent)
    })
}

pub(super) fn prepare(root: PathBuf) -> io::Result<PathBuf> {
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
    if is_launch(directory) && private_directory(directory) {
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

pub(super) async fn publish(
    directory: &Path,
    server: u32,
    tui: u32,
    fresh: bool,
    deadline: tokio::time::Instant,
) -> io::Result<()> {
    if !is_launch(directory) || !private_directory(directory) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let guardian = std::process::id();
    let stamp = |pid| {
        process_stamp(pid, uid())
            .filter(|(_, parent)| *parent == guardian)
            .map(|(start, _)| start)
            .ok_or(io::ErrorKind::NotFound)
    };
    let tui_start = stamp(tui)?;
    let server_start = stamp(server)?;
    let thread = if fresh {
        let socket = NativeSocket {
            path: directory.join("app.sock"),
            process_id: server,
            process_generation: server_start,
            #[cfg(target_os = "macos")]
            identity: NativeSessionIdentity {
                target: TargetId(String::new()),
                binding: SessionId(String::new()),
                agent_label: "codex".into(),
                id: String::new(),
            },
        };
        tokio::time::timeout_at(deadline, async {
            let (attempts, mut interval, maximum_interval) = STARTUP_THREAD_PROBE;
            for attempt in 0..attempts {
                if attempt != 0 {
                    tokio::time::sleep(interval).await;
                    interval = (interval * 2).min(maximum_interval);
                }
                if stamp(tui)? != tui_start || stamp(server)? != server_start {
                    return Err(io::Error::from(io::ErrorKind::NotFound));
                }
                if let Some(thread) = crate::native_input::codex_loaded_conversation(&socket).await
                {
                    if stamp(tui)? == tui_start && stamp(server)? == server_start {
                        return Ok(thread);
                    }
                    return Err(io::Error::from(io::ErrorKind::NotFound));
                }
            }
            Err(io::Error::from(io::ErrorKind::TimedOut))
        })
        .await??
    } else if let Some(thread) = resumed_thread(tui) {
        thread
    } else {
        return Ok(());
    };
    let launch = Launch {
        guardian,
        tui,
        server,
        tui_start,
        server_start,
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
        || (tui_args.len() != 3
            && resumed_thread(launch.tui).as_deref() != Some(launch.thread.as_str()))
        || !crate::native_input::codex_thread_id(&launch.thread)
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

pub(super) fn routes(root: &Path) -> impl Iterator<Item = Route> {
    private_directory(root)
        .then(|| fs::read_dir(root).ok())
        .flatten()
        .into_iter()
        .flatten()
        .filter_map(|entry| read(&entry.ok()?.path()))
}

pub(super) fn at(directory: &Path) -> Option<Route> {
    is_launch(directory).then(|| read(directory)).flatten()
}

// The outer option identifies a dedicated launch. The inner option requires
// that launch to belong to this scope and still match the process evidence.
pub(super) fn caller(root: Option<&Path>, mut pid: u32) -> Option<Option<Route>> {
    for _ in 0..12 {
        let parent = parent_process(pid)?;
        let args = process_arguments(parent)?;
        if args
            .get(1)
            .is_some_and(|arg| arg == "--azami-codex-guardian")
        {
            let directory = Path::new(args.get(2)?);
            if is_launch(directory) {
                return Some(
                    root.filter(|root| directory.parent() == Some(*root))
                        .and_then(|_| read(directory))
                        .filter(|route| route.server == pid || route.tui == pid),
                );
            }
        }
        pid = parent;
    }
    None
}
