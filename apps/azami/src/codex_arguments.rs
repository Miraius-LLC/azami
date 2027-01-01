//! Arguments a managed launch gives its dedicated Codex server and terminal.
//!
//! Keep this module free of operating system calls so every platform runs its tests.

use std::ffi::{OsStr, OsString};

/// Whether the caller tries to choose the server that Azami starts for the launch.
pub(crate) fn selects_server(arguments: &[OsString]) -> bool {
    arguments.iter().any(|argument| {
        let argument = argument.to_string_lossy();
        argument == "--remote" || argument.starts_with("--remote=") || argument == "--no-daemon"
    })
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

/// Repeat the caller's configuration overrides for the dedicated server.
pub(crate) fn server_config_arguments(arguments: &[OsString]) -> Vec<&OsStr> {
    let mut flags = Vec::new();
    let mut arguments = arguments.iter().take_while(|argument| *argument != "--");
    while let Some(argument) = arguments.next() {
        let value = match argument.to_str() {
            Some("-c" | "--config") => arguments.next().map(OsString::as_os_str),
            Some(argument) => argument
                .strip_prefix("--config=")
                .or_else(|| {
                    argument
                        .strip_prefix("-c=")
                        .or_else(|| argument.strip_prefix("-c"))
                })
                .map(OsStr::new),
            None => None,
        };
        if let Some(value) = value {
            flags.extend([OsStr::new("-c"), value]);
        }
    }
    flags
}

/// Keep one of the window's variables in the commands Codex runs.
pub(crate) fn caller_environment_override(key: &str, value: String) -> [String; 2] {
    [
        "-c".into(),
        format!(
            "shell_environment_policy.set.{key}={}",
            toml::Value::String(value)
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_launch_may_choose_the_codex_server() {
        for (argument, selects) in [
            ("--remote", true),
            ("--remote=unix:///tmp/other.sock", true),
            ("--no-daemon", true),
            ("--remote-auth-token-env", false),
            ("resume", false),
        ] {
            assert_eq!(selects_server(&[argument.into()]), selects, "{argument}");
        }
    }

    #[test]
    fn caller_environment_override_round_trips_window_value() {
        let value = r#"/tmp/window "quoted"\socket"#;
        let [flag, assignment] = caller_environment_override("XDG_RUNTIME_DIR", value.into());
        assert_eq!(flag, "-c");
        let table = assignment.parse::<toml::Table>().unwrap();
        assert_eq!(
            table["shell_environment_policy"]["set"]["XDG_RUNTIME_DIR"].as_str(),
            Some(value)
        );
    }

    #[test]
    fn dedicated_server_receives_overrides_in_order_and_ignores_positional_text() {
        let arguments = [
            "-c",
            "model=first",
            "--config=model=second",
            "-cmodel=third",
            "resume",
            "session",
            "--config",
            "model=fourth",
            "--",
            "-capproval_policy=never",
        ]
        .map(OsString::from);
        assert_eq!(
            server_config_arguments(&arguments),
            [
                "-c",
                "model=first",
                "-c",
                "model=second",
                "-c",
                "model=third",
                "-c",
                "model=fourth",
            ]
        );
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
}
