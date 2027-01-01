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
    unix_process::ManagedForeground,
    worker::{NativeSessionIdentity, NativeSocket},
};

use sha2::{Digest as _, Sha256};

use super::terminal::TerminalWindow;

const RECORD: &str = "launch.json";

fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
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
    if managed_directory(directory) && private_directory(directory) {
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
    selection: Option<std::ffi::OsString>,
    /// The window started without the variable that Claude Code sets for its commands.
    ///
    /// Windows from older versions do not say so, and can pass on an inherited one.
    #[serde(default)]
    without_claude: bool,
}

pub(super) fn publish(
    directory: &Path,
    server: u32,
    tui: u32,
    selection: Option<std::ffi::OsString>,
) -> io::Result<()> {
    if !managed_directory(directory) || !private_directory(directory) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let guardian = std::process::id();
    let stamp = |pid| {
        process_stamp(pid, uid())
            .filter(|(_, parent)| *parent == guardian)
            .map(|(start, _)| start)
            .ok_or(io::ErrorKind::NotFound)
    };
    let launch = Launch {
        guardian,
        tui,
        server,
        tui_start: stamp(tui)?,
        server_start: stamp(server)?,
        selection,
        without_claude: std::env::var_os("CLAUDE_CODE_SESSION_ID").is_none(),
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(directory.join(RECORD))?;
    file.write_all(&serde_json::to_vec(&launch)?)
}

pub(super) struct Route {
    pub identity: NativeSessionIdentity,
    pub socket: NativeSocket,
    pub foreground: ManagedForeground,
}

fn read(directory: &Path) -> Option<Route> {
    let (launch, guardian_args) = read_launch(directory)?;
    let path = directory.join("app.sock");
    let target = TargetId(TerminalWindow::foreground(launch.tui, uid())?.id());
    let identity = NativeSessionIdentity {
        target,
        binding: SessionId(String::new()),
        agent_label: "codex".into(),
        id: String::new(),
    };
    Some(Route {
        identity: identity.clone(),
        socket: NativeSocket {
            path,
            process_id: launch.server,
            process_generation: launch.server_start,
            #[cfg(target_os = "macos")]
            identity,
        },
        foreground: ManagedForeground::from_launcher(
            (launch.tui, launch.tui_start),
            &guardian_args,
        ),
    })
}

fn read_record(directory: &Path) -> Option<Launch> {
    if !private_directory(directory) {
        return None;
    }
    let record = directory.join(RECORD);
    let meta = fs::symlink_metadata(&record).ok()?;
    if !meta.is_file() || meta.uid() != uid() || meta.mode() & 0o777 != 0o600 || meta.len() > 8192 {
        return None;
    }
    serde_json::from_slice(&fs::read(record).ok()?).ok()
}

fn read_launch(directory: &Path) -> Option<(Launch, Vec<std::ffi::OsString>)> {
    let launch = read_record(directory)?;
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
        || process_stamp(launch.tui, uid()) != Some((launch.tui_start, launch.guardian))
        || process_stamp(launch.server, uid()) != Some((launch.server_start, launch.guardian))
    {
        return None;
    }
    Some((launch, guardian_args))
}

pub(super) async fn current_conversation(
    socket: &NativeSocket,
    target: &TargetId,
) -> Option<String> {
    let thread = tokio::time::timeout(
        std::time::Duration::from_millis(150),
        crate::native_input::codex_loaded_conversation(socket, None, None),
    )
    .await
    .ok()??;
    let directory = socket.path.parent()?.to_owned();
    let launch = tokio::task::spawn_blocking(move || at(&directory))
        .await
        .ok()??;
    (&launch.identity.target == target
        && launch.socket.path == socket.path
        && launch.socket.process_id == socket.process_id
        && launch.socket.process_generation == socket.process_generation)
        .then_some(thread)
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
pub(super) fn caller(root: Option<&Path>, pid: u32) -> Option<Option<Route>> {
    let (args, child) = caller_guardian(pid)?;
    let directory = Path::new(args.get(2)?);
    is_launch(directory).then(|| {
        root.filter(|root| directory.parent() == Some(*root))
            .and_then(|_| read(directory))
            .filter(|route| route.socket.process_id == child || route.foreground.process.0 == child)
    })
}

/// Whether the managed Codex window that `pid` runs in started without a Claude Code variable.
pub(super) fn opened_without_claude(pid: u32) -> bool {
    caller_guardian(pid)
        .and_then(|(args, _)| read_record(Path::new(args.get(2)?)))
        .is_some_and(|launch| launch.without_claude)
}

/// The App Server of the managed Codex window that `pid` runs in.
fn caller_socket(pid: u32) -> Option<NativeSocket> {
    let (args, child) = caller_guardian(pid)?;
    let directory = Path::new(args.get(2)?);
    let (launch, _) = read_launch(directory)?;
    (launch.server == child || launch.tui == child).then(|| NativeSocket {
        path: directory.join("app.sock"),
        process_id: launch.server,
        process_generation: launch.server_start,
        #[cfg(target_os = "macos")]
        identity: NativeSessionIdentity {
            target: TargetId(String::new()),
            binding: SessionId(String::new()),
            agent_label: "codex".into(),
            id: String::new(),
        },
    })
}

/// Whether the managed Codex window that `pid` runs in says that the command's `session`
/// and the `seated` conversation are not both its own.
///
/// A window that cannot answer leaves the seat to the other checks.
pub(super) async fn is_foreign_session(pid: u32, session: &str, seated: &str) -> bool {
    let socket = tokio::task::spawn_blocking(move || caller_socket(pid)).await;
    let Ok(Some(socket)) = socket else {
        return false;
    };
    let conversations = [session, seated];
    let open = crate::native_input::codex_has_loaded(&socket, &conversations);
    matches!(
        tokio::time::timeout(std::time::Duration::from_millis(150), open).await,
        Ok(Some(false))
    )
}

fn managed_directory(directory: &Path) -> bool {
    is_launch(directory)
        || directory.parent() == Some(Path::new("/tmp"))
            && directory
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"azami-codex-"))
}

fn caller_guardian(pid: u32) -> Option<(Vec<std::ffi::OsString>, u32)> {
    find_guardian(pid, |child| {
        let parent = parent_process(child)?;
        Some((parent, process_arguments(parent)?))
    })
}

fn find_guardian(
    mut pid: u32,
    parent_arguments: impl Fn(u32) -> Option<(u32, Vec<std::ffi::OsString>)>,
) -> Option<(Vec<std::ffi::OsString>, u32)> {
    for _ in 0..12 {
        let (parent, args) = parent_arguments(pid)?;
        if args
            .get(1)
            .is_some_and(|arg| arg == "--azami-codex-guardian")
            && args
                .get(2)
                .is_some_and(|directory| managed_directory(Path::new(directory)))
        {
            return Some((args, pid));
        }
        pid = parent;
    }
    None
}

pub(super) fn caller_selection() -> io::Result<Option<super::codex_placement::LaunchSelection>> {
    let Some((args, child)) = caller_guardian(std::process::id()) else {
        return Ok(None);
    };
    let Some(original) = super::codex_placement::LaunchSelection::from_guardian(&args)? else {
        return Ok(None);
    };
    let (launch, _) = read_launch(&original.directory)
        .filter(|(launch, _)| launch.server == child || launch.tui == child)
        .ok_or(io::ErrorKind::PermissionDenied)?;
    super::codex_placement::LaunchSelection::from_record(
        &original.directory,
        launch.selection.as_deref(),
    )
}

pub(super) fn socket_selection(
    socket: &NativeSocket,
) -> io::Result<Option<super::codex_placement::LaunchSelection>> {
    let Some(directory) = socket
        .path
        .parent()
        .filter(|directory| managed_directory(directory))
    else {
        return Ok(None);
    };
    // The host already verified the socket, its process generation and its window.
    if let Some(launch) = read_record(directory) {
        if launch.server != socket.process_id || launch.server_start != socket.process_generation {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        return super::codex_placement::LaunchSelection::from_record(
            directory,
            launch.selection.as_deref(),
        );
    }
    // Older adapter launches did not publish local records.
    let args = parent_process(socket.process_id)
        .and_then(process_arguments)
        .ok_or(io::ErrorKind::NotFound)?;
    if args.get(2).map(Path::new) != Some(directory) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    super::codex_placement::LaunchSelection::from_guardian(&args)
}

#[cfg(test)]
#[test]
fn a_window_from_an_older_version_does_not_rule_out_an_inherited_claude() {
    let older =
        r#"{"guardian":1,"tui":2,"server":3,"tui_start":4,"server_start":5,"selection":null}"#;
    let launch: Launch = serde_json::from_str(older).unwrap();
    assert!(!launch.without_claude);
}

#[cfg(test)]
#[test]
fn unselected_inner_guardian_does_not_inherit_the_outer_selection() {
    use super::codex_placement::LaunchSelection;

    let outer = [
        "azami".into(),
        "--azami-codex-guardian".into(),
        "/tmp/azami-codex-outer".into(),
        "tty".into(),
        format!(
            "{}12345678-1234-4234-8234-123456789abc",
            azami_plugin::unix_process::MANAGED_RESUME_ARGUMENT
        )
        .into(),
        super::codex_placement::launch_selection("run:outer".into(), None),
    ];
    let parent = |pid| match pid {
        1 => Some((2, vec!["codex".into()])),
        2 => Some((
            3,
            [
                "azami",
                "--azami-codex-guardian",
                "/tmp/azami-codex-inner",
                "tty",
            ]
            .map(Into::into)
            .into(),
        )),
        3 => Some((4, outer.to_vec())),
        _ => None,
    };
    let (args, child) = find_guardian(1, parent).unwrap();
    assert_eq!(child, 2);
    assert!(LaunchSelection::from_guardian(&args).unwrap().is_none());
    let (args, _) = find_guardian(3, parent).unwrap();
    assert_eq!(
        LaunchSelection::from_guardian(&args).unwrap().unwrap().team,
        "run:outer"
    );
}
