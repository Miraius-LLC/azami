//! Start Claude Code from a Windows terminal and confirm its first conversation.

use std::{
    ffi::OsStr,
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
};

use uuid::Uuid;

const HOOK: &str = "--azami-managed-claude-start";

/// Where npm keeps the executable, next to the `claude.cmd` it puts on `PATH`.
const NPM_EXECUTABLE: &str = "node_modules/@anthropic-ai/claude-code/bin/claude.exe";

#[derive(Debug, thiserror::Error)]
enum LaunchError {
    #[error("Claude Code was not found on PATH")]
    NotFound,
    /// npm leaves a text placeholder when it did not run the package's install script.
    #[error("the Claude Code installation at {} is incomplete", .0.display())]
    Incomplete(PathBuf),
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
fn launch_settings(azami: &str, pipe: &str) -> String {
    serde_json::json!({
        "hooks": {"SessionStart": [{
            "matcher": azami_cli::CLAUDE_LAUNCH_START_MATCHER,
            "hooks": [{"type": "command", "command": azami, "args": [HOOK, pipe]}],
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

#[cfg(test)]
mod tests {
    use super::*;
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
            serde_json::from_str(&launch_settings(azami, pipe)).unwrap();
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
}
