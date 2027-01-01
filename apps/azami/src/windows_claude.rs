//! Start Claude Code from a Windows terminal and confirm its first conversation.

use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read as _},
    path::{Path, PathBuf},
};

use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _},
    time::timeout,
};
use uuid::Uuid;

use crate::claude_start::{FRAME_BUDGET, launch_session};

#[cfg(windows)]
mod launcher;

/// Where npm keeps the executable, next to the `claude.cmd` it puts on `PATH`.
const NPM_EXECUTABLE: &str = "node_modules/@anthropic-ai/claude-code/bin/claude.exe";

#[derive(Debug, thiserror::Error)]
enum LaunchError {
    #[error("Claude Code was not found on PATH")]
    NotFound,
    /// npm leaves a text placeholder when it did not run the package's install script.
    #[error("the Claude Code installation at {} is incomplete", .0.display())]
    Incomplete(PathBuf),
    #[cfg(windows)]
    #[error("Claude Code could not be started")]
    Io(#[from] io::Error),
}

/// Find the Claude Code executable that a shell would start from this search path.
fn claude_executable(search_path: &OsStr) -> Result<PathBuf, LaunchError> {
    for directory in std::env::split_paths(search_path).filter(|path| path.is_absolute()) {
        let executable = if directory.join("claude.exe").is_file() {
            directory.join("claude.exe")
        } else if directory.join("claude.cmd").is_file() {
            directory.join(NPM_EXECUTABLE)
        } else {
            continue;
        };
        return if is_windows_executable(&executable) {
            Ok(executable)
        } else {
            Err(LaunchError::Incomplete(executable))
        };
    }
    Err(LaunchError::NotFound)
}

fn is_windows_executable(path: &Path) -> bool {
    let mut magic = [0; 2];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|()| magic == *b"MZ")
}

/// Ask Claude Code to report its first conversation to this launch only.
///
/// Claude Code adds these settings to the user's own and runs each distinct hook once.
/// The exec form starts Azami without a shell.
fn launch_settings(azami: &str, arguments: &[&str], pipe: &str) -> String {
    let arguments: Vec<_> = arguments.iter().chain([&pipe]).collect();
    serde_json::json!({
        "hooks": {"SessionStart": [{
            "matcher": azami_cli::CLAUDE_LAUNCH_START_MATCHER,
            "hooks": [{"type": "command", "command": azami, "args": arguments}],
        }]}
    })
    .to_string()
}

fn launch_arguments(conversation: Uuid, settings: String) -> [String; 4] {
    [
        "--session-id".into(),
        conversation.to_string(),
        "--settings".into(),
        settings,
    ]
}

/// Report a start hook's conversation and wait until the launcher has checked it.
///
/// The launcher reads this process's ancestry, so the process must outlive the check.
async fn report_conversation<S>(mut launcher: S, input: &[u8]) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let Some(conversation) = launch_session(input) else {
        return Ok(());
    };
    timeout(FRAME_BUDGET, async {
        launcher.write_all(conversation.as_bytes()).await?;
        launcher.read_u8().await.map(drop)
    })
    .await?
}

/// Wait for the launched Claude Code to report the conversation this launch chose.
///
/// The user can read the folder trust dialog for as long as they like, and no hook runs
/// until they answer. The caller ends this wait when Claude Code exits. `accept` returns a
/// connected hook and the launch it descends from.
async fn conversation_started<S, L>(
    mut accept: impl AsyncFnMut() -> io::Result<(S, Option<L>)>,
    launch: &L,
    conversation: Uuid,
) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    L: Eq,
{
    let conversation = conversation.to_string();
    loop {
        let (mut hook, Some(observed)) = accept().await? else {
            continue;
        };
        let mut reported = [0; 36];
        if !matches!(
            timeout(FRAME_BUDGET, hook.read_exact(&mut reported)).await,
            Ok(Ok(_))
        ) {
            continue;
        }
        if std::str::from_utf8(&reported).is_ok_and(|reported| {
            azami_worker::matches_claude_session(launch, &observed, &conversation, reported)
        }) {
            // The report is already verified, even if its hook has just stopped waiting.
            let _ = hook.write_u8(1).await;
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude_start::HOOK;
    use std::fs;

    const EXECUTABLE: &[u8] = b"MZ fixture";
    const PLACEHOLDER: &[u8] = b"echo \"Error: claude native binary not installed.\" >&2\n";

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn search(directories: &[&Path]) -> Result<PathBuf, LaunchError> {
        claude_executable(&std::env::join_paths(directories).unwrap())
    }

    #[test]
    fn an_npm_launcher_resolves_to_the_executable_beside_it() {
        let directory = tempfile::tempdir().unwrap();
        let npm = directory.path().join("npm");
        write(&npm.join("claude.cmd"), b"@ECHO off");
        write(&npm.join(NPM_EXECUTABLE), EXECUTABLE);
        assert_eq!(search(&[&npm]).unwrap(), npm.join(NPM_EXECUTABLE));
    }

    #[test]
    fn the_first_installation_on_the_search_path_is_started() {
        let directory = tempfile::tempdir().unwrap();
        let empty = directory.path().join("empty");
        let native = directory.path().join("native");
        let npm = directory.path().join("npm");
        write(&native.join("claude.exe"), EXECUTABLE);
        write(&npm.join("claude.cmd"), b"@ECHO off");
        write(&npm.join(NPM_EXECUTABLE), EXECUTABLE);
        assert_eq!(
            search(&[&empty, &native, &npm]).unwrap(),
            native.join("claude.exe")
        );
        assert_eq!(search(&[&npm, &native]).unwrap(), npm.join(NPM_EXECUTABLE));
    }

    #[test]
    fn a_missing_or_incomplete_installation_is_explained() {
        let directory = tempfile::tempdir().unwrap();
        let npm = directory.path().join("npm");
        fs::create_dir(&npm).unwrap();
        assert!(matches!(search(&[&npm]), Err(LaunchError::NotFound)));

        write(&npm.join("claude.cmd"), b"@ECHO off");
        let executable = npm.join(NPM_EXECUTABLE);
        assert!(matches!(
            search(&[&npm]),
            Err(LaunchError::Incomplete(path)) if path == executable
        ));
        write(&executable, PLACEHOLDER);
        assert!(matches!(
            search(&[&npm]),
            Err(LaunchError::Incomplete(path)) if path == executable
        ));
    }

    #[test]
    fn a_program_in_the_working_folder_is_not_started() {
        // An empty search entry means the working folder, which a repository controls.
        assert!(matches!(
            claude_executable(OsStr::new("")),
            Err(LaunchError::NotFound)
        ));
        let relative = tempfile::tempdir_in(".").unwrap();
        write(&relative.path().join("claude.exe"), EXECUTABLE);
        let name = Path::new(relative.path().file_name().unwrap());
        assert!(matches!(search(&[name]), Err(LaunchError::NotFound)));
    }

    #[test]
    fn launch_settings_add_only_an_exec_form_start_hook() {
        let azami = r"C:\Program Files\Azami\azami.exe";
        let pipe = r"\\.\pipe\azami-claude-fixture";
        let settings: serde_json::Value =
            serde_json::from_str(&launch_settings(azami, &[HOOK], pipe)).unwrap();
        assert_eq!(
            settings,
            serde_json::json!({
                "hooks": {"SessionStart": [{
                    "matcher": "startup|resume",
                    "hooks": [{"type": "command", "command": azami, "args": [HOOK, pipe]}],
                }]}
            })
        );
    }

    #[test]
    fn claude_starts_with_the_conversation_and_settings_of_this_launch() {
        let conversation = Uuid::new_v4();
        assert_eq!(
            launch_arguments(conversation, "{}".into()),
            [
                "--session-id",
                &conversation.to_string(),
                "--settings",
                "{}"
            ]
        );
    }

    /// A launch the operating system confirmed, and one it did not.
    const LAUNCHED: u32 = 42;
    const NEIGHBOR: u32 = 43;

    fn start_hook(conversation: Uuid) -> Vec<u8> {
        serde_json::json!({
            "hook_event_name": "SessionStart",
            "source": "startup",
            "session_id": conversation.to_string(),
        })
        .to_string()
        .into_bytes()
    }

    type Report = (tokio::io::DuplexStream, Option<u32>);

    /// Send a complete hook report from a process of the given launch.
    async fn report(
        reports: &tokio::sync::mpsc::UnboundedSender<Report>,
        launch: Option<u32>,
        conversation: Uuid,
    ) -> io::Result<()> {
        let (hook, launcher) = tokio::io::duplex(64);
        reports.send((launcher, launch)).unwrap();
        report_conversation(hook, &start_hook(conversation)).await
    }

    /// Run a launcher that waits for the conversation while `reporting` sends reports.
    async fn while_waiting(
        conversation: Uuid,
        reporting: impl AsyncFnOnce(tokio::sync::mpsc::UnboundedSender<Report>),
    ) {
        let (reports, mut received) = tokio::sync::mpsc::unbounded_channel::<Report>();
        let accept = async || {
            received
                .recv()
                .await
                .ok_or(io::ErrorKind::BrokenPipe.into())
        };
        let (started, ()) = tokio::join!(
            conversation_started(accept, &LAUNCHED, conversation),
            reporting(reports)
        );
        started.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_report_leaves_the_launch_able_to_start() {
        let conversation = Uuid::new_v4();
        for (launch, reported) in [
            (Some(NEIGHBOR), conversation),
            (None, conversation),
            (Some(LAUNCHED), Uuid::new_v4()),
        ] {
            while_waiting(conversation, async |reports| {
                assert!(report(&reports, launch, reported).await.is_err());
                report(&reports, Some(LAUNCHED), conversation)
                    .await
                    .unwrap();
            })
            .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_connection_does_not_hold_back_the_next_report() {
        let conversation = Uuid::new_v4();
        while_waiting(conversation, async |reports| {
            let (_silent, launcher) = tokio::io::duplex(64);
            reports.send((launcher, Some(LAUNCHED))).unwrap();
            tokio::time::sleep(FRAME_BUDGET * 2).await;
            report(&reports, Some(LAUNCHED), conversation)
                .await
                .unwrap();
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_report_after_a_long_trust_decision_still_starts() {
        let conversation = Uuid::new_v4();
        while_waiting(conversation, async |reports| {
            tokio::time::sleep(std::time::Duration::from_hours(1)).await;
            report(&reports, Some(LAUNCHED), conversation)
                .await
                .unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn a_conversation_that_is_not_a_launch_is_not_reported() {
        let (hook, mut launcher) = tokio::io::duplex(64);
        let cleared = serde_json::json!({
            "hook_event_name": "SessionStart",
            "source": "clear",
            "session_id": Uuid::new_v4().to_string(),
        });
        report_conversation(hook, cleared.to_string().as_bytes())
            .await
            .unwrap();
        let mut received = Vec::new();
        launcher.read_to_end(&mut received).await.unwrap();
        assert!(received.is_empty());
    }
}
