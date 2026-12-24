//! Give a window's dedicated Codex listener the lifetime of its terminal launch.

use std::{
    ffi::{OsStr, OsString},
    fs::{DirBuilder, File},
    io::{self, Read as _, Seek as _, SeekFrom, Write as _},
    os::{
        fd::OwnedFd,
        unix::{
            ffi::OsStrExt as _,
            fs::{DirBuilderExt as _, OpenOptionsExt as _},
            net::UnixStream,
            process::CommandExt as _,
        },
    },
    path::{Path, PathBuf},
    process::{ExitCode, Stdio},
};

use std::time::Duration;

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, getpgrp, kill_process_group, waitid};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    process::Command,
    signal::unix::{SignalKind, signal},
    time::{Instant, timeout_at},
};

use crate::managed_claude::{LaunchError, Terminal};

const OWNER: &str = "--azami-codex-owner";
const GUARDIAN: &str = "--azami-codex-guardian";
const PREFIX: &str = "azami-codex-";
const SERVER_LOG: &str = "app-server.stderr.log";
const DIAGNOSTIC_BYTES: u64 = 4096;

pub(crate) async fn run(
    arguments: Vec<OsString>,
    language: azami_cli::Language,
    #[cfg_attr(not(feature = "bundled-herdr"), allow(unused_variables))] pane: Option<(
        PathBuf,
        azami_plugin::TargetId,
    )>,
) -> Result<(), LaunchError> {
    if arguments.iter().any(|argument| {
        let argument = argument.to_string_lossy();
        argument == "--remote" || argument.starts_with("--remote=") || argument == "--no-daemon"
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Azami sets the Codex socket for this launch",
        )
        .into());
    }
    #[cfg(feature = "bundled-herdr")]
    let directory = match pane {
        Some((socket, pane)) => tokio::time::timeout(
            Duration::from_secs(1),
            azami_plugin_herdr::codex_launch_directory_at(&socket, &pane.0),
        )
        .await
        .map_err(io::Error::other)?
        .map_err(io::Error::other)?,
        None => local_directory(&arguments)?,
    };
    #[cfg(not(feature = "bundled-herdr"))]
    let directory = local_directory(&arguments)?;
    // Replace the foreground launcher before waiting so the CLI runtime
    // and heap can go away without changing the shell's job PID.
    Err(std::process::Command::new(std::env::current_exe()?)
        .arg(OWNER)
        .arg(directory)
        .arg(language.tag())
        .args(arguments)
        .exec()
        .into())
}

fn local_directory(arguments: &[OsString]) -> io::Result<PathBuf> {
    let mut directory = PathBuf::from("/tmp");
    if (arguments.is_empty()
        || arguments.windows(2).any(|pair| {
            pair[0] == "resume"
                && pair[1]
                    .to_str()
                    .is_some_and(|id| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok())
        }))
        && let Some(root) = crate::configured_native_codex_root()
    {
        directory = azami_worker::claude::native_codex_directory(root)?;
    }
    Ok(directory.join(format!("{PREFIX}{}", uuid::Uuid::new_v4().simple())))
}

fn launch(arguments: Vec<OsString>, directory: &Path) -> Result<(), LaunchError> {
    let terminal = Terminal::foreground()?;
    let input = rustix::termios::ttyname(io::stdin(), Vec::new())?;
    let (mut owner, guardian_control) = UnixStream::pair()?;
    let mut guardian = std::process::Command::new(std::env::current_exe()?)
        .process_group(0)
        .stdin(Stdio::from(OwnedFd::from(guardian_control)))
        .arg(GUARDIAN)
        .arg(directory)
        .arg(OsStr::from_bytes(input.to_bytes()))
        .args(arguments)
        .spawn()?;
    let group = Pid::from_raw(i32::try_from(guardian.id()).map_err(io::Error::other)?)
        .ok_or_else(|| io::Error::other("The Codex guardian has no process group"))?;
    let mut owns_directory = false;
    let result = (|| {
        terminal.give_foreground_to(group)?;
        DirBuilder::new().mode(0o700).create(directory)?;
        owns_directory = true;
        owner.write_all(&[1])?;
        // Keep the group leader waitable so its process group ID cannot be
        // reused before we stop any children left by an abruptly killed guardian.
        loop {
            match waitid(
                WaitId::Pid(group),
                WaitIdOptions::EXITED | WaitIdOptions::STOPPED | WaitIdOptions::NOWAIT,
            ) {
                Err(rustix::io::Errno::INTR) | Ok(None) => continue,
                Ok(Some(status)) if status.stopped() => terminal.suspend_foreground_job(group)?,
                result => {
                    result?;
                    break;
                }
            }
        }
        Ok::<_, LaunchError>(())
    })();
    let _ = kill_process_group(group, Signal::KILL);
    let status = guardian.wait();
    let mut diagnostic = String::new();
    if status.as_ref().is_ok_and(|status| !status.success()) {
        let _ = owner.take(DIAGNOSTIC_BYTES).read_to_string(&mut diagnostic);
    }
    if owns_directory {
        remove_listener(directory);
    }
    let restored = terminal.restore();
    result?;
    restored?;
    let status = status?;
    if !status.success() {
        restore_tui_modes();
        if diagnostic.is_empty() {
            diagnostic = format!("The dedicated Codex launch exited with {status}");
        }
        return Err(io::Error::other(diagnostic).into());
    }
    Ok(())
}

pub(crate) fn internal_invocation() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    let entry = args.next()?;
    if entry != OWNER && entry != GUARDIAN {
        return None;
    }
    let Some(directory) = args.next().map(PathBuf::from) else {
        return Some(ExitCode::FAILURE);
    };
    let valid = (directory.parent() == Some(Path::new("/tmp"))
        || azami_worker::claude::is_native_codex_launch(&directory))
        && directory
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(|name| name.strip_prefix(PREFIX))
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if !valid {
        return Some(ExitCode::FAILURE);
    }
    if entry == OWNER {
        let Some(language) = args
            .next()
            .as_deref()
            .and_then(OsStr::to_str)
            .and_then(azami_cli::Language::from_locale)
        else {
            return Some(ExitCode::FAILURE);
        };
        return Some(match launch(args.collect(), &directory) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => ExitCode::from(crate::report_failure(
                azami_cli::Failure::AgentLaunch {
                    diagnostic: error.to_string(),
                },
                false,
                language,
            )),
        });
    }
    let Some(input) = args.next().map(PathBuf::from) else {
        return Some(ExitCode::FAILURE);
    };
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .and_then(|runtime| runtime.block_on(guard(&directory, &input, args)));
    Some(match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    })
}

async fn guard(
    directory: &Path,
    input: &Path,
    arguments: impl Iterator<Item = OsString>,
) -> io::Result<()> {
    let mut closed = signal(SignalKind::hangup())?;
    let mut terminated = signal(SignalKind::terminate())?;
    let mut child_changed = signal(SignalKind::child())?;
    let control = UnixStream::from(rustix::io::dup(io::stdin())?);
    control.set_nonblocking(true)?;
    let mut owner = tokio::net::UnixStream::from_std(control)?;
    match owner.read_u8().await {
        Ok(1) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            // The owner can die after creating the directory and before
            // granting the start. Only this foreground group can clean up
            // an empty directory. No listener has been started.
            if File::open(input).is_ok_and(|tty| rustix::termios::tcgetpgrp(&tty) == Ok(getpgrp()))
            {
                let _ = std::fs::remove_dir(directory);
            }
            return Ok(());
        }
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    let terminal = Terminal::foreground().map_err(io::Error::other)?;
    // On macOS the PTY slave supports the event reader's kqueue notes.
    // Reopening the /dev/tty multiplexor does not provide that same FD.
    let tty = File::open(input)?;
    if rustix::termios::tcgetpgrp(&tty)? != getpgrp() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let socket = directory.join("app.sock");
    let address = format!("unix://{}", socket.display());
    let mut server = None;
    let mut tui = None;
    let run = async {
        let deadline = Instant::now() + Duration::from_secs(10);
        let diagnostics = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join(SERVER_LOG))?;
        let child = server.insert(
            Command::new("codex")
                .args(["app-server", "--listen", &address])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(diagnostics)
                .kill_on_drop(true)
                .spawn()
                .map_err(|error| {
                    app_server_failure(directory, format!("could not start: {error}"))
                })?,
        );
        timeout_at(deadline, async {
            while !socket.exists() {
                if let Some(status) = child.try_wait()? {
                    return Err(app_server_failure(
                        directory,
                        format!("exited with {status}"),
                    ));
                }
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            Ok(())
        })
        .await
        .map_err(|_| app_server_failure(directory, "did not publish its listener"))??;
        let display = tui.insert(
            Command::new("codex")
                .args(["--remote", &address])
                .args(arguments)
                .stdin(tty)
                .kill_on_drop(true)
                .spawn()?,
        );
        if azami_worker::claude::is_native_codex_launch(directory)
            && let (Some(server), Some(tui)) = (child.id(), display.id())
        {
            // A missing launch record prevents seating but does not end the TUI.
            let _ = azami_worker::claude::publish_native_codex(directory, server, tui);
        }
        let display_pid = display
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw)
            .ok_or_else(|| io::Error::other("The Codex terminal process is unavailable"))?;
        loop {
            tokio::select! {
                biased;
                status = child.wait() => return Err(app_server_failure(directory, format!("exited with {}", status?))),
                status = display.wait() => return status?.success().then_some(()).ok_or_else(|| io::Error::other("The Codex terminal exited unsuccessfully")),
                _ = child_changed.recv() => {
                    let status = rustix::io::retry_on_intr(|| {
                        waitid(WaitId::Pid(display_pid), WaitIdOptions::STOPPED | WaitIdOptions::NOHANG)
                    });
                    if status.is_ok_and(|status| status.is_some_and(|status| status.stopped()))
                        && terminal.owns_foreground()
                    {
                        // A stop of only the TUI should suspend the private job.
                        kill_process_group(getpgrp(), Signal::STOP)?;
                    }
                }
            }
        }
    };
    let (result, owner_lost) = tokio::select! {
        biased;
        _ = owner.read_u8() => (Ok(()), true),
        _ = closed.recv() => (Ok(()), true),
        _ = terminated.recv() => (Ok(()), true),
        result = run => (result, false),
    };
    for child in [&mut tui, &mut server]
        .into_iter()
        .filter_map(Option::as_mut)
    {
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
    remove_listener(directory);
    if terminal.owns_foreground() {
        let _ = terminal.restore();
        if owner_lost && tui.is_some() {
            restore_tui_modes();
        }
    }
    if owner_lost {
        // Only the private launch group is affected. The outer command may
        // already be gone, so the guardian also handles remaining descendants.
        let _ = kill_process_group(getpgrp(), Signal::KILL);
    } else if let Err(error) = &result {
        // Only the owner prints the diagnostic, after reclaiming the terminal.
        let _ = owner.write_all(error.to_string().as_bytes()).await;
    }
    result
}

fn app_server_failure(directory: &Path, status: impl std::fmt::Display) -> io::Error {
    let mut message = format!("Codex App Server {status}.");
    if let Ok(detail) = app_server_detail(directory)
        && !detail.is_empty()
    {
        message.push(' ');
        message.push_str(&detail);
    }
    message.push_str(" Check the Codex configuration, then run the launch command again.");
    io::Error::other(message)
}

fn app_server_detail(directory: &Path) -> io::Result<String> {
    let mut log = File::open(directory.join(SERVER_LOG))?;
    let offset = log.metadata()?.len().saturating_sub(DIAGNOSTIC_BYTES);
    log.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    log.take(DIAGNOSTIC_BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .filter(|character| !character.is_control())
        .take(240)
        .collect())
}

fn restore_tui_modes() {
    // An abruptly stopped TUI cannot turn off its input reporting modes.
    if let Ok(mut tty) = File::options().write(true).open("/dev/tty") {
        let _ = tty.write_all(b"\x1b[?2004l\x1b[?1004l\x1b[<u\x1b[?1049l\x1b[?25h");
    }
}

fn remove_listener(directory: &Path) {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};

    let alias = directory.join("app.sock");
    if let Ok(socket) = azami_worker::native_input::codex_protected_socket_path(&alias)
        && let Some(parent) = socket.parent()
        && let Ok(metadata) = std::fs::symlink_metadata(parent)
    {
        let uid = nix::unistd::geteuid().as_raw();
        if metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o777 == 0o700 {
            // This digest belongs to the launcher-generated, private directory.
            // Only remove it after stopping the private process group or reaping
            // the App Server. Older listeners may bind the alias directly.
            let lock = socket.with_extension("lock");
            if std::fs::symlink_metadata(&socket)
                .is_ok_and(|entry| entry.uid() == uid && entry.file_type().is_socket())
            {
                let _ = std::fs::remove_file(socket);
            }
            if std::fs::symlink_metadata(&lock)
                .is_ok_and(|entry| entry.uid() == uid && entry.is_file())
            {
                let _ = std::fs::remove_file(lock);
            }
        }
    }
    azami_worker::claude::withdraw_native_codex(directory);
    let _ = std::fs::remove_file(alias);
    let _ = std::fs::remove_file(directory.join(SERVER_LOG));
    let _ = std::fs::remove_dir(directory);
}
