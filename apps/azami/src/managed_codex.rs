//! Give a window's dedicated Codex listener the lifetime of its terminal launch.

use std::{
    ffi::{OsStr, OsString},
    fs::{DirBuilder, File},
    io::{self, Write as _},
    os::{
        fd::OwnedFd,
        unix::{
            ffi::OsStrExt as _,
            fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _},
            net::UnixStream,
            process::{CommandExt as _, ExitStatusExt as _},
        },
    },
    path::{Path, PathBuf},
    process::{ExitCode, ExitStatus, Stdio},
};

use std::time::Duration;

use azami_i18n::{CatalogError, Language, MessageValue};
use azami_plugin::{
    claude_process::{process_arguments, process_ids},
    unix_process::{MANAGED_RESUME_ARGUMENT, process_info},
};
use azami_worker::claude::codex_placement;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, getpgrp, kill_process_group, waitid};
use tokio::{
    io::AsyncReadExt as _,
    process::Command,
    signal::unix::{SignalKind, signal},
    time::{Instant, sleep_until},
};

use crate::managed_claude::{Claim, LaunchError, ManagedTerminal, Terminal};

pub(crate) mod qualification;

const OWNER: &str = "--azami-codex-owner";
const GUARDIAN: &str = "--azami-codex-guardian";
const PREFIX: &str = "azami-codex-";
const SERVER_LOG: &str = "app-server.stderr.log";
const STARTUP_LOG: &str = "app-server-startup.stderr.log";
const RUNNING_LOG: &str = "app-server-running.stderr.log";

pub(crate) async fn run(
    arguments: Vec<OsString>,
    selection: Option<OsString>,
    language: azami_cli::Language,
    directory: impl Future<Output = Result<Option<PathBuf>, LaunchError>>,
) -> Result<(), LaunchError> {
    if arguments
        .first()
        .is_some_and(|argument| codex_placement::is_launch_selection(argument))
        || arguments.iter().any(|argument| {
            let argument = argument.to_string_lossy();
            argument == "--remote" || argument.starts_with("--remote=") || argument == "--no-daemon"
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Azami sets the Codex socket for this launch",
        )
        .into());
    }
    let directory = match directory.await? {
        Some(directory) => directory,
        None => local_directory(&arguments)?,
    };
    // Replace the foreground launcher before waiting so the CLI runtime
    // and heap can go away without changing the shell's job PID.
    Err(std::process::Command::new(std::env::current_exe()?)
        .arg(OWNER)
        .arg(directory)
        .arg(language.tag())
        .args(selection)
        .args(arguments)
        .exec()
        .into())
}

fn local_directory(arguments: &[OsString]) -> io::Result<PathBuf> {
    let mut directory = PathBuf::from("/tmp");
    if (arguments.is_empty() || resume_session(arguments).is_some())
        && let Some(root) = crate::configured_native_codex_root()
    {
        directory = azami_worker::claude::native_codex_directory(root)?;
    }
    Ok(directory.join(format!("{PREFIX}{}", uuid::Uuid::new_v4().simple())))
}

pub(crate) fn resume_session(mut arguments: &[OsString]) -> Option<&str> {
    while let Some((argument, rest)) = arguments.split_first() {
        let argument = argument.to_str()?;
        let (flag, value) = argument
            .split_once('=')
            .map_or((argument, None), |(flag, value)| (flag, Some(value)));
        arguments = match flag {
            "-c" | "--config" | "-p" | "--profile" | "-m" | "--model" | "-C" | "--cd" | "-a"
            | "--ask-for-approval" | "-s" | "--sandbox" | "--add-dir" | "--local-provider"
            | "--enable" | "--disable" => {
                if value.is_none() {
                    rest.get(1..)?
                } else {
                    rest
                }
            }
            "--no-alt-screen" | "--strict-config" | "--oss" | "--search" if value.is_none() => rest,
            "--approve-for-me" | "--cloud" | "--worktree" if value.is_none() => rest,
            "--dangerously-bypass-approvals-and-sandbox" | "--dangerously-bypass-hook-trust"
                if value.is_none() =>
            {
                rest
            }
            "resume" if argument == "resume" => {
                return rest
                    .first()?
                    .to_str()
                    .filter(|id| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok());
            }
            _ => return None,
        };
    }
    None
}

fn launch(
    arguments: Vec<OsString>,
    directory: &Path,
    language: Language,
) -> Result<(), LaunchError> {
    let terminal = Terminal::foreground()?;
    let input = rustix::termios::ttyname(io::stdin(), Vec::new())?;
    let (mut owner, guardian_control) = UnixStream::pair()?;
    let codex_arguments = match arguments.split_first() {
        Some((selection, rest)) if codex_placement::is_launch_selection(selection) => rest,
        _ => &arguments,
    };
    let resume = resume_session(codex_arguments).unwrap_or_default();
    let mut guardian = std::process::Command::new(std::env::current_exe()?)
        .process_group(0)
        .stdin(Stdio::from(OwnedFd::from(guardian_control)))
        .arg(GUARDIAN)
        .arg(directory)
        .arg(OsStr::from_bytes(input.to_bytes()))
        // The Worker reads the resume intent and optional placement at fixed positions.
        .arg(format!("{MANAGED_RESUME_ARGUMENT}{resume}"))
        .args(arguments)
        .arg(language.tag())
        .spawn()?;
    let group = Pid::from_raw(i32::try_from(guardian.id()).map_err(io::Error::other)?)
        .ok_or_else(|| io::Error::other("The Codex guardian has no process group"))?;
    let mut owns_directory = false;
    let result = (|| {
        terminal.give_foreground_to(group)?;
        prepare_launch(directory, guardian.id())?;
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
    let restored = terminal.restore();
    let diagnostic = owns_directory
        .then(|| retain_diagnostic(directory))
        .flatten();
    if owns_directory {
        remove_launch(directory);
    }
    result?;
    restored?;
    let status = status?;
    if !status.success() || diagnostic.is_some() {
        restore_tui_modes();
        return Err(LaunchError::CodexDiagnostic(launch_diagnostic(
            language, status, diagnostic,
        )));
    }
    Ok(())
}

fn prepare_launch(directory: &Path, new_guardian: u32) -> io::Result<()> {
    let create = || DirBuilder::new().mode(0o700).create(directory);
    let Err(error) = create() else {
        return Ok(());
    };
    if error.kind() != io::ErrorKind::AlreadyExists {
        return Err(error);
    }
    let uid = nix::unistd::geteuid().as_raw();
    let metadata = std::fs::symlink_metadata(directory)?;
    // The launcher can stop before publishing its record. Its directory and
    // listener arguments still identify a live owner or surviving child.
    let owner = std::process::id();
    let pids = process_ids();
    let endpoint = format!("unix://{}", directory.join("app.sock").display());
    if !metadata.is_dir()
        || metadata.uid() != uid
        || metadata.mode() & 0o777 != 0o700
        || !pids.contains(&owner)
        || pids
            .into_iter()
            .filter(|pid| *pid != owner && *pid != new_guardian)
            .any(|pid| {
                process_info(pid).is_some_and(|process| process.uid == uid && !process.exited)
                    && process_arguments(pid).is_some_and(|args| match args.as_slice() {
                        [_, entry, path, ..] if entry == OWNER || entry == GUARDIAN => {
                            path == directory.as_os_str()
                        }
                        [_, command, listen, address, ..]
                            if command == "app-server" && listen == "--listen" =>
                        {
                            address == endpoint.as_str()
                        }
                        [_, remote, address, ..] if remote == "--remote" => {
                            address == endpoint.as_str()
                        }
                        _ => false,
                    })
            })
    {
        return Err(error);
    }
    remove_launch(directory);
    create()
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
        return Some(match launch(args.collect(), &directory, language) {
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
    let language = Language::from_locale(args.next_back()?.to_str()?)?;
    let mut args = args.peekable();
    if args
        .peek()
        .and_then(|arg| arg.to_str())
        .is_some_and(|arg| arg.starts_with(MANAGED_RESUME_ARGUMENT))
    {
        args.next();
    }
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .and_then(|runtime| runtime.block_on(guard(&directory, &input, language, args)));
    Some(match result {
        Ok(code) => code,
        Err(_) => ExitCode::FAILURE,
    })
}

#[cfg(target_os = "linux")]
fn lock_launch_directory(directory: &Path) -> io::Result<File> {
    // tmpfiles skips the contents of a directory held by flock.
    let directory = File::open(directory)?;
    directory.try_lock()?;
    Ok(directory)
}

async fn guard(
    directory: &Path,
    input: &Path,
    language: Language,
    arguments: impl Iterator<Item = OsString>,
) -> io::Result<ExitCode> {
    let mut arguments = arguments.peekable();
    let mut selection = if arguments
        .peek()
        .is_some_and(|arg| codex_placement::is_launch_selection(arg))
    {
        arguments.next()
    } else {
        None
    };
    let mut closed = signal(SignalKind::hangup())?;
    let mut terminated = signal(SignalKind::terminate())?;
    let mut child_changed = signal(SignalKind::child())?;
    let control = UnixStream::from(rustix::io::fcntl_dupfd_cloexec(io::stdin(), 3)?);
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
            return Ok(ExitCode::SUCCESS);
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
    let target = crate::composition::hook_target()
        .map(azami_plugin::TargetId)
        .or_else(|| {
            azami_worker::claude::native_foreground(std::process::id()).map(|(target, _)| target)
        });
    let managed = match target {
        Some(target) => ManagedTerminal::connect(target).await,
        None => None,
    };
    let mut claim = None;
    let mut arguments: Vec<_> = arguments.collect();
    let mut interrupted = signal(SignalKind::interrupt())?;
    loop {
        #[cfg(target_os = "linux")]
        let _launch_lock = lock_launch_directory(directory)?;
        let mut children = CodexChildren::default();
        let lease = managed.as_ref().map(|parent| (parent, claim.as_ref()));
        let (result, owner_lost) = tokio::select! {
            biased;
            _ = owner.read_u8() => (Ok(ExitCode::SUCCESS), true),
            _ = interrupted.recv() => (Ok(ExitCode::SUCCESS), true),
            _ = closed.recv() => (Ok(ExitCode::SUCCESS), true),
            _ = terminated.recv() => (Ok(ExitCode::SUCCESS), true),
            result = children.launch(directory, (&tty, &terminal), (&arguments, selection.take()), &mut child_changed, lease, language) => (result, false),
        };
        stop_children(
            children.tui,
            children.server,
            directory,
            &terminal,
            owner_lost,
        )
        .await;
        if owner_lost {
            return result;
        }
        let Some(parent) = managed.as_ref() else {
            return result;
        };
        let Some(exited) = children
            .running
            .filter(|_| matches!(result, Ok(ExitCode::SUCCESS)))
        else {
            if let Some(claim) = claim.as_ref() {
                parent
                    .unseated(claim, azami_client::ManagedClaudePhase::Unseated)
                    .await;
            }
            return result;
        };
        eprintln!("Codex exited. Press Ctrl+C to leave or wait for a fresh restart.");
        claim = tokio::select! {
            biased;
            _ = interrupted.recv() => None,
            _ = owner.read_u8() => None,
            _ = closed.recv() => None,
            _ = terminated.recv() => None,
            claim = parent.await_claim(exited) => claim,
        };
        let Some(claim) = claim.as_ref() else {
            return result;
        };
        if let Err(error) = DirBuilder::new().mode(0o700).create(directory) {
            report_unseated(parent, claim, language).await;
            return Err(error);
        }
        arguments = fresh_arguments(arguments);
    }
}

async fn report_unseated(parent: &ManagedTerminal, claim: &Claim, language: Language) {
    let already_seated = parent
        .unseated(claim, azami_client::ManagedClaudePhase::Unseated)
        .await;
    if !already_seated {
        eprintln!(
            "{}",
            azami_cli::service_message(language, "managed-restart-unseated")
        );
    }
}

fn fresh_arguments(arguments: Vec<OsString>) -> Vec<OsString> {
    const SETTINGS: &[&str] = &[
        "-p",
        "--profile",
        "-m",
        "--model",
        "-c",
        "--config",
        "-s",
        "--sandbox",
        "-a",
        "--ask-for-approval",
        "-C",
        "--cd",
        "--add-dir",
        "--local-provider",
        "--enable",
        "--disable",
    ];
    const SWITCHES: &[&str] = &[
        "--strict-config",
        "--oss",
        "--search",
        "--no-alt-screen",
        "--approve-for-me",
    ];
    let mut original = arguments.into_iter();
    let mut fresh = Vec::new();
    while let Some(argument) = original.next() {
        if argument == "--" {
            break;
        }
        let Some(text) = argument.to_str() else {
            continue;
        };
        let name = text.split_once('=').map_or(text, |(name, _)| name);
        if SETTINGS.contains(&text) {
            if let Some(value) = original.next() {
                fresh.extend([argument, value]);
            }
        } else if SETTINGS.contains(&name)
            || SWITCHES.contains(&text)
            || SETTINGS
                .iter()
                .any(|short| short.len() == 2 && text.starts_with(short))
        {
            fresh.push(argument);
        }
    }
    fresh
}

#[derive(Default)]
struct CodexChildren {
    server: Option<tokio::process::Child>,
    tui: Option<tokio::process::Child>,
    running: Option<uuid::Uuid>,
}

impl CodexChildren {
    async fn launch(
        &mut self,
        directory: &Path,
        (tty, terminal): (&File, &Terminal),
        (arguments, selection): (&[OsString], Option<OsString>),
        child_changed: &mut tokio::signal::unix::Signal,
        lease: Option<(&ManagedTerminal, Option<&Claim>)>,
        language: Language,
    ) -> io::Result<ExitCode> {
        let Self {
            server,
            tui,
            running,
        } = self;
        let socket = directory.join("app.sock");
        let address = format!("unix://{}", socket.display());
        let deadline = Instant::now() + Duration::from_secs(10);
        let diagnostics = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join(SERVER_LOG))?;
        let Ok(child) = Command::new("codex")
            .args(["app-server", "--listen", &address])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(diagnostics)
            .kill_on_drop(true)
            .spawn()
        else {
            return app_server_exit(directory, STARTUP_LOG, None);
        };
        let child = server.insert(child);
        while !socket.exists() {
            let status = child.try_wait()?;
            let now = Instant::now();
            if status.is_some() || now >= deadline {
                return app_server_exit(directory, STARTUP_LOG, status);
            }
            sleep_until((now + Duration::from_millis(15)).min(deadline)).await;
        }
        let display = tui.insert(
            Command::new("codex")
                .args(["--remote", &address])
                .args(arguments)
                .stdin(tty.try_clone()?)
                .kill_on_drop(true)
                .spawn()?,
        );
        if let (Some(server), Some(tui)) = (child.id(), display.id()) {
            // A missing launch record prevents seating but does not end the TUI.
            let _ = azami_worker::claude::publish_native_codex(directory, server, tui, selection);
        }
        let display_pid = display
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw)
            .ok_or_else(|| io::Error::other("The Codex terminal process is unavailable"))?;
        let server_pid = child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw);
        let register = async {
            let (managed, claim) = lease?;
            let session = claim.map_or_else(uuid::Uuid::new_v4, |claim| claim.successor);
            managed.register_running(session, claim, server_pid?).await
        };
        tokio::pin!(register);
        let mut registered = false;
        loop {
            tokio::select! {
                biased;
                status = child.wait() => return app_server_exit(directory, RUNNING_LOG, Some(status?)),
                status = display.wait() => return status?.success().then_some(ExitCode::SUCCESS).ok_or_else(|| io::Error::other("The Codex terminal exited unsuccessfully")),
                result = &mut register, if !registered => {
                    registered = true;
                    *running = result;
                    if result.is_none() && let Some((parent, Some(claim))) = lease {
                        report_unseated(parent, claim, language).await;
                    }
                }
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
    }
}

async fn stop_children(
    mut tui: Option<tokio::process::Child>,
    mut server: Option<tokio::process::Child>,
    directory: &Path,
    terminal: &Terminal,
    owner_lost: bool,
) {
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
    }
}

fn app_server_exit(
    directory: &Path,
    log: &str,
    status: Option<ExitStatus>,
) -> io::Result<ExitCode> {
    std::fs::rename(directory.join(SERVER_LOG), directory.join(log))?;
    let code = status
        .and_then(|status| {
            status
                .code()
                .or_else(|| status.signal().map(|signal| 128 + signal))
        })
        .and_then(|code| u8::try_from(code).ok());
    Ok(ExitCode::from(code.unwrap_or(1)))
}

fn retain_diagnostic(directory: &Path) -> Option<(&'static str, Option<PathBuf>)> {
    [
        (STARTUP_LOG, "cli-error-codex-app-server-startup"),
        (RUNNING_LOG, "cli-error-codex-app-server-running"),
    ]
    .into_iter()
    .find_map(|(name, stage)| {
        let path = directory.join(name);
        if !std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
            return None;
        }
        let uid = nix::unistd::geteuid().as_raw();
        let saved = std::env::temp_dir().join(format!("azami-codex-{uid}-last.stderr.log"));
        Some((stage, std::fs::rename(path, &saved).ok().map(|()| saved)))
    })
}

fn launch_diagnostic(
    language: Language,
    status: ExitStatus,
    diagnostic: Option<(&str, Option<PathBuf>)>,
) -> String {
    let (key, path) = diagnostic.unwrap_or(("cli-error-codex-launch-exited", None));
    let render = |language| -> Result<String, CatalogError> {
        let catalog = azami_cli::product_catalog(language)?;
        let status = match (status.code(), status.signal(), language) {
            (Some(code), _, _) => catalog.render(
                "cli-codex-launch-exit-code",
                &[("code", MessageValue::Number(f64::from(code)))],
            )?,
            (_, _, Language::English) => status.to_string(),
            (_, Some(signal), _) => catalog.render(
                "cli-codex-launch-exit-signal",
                &[("signal", MessageValue::Number(f64::from(signal)))],
            )?,
            _ => catalog.render("cli-codex-launch-exit-unknown", &[])?,
        };
        let mut message = catalog.render(key, &[("status", MessageValue::Text(&status))])?;
        if let Some(path) = &path {
            let path = format!("{path:?}");
            message.push(' ');
            message.push_str(&catalog.render(
                "cli-codex-launch-diagnostic-path",
                &[("path", MessageValue::Text(&path))],
            )?);
        }
        Ok(message)
    };
    render(language)
        .or_else(|_| render(Language::English))
        .unwrap_or_else(|_| status.to_string())
}

fn remove_launch(directory: &Path) {
    for log in [STARTUP_LOG, RUNNING_LOG] {
        let _ = std::fs::remove_file(directory.join(log));
    }
    remove_listener(directory);
}

fn restore_tui_modes() {
    // An abruptly stopped TUI cannot turn off its input reporting modes.
    if let Ok(mut tty) = File::options().write(true).open("/dev/tty") {
        let _ = tty.write_all(b"\x1b[?2004l\x1b[?1004l\x1b[<u\x1b[?1049l\x1b[?25h");
    }
}

fn remove_listener(directory: &Path) {
    use std::os::unix::fs::FileTypeExt as _;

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
    codex_placement::remove_pin(directory);
    let _ = std::fs::remove_file(alias);
    let _ = std::fs::remove_file(directory.join(SERVER_LOG));
    let _ = std::fs::remove_dir(directory);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires systemd-tmpfiles"]
    fn tmpfiles_preserves_the_managed_codex_socket_alias() {
        let fixture = tempfile::tempdir_in("/var/tmp").unwrap();
        assert_tmpfiles_preserves_launch(fixture.path());
    }

    #[cfg(target_os = "linux")]
    fn assert_tmpfiles_preserves_launch(root: &Path) {
        use std::os::unix::{fs::symlink, net::UnixListener};

        let tree = root.join("launches");
        let config = root.join("fixture.conf");
        std::fs::create_dir(&tree).unwrap();
        std::fs::write(&config, format!("d {} - - - mM:0\n", tree.display())).unwrap();
        let clean = || {
            let result = std::process::Command::new("systemd-tmpfiles")
                .args(["--user", "--clean"])
                .arg(format!("--prefix={}", tree.display()))
                .arg(&config)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        };
        let endpoint = root.join("daemon.sock");
        let _server = UnixListener::bind(&endpoint).unwrap();
        for path in ["azami-codex", "azami-cn/azami-codex"] {
            let launch = tree.join(path);
            std::fs::create_dir_all(&launch).unwrap();
            let alias = launch.join("app.sock");
            symlink(&endpoint, &alias).unwrap();
            let lock = lock_launch_directory(&launch).unwrap();
            clean();
            assert_eq!(
                std::fs::read_link(&alias).ok().as_ref(),
                Some(&endpoint),
                "tmpfiles removed the live launch's alias: {path}"
            );
            UnixStream::connect(&alias).unwrap();
            drop(lock);
            clean();
            assert!(
                !alias.is_symlink(),
                "tmpfiles kept the released alias: {path}"
            );
        }
    }

    #[test]
    fn resume_intent_belongs_to_the_command_even_after_global_options() {
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        for (args, expected) in [
            (
                vec!["--profile", "work", "-c", "key=true", "resume", id],
                Some(id),
            ),
            (vec!["--profile=work", "resume", id], Some(id)),
            (vec!["--image", "fixture.png", "resume", id], None),
            (vec!["--approve-for-me", "resume", id], Some(id)),
            (vec!["resume", id], Some(id)),
            (vec!["--profile", "resume", id], None),
            (vec!["--", "resume", id], None),
            (vec!["prompt", "resume", id], None),
            (vec!["resume", "--last"], None),
        ] {
            let arguments = args.into_iter().map(OsString::from).collect::<Vec<_>>();
            assert_eq!(resume_session(&arguments), expected);
        }
    }

    #[test]
    fn fresh_arguments_keep_settings_without_replaying_conversation_or_input() {
        let original = [
            "resume",
            "--last",
            "old-thread",
            "--profile",
            "daily",
            "-mfast",
            "--sandbox=read-only",
            "-a",
            "on-request",
            "--cd",
            "/fixture",
            "--config=approval_policy='on-request'",
            "--no-alt-screen",
            "--image",
            "old.png",
            "old prompt",
            "--worktree",
            "--",
            "--model",
            "literal prompt",
        ];
        let expected = [
            "--profile",
            "daily",
            "-mfast",
            "--sandbox=read-only",
            "-a",
            "on-request",
            "--cd",
            "/fixture",
            "--config=approval_policy='on-request'",
            "--no-alt-screen",
        ];
        assert_eq!(
            fresh_arguments(original.map(OsString::from).into()),
            expected.map(OsString::from),
        );
    }
}
