//! Command-line definitions shared by the azami executable and its help.

mod catalog;
mod config;
mod failure;
mod formation;
pub mod formation_picker;
mod help;
mod output;
mod presentation;
mod seating_target;

use std::{
    ffi::{OsStr, OsString},
    net::IpAddr,
    path::{Path, PathBuf},
};

pub use azami_i18n::Language;
pub use catalog::product_catalog;
use clap::{Args, FromArgMatches, Parser, Subcommand};
pub use config::{ConfigCommand, LocalConfig, explain_config};
pub use failure::{Failure, FailureReport};
pub use formation::{
    AssignArgs, AssignmentReportsArgs, CloseArgs, InboxArgs, MemberArgs, ReportArgs, RunSubcommand,
    end_run, member_client, operator_client, write_member_status, write_run_end_result,
    write_run_status,
};
pub use output::{SuccessReport, write_json};

const JSON_OPTION: &str = "json";
const HOOK_RECEIPT_COMMAND: &str = "hook-receipt";

#[derive(Parser)]
#[command(
    name = "azami",
    version,
    about = "Coordinate coding agents in formations."
)]
struct Cli {
    /// Select the display language. Place this option immediately after azami.
    #[arg(long, value_name = "LANGUAGE")]
    lang: Option<OsString>,
    /// Write command results and diagnostics as JSON.
    #[arg(long = JSON_OPTION, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Give a Member work, read its reports, or close an Assignment.
    #[command(subcommand_negates_reqs = true)]
    Assign(AssignmentCommand),
    /// Record progress or a result for an Assignment.
    Report(ReportArgs),
    /// Read a page of incoming Assignment notices.
    Inbox(InboxArgs),
    /// Run the central server.
    Server {
        /// Read server settings from this TOML file.
        #[arg(long, global = true)]
        config: Option<PathBuf>,
        /// Override the configured API listener address.
        #[arg(long)]
        listen: Option<String>,
        /// Override the API bind address while preserving the configured port.
        #[arg(long, conflicts_with = "listen")]
        bind_address: Option<IpAddr>,
        /// Check the loopback readiness endpoint and exit.
        #[arg(long, conflicts_with_all = ["listen", "bind_address"])]
        check_ready: bool,
        #[command(subcommand)]
        action: Option<ServerCommand>,
    },
    /// Manage a Run.
    Run {
        #[command(subcommand)]
        action: formation::RunSubcommand,
    },
    /// Inspect the current state of a Run.
    Status {
        /// Select the Run by its ID.
        #[arg(long)]
        run: String,
        /// Select a Member context verified by the local Worker.
        #[arg(long)]
        as_member: Option<String>,
    },
    /// Inspect shared configuration.
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },
    /// Run the enrolled Node Worker.
    Worker {
        /// Read Worker deployment settings from this TOML file.
        #[arg(long = "config", id = "worker_config")]
        config: Option<PathBuf>,
        #[command(subcommand)]
        action: Option<WorkerCommand>,
    },
    /// Install local agent integrations.
    Install {
        #[command(subcommand)]
        target: InstallTarget,
    },
    #[command(name = HOOK_RECEIPT_COMMAND, hide = true)]
    HookReceipt,
}

#[derive(Args)]
pub struct AssignmentCommand {
    #[command(flatten)]
    pub create: Option<AssignArgs>,
    #[command(subcommand)]
    pub action: Option<AssignSubcommand>,
}

#[derive(Subcommand)]
pub enum AssignSubcommand {
    /// Accept the result and close an Assignment.
    Close(CloseArgs),
    /// Read one page of reports for an Assignment.
    Reports(AssignmentReportsArgs),
}

#[derive(Subcommand)]
pub enum InstallTarget {
    /// Install delivery receipt hooks for Claude Code and Codex.
    Hooks,
}

#[derive(Subcommand)]
pub enum ServerCommand {
    /// Apply pending ledger migrations using the server's database settings.
    Migrate,
}

#[derive(Subcommand)]
pub enum WorkerCommand {
    /// Join a server using a one-time pairing input read from standard input.
    Join { server: String },
    /// Issue a one-time pairing input as an Operator, authenticated via standard input.
    Pairing { server: String },
    /// Revoke a Worker as an Operator, authenticated via standard input.
    Revoke { server: String, node: String },
}

/// The presentation language and command selected for one invocation.
pub struct ParsedInvocation {
    pub language: Language,
    /// The explicit display preference before normalization.
    pub language_option: Option<OsString>,
    pub json: bool,
    /// Help and version output is printed during parsing and has no command.
    pub command: Result<Option<Command>, Failure>,
}

/// Resolve presentation before parsing, independently of operational settings.
pub fn parse() -> ParsedInvocation {
    let args: Vec<_> = std::env::args_os().collect();
    parse_invocation(args)
}

/// Identify the private receipt entry point before clap can emit output.
pub fn hook_receipt_invocation() -> Option<bool> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (language, args) = leading_language(&args);
    let (leading_json, args) = match args {
        [flag, rest @ ..] if flag == "--json" => (true, rest),
        _ => (false, args),
    };
    let [command, flags @ ..] = args else {
        return None;
    };
    if command != HOOK_RECEIPT_COMMAND {
        return None;
    }
    Some(
        language.is_ok()
            && (flags.is_empty() || (!leading_json && matches!(flags, [flag] if flag == "--json"))),
    )
}

fn parse_invocation(args: Vec<OsString>) -> ParsedInvocation {
    let (flag, remaining) = leading_language(args.get(1..).unwrap_or_default());
    let language = presentation::language(flag.as_ref().ok().copied().flatten());
    let mut options = remaining.iter().take_while(|arg| *arg != "--");
    let misplaced = options
        .clone()
        .any(|arg| arg == "--lang" || arg.as_encoded_bytes().starts_with(b"--lang="));
    let parsed = (flag.is_ok() && !misplaced).then(|| {
        help::command(language)
            .try_get_matches_from(&args)
            .and_then(|matches| Cli::from_arg_matches(&matches))
    });
    let (json, command) = match parsed {
        Some(Ok(cli)) => (cli.json, validate_command(cli.command).map(Some)),
        Some(Err(output)) if !output.use_stderr() => {
            let _ = output.print();
            (false, Ok(None))
        }
        _ => {
            // clap cannot return matches for an invalid command. Recover only the output mode.
            let json = options.any(|arg| {
                arg.as_encoded_bytes().strip_prefix(b"--") == Some(JSON_OPTION.as_bytes())
            });
            (json, Err(Failure::InvalidArguments))
        }
    };
    ParsedInvocation {
        language,
        language_option: flag.ok().flatten().map(OsStr::to_os_string),
        json,
        command,
    }
}

fn leading_language(args: &[OsString]) -> (Result<Option<&OsStr>, Failure>, &[OsString]) {
    match args {
        [arg, value, rest @ ..]
            if arg == "--lang" && !value.as_encoded_bytes().starts_with(b"-") =>
        {
            (Ok(Some(value.as_os_str())), rest)
        }
        [arg, rest @ ..] if arg == "--lang" => (Err(Failure::InvalidArguments), rest),
        [arg, rest @ ..] if arg.as_encoded_bytes().starts_with(b"--lang=") => {
            // Configuration treats a non-Unicode preference as unavailable.
            let value = arg
                .to_str()
                .map_or(arg.as_os_str(), |arg| OsStr::new(&arg["--lang=".len()..]));
            (Ok(Some(value)), rest)
        }
        _ => (Ok(None), args),
    }
}

fn validate_command(command: Command) -> Result<Command, Failure> {
    if matches!(
        command,
        Command::Server {
            check_ready: true,
            action: Some(ServerCommand::Migrate),
            ..
        }
    ) {
        return Err(Failure::InvalidMigrationOptions);
    }
    if let Command::Assign(AssignmentCommand { create, action }) = &command
        && create.is_some() == action.is_some()
    {
        return Err(Failure::InvalidArguments);
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formation_assignment_commands_keep_raw_binding_out_of_arguments() {
        let cases: &[&[&str]] = &[
            &[
                "assign",
                "close",
                "assignment-1",
                "--run",
                "run-1",
                "--as-member",
                "lead",
                "--command-id",
                "close-1",
            ],
            &[
                "assign",
                "--run",
                "run-1",
                "--as-member",
                "lead",
                "--member",
                "reviewer",
                "--summary",
                "Review",
                "--acceptance",
                "Pass",
            ],
            &[
                "report",
                "--run",
                "run-1",
                "--as-member",
                "reviewer",
                "--assignment",
                "assignment-1",
                "--kind",
                "result",
            ],
            &[
                "inbox",
                "--run",
                "run-1",
                "--as-member",
                "reviewer",
                "--after",
                "7",
            ],
            &["status", "--run", "run-1", "--as-member", "reviewer"],
        ];
        for args in cases {
            let argv = std::iter::once("azami").chain(args.iter().copied());
            assert!(Cli::try_parse_from(argv.clone()).is_ok(), "{args:?}");
            for option in ["--pane", "--session", "--binding-revision"] {
                assert!(Cli::try_parse_from(argv.clone().chain([option, "raw"])).is_err());
            }
        }
    }

    #[test]
    fn assignment_creation_group_covers_every_creation_argument() {
        use std::collections::BTreeSet;

        let command = AssignArgs::augment_args(clap::Command::new("assign"));
        let group = command
            .get_groups()
            .find(|group| Some(group.get_id().clone()) == AssignArgs::group_id())
            .unwrap();
        assert_eq!(
            group.get_args().collect::<BTreeSet<_>>(),
            command.get_arguments().map(clap::Arg::get_id).collect(),
        );
    }

    #[test]
    fn assignment_cli_routes_only_one_intent() {
        let close = [
            "close",
            "assignment-1",
            "--run",
            "run-1",
            "--as-member",
            "lead",
        ];
        let create = [
            "--run",
            "run-1",
            "--as-member",
            "lead",
            "--member",
            "reviewer",
            "--summary",
            "Review",
            "--acceptance",
            "Pass",
        ];
        for (prefix, args) in [
            (&["azami", "--json", "assign"][..], &close[..]),
            (&["azami", "assign", "--json"][..], &close[..]),
            (&["azami", "assign"][..], &create[..]),
        ] {
            let invocation = Cli::try_parse_from(prefix.iter().chain(args).copied()).unwrap();
            let Command::Assign(AssignmentCommand { create, action }) = invocation.command else {
                panic!("expected assign for {prefix:?} {args:?}");
            };
            assert_ne!(
                create.is_some(),
                action.is_some(),
                "{prefix:?} {args:?}, create={}, close={}",
                create.is_some(),
                action.is_some()
            );
        }
        let mixed = ["azami", "assign"]
            .into_iter()
            .chain(create)
            .chain(close)
            .map(OsString::from)
            .collect();
        assert!(parse_invocation(mixed).command.is_err());
        let empty = ["azami", "assign"]
            .into_iter()
            .map(OsString::from)
            .collect();
        assert!(parse_invocation(empty).command.is_err());
        for args in [
            &[
                "close",
                "assignment-1",
                "--run",
                "run-1",
                "--as-member",
                "lead",
            ][..],
            &["assign", "close", "--run", "run-1", "--as-member", "lead"][..],
            &["assign", "--run", "run-1", "--as-member", "lead"][..],
            &[
                "assign",
                "--summary",
                "Review",
                "close",
                "assignment-1",
                "--run",
                "run-1",
                "--as-member",
                "lead",
            ][..],
        ] {
            assert!(
                Cli::try_parse_from(std::iter::once("azami").chain(args.iter().copied())).is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn json_output_survives_a_command_parse_failure() {
        for args in [
            &["azami", "--lang", "ja", "--json", "unknown"][..],
            &["azami", "--lang=ja", "unknown", "--json"][..],
        ] {
            let invocation = parse_invocation(args.iter().map(OsString::from).collect());
            assert_eq!(invocation.language, Language::Japanese);
            assert!(invocation.json);
            assert!(matches!(invocation.command, Err(Failure::InvalidArguments)));
        }
    }
}

const LEGACY_RECEIPT_HOOK: &str = "azami hook-receipt";

fn receipt_hook_command(executable: &Path) -> Result<String, Failure> {
    let path = executable.to_str().ok_or(Failure::HookInstallFailed)?;
    // A provider may start with a different PATH. The shell also keeps the
    // prompt flowing if the executable was moved or can no longer start.
    let quoted = path.replace('\'', "'\\''");
    Ok(format!(
        "'{quoted}' {HOOK_RECEIPT_COMMAND} >/dev/null 2>&1 || :"
    ))
}

fn is_receipt_hook(command: &str) -> bool {
    command == LEGACY_RECEIPT_HOOK
        || (command.starts_with("'/") && command.ends_with("' hook-receipt >/dev/null 2>&1 || :"))
}

/// Register the Azami receipt handler in the two provider user files.
pub fn install_agent_hooks() -> Result<(), Failure> {
    let config_home = |variable: &str, fallback: &str| {
        std::env::var_os(variable)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|home| home.join(fallback)))
            .filter(|path| path.is_absolute())
            .ok_or(Failure::HookInstallFailed)
    };
    let claude = config_home("CLAUDE_CONFIG_DIR", ".claude")?.join("settings.json");
    let codex = config_home("CODEX_HOME", ".codex")?.join("hooks.json");
    let executable = std::env::current_exe().map_err(|_| Failure::HookInstallFailed)?;
    let command = receipt_hook_command(&executable)?;
    install_hook_files(&claude, &codex, &command, persist_hook_install)
}

fn install_hook_files(
    claude: &std::path::Path,
    codex: &std::path::Path,
    command: &str,
    mut persist: impl FnMut(&std::path::Path, Option<&[u8]>, &[u8]) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let claude_change = prepare_hook_install(claude, command)?;
    let codex_change = prepare_hook_install(codex, command)?;
    if let Some((original, content)) = claude_change {
        persist(claude, original.as_deref(), &content)?;
    }
    if let Some((original, content)) = codex_change {
        persist(codex, original.as_deref(), &content)
            .map_err(|_| Failure::CodexHookInstallFailedAfterClaude)?;
    }
    Ok(())
}

#[cfg(test)]
mod hook_install_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn generated_hook_quotes_its_path_and_tolerates_a_missing_binary() {
        use std::{os::unix::fs::PermissionsExt as _, process::Command};

        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("Azami's binary");
        std::fs::write(
            &executable,
            "#!/bin/sh\n[ \"$#:$1\" = 1:hook-receipt ] && : > invoked\necho diagnostic >&2\nexit 2\n",
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let command = receipt_hook_command(&executable).unwrap();
        let run = || {
            let output = Command::new("/bin/sh")
                .args(["-c", &command])
                .current_dir(directory.path())
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(
                output.stdout.is_empty() && output.stderr.is_empty(),
                "{output:?}"
            );
        };
        run();
        assert!(directory.path().join("invoked").is_file());
        std::fs::remove_file(&executable).unwrap();
        run();
    }

    #[test]
    fn hook_install_reports_partial_failure() {
        let directory = tempfile::tempdir().unwrap();
        let claude = directory.path().join("claude/settings.json");
        let codex = directory.path().join("codex/hooks.json");
        let command = receipt_hook_command(Path::new("/opt/azami")).unwrap();
        let error = install_hook_files(&claude, &codex, &command, |path, original, content| {
            if path == codex {
                return Err(Failure::HookInstallFailed);
            }
            persist_hook_install(path, original, content)
        })
        .unwrap_err();

        assert!(std::fs::read_to_string(&claude).unwrap().contains(&command));
        assert!(!codex.exists());
        let english = error.report();
        assert_eq!(english.code, "hook_install_failed");
        assert_eq!(english.exit_code, 1);
        assert_eq!(
            english.message,
            "The Claude Code hook is configured. The Codex hook could not be installed."
        );
        assert_eq!(
            error.terminal_report(Language::Japanese).message,
            "Claude Code のフックは設定済みです。Codex のフックはインストールできませんでした。"
        );

        install_hook_files(&claude, &codex, &command, persist_hook_install).unwrap();
        assert_eq!(
            std::fs::read_to_string(&claude)
                .unwrap()
                .matches(&command)
                .count(),
            1
        );
        assert!(std::fs::read_to_string(&codex).unwrap().contains(&command));
    }
}

fn read_hook_settings(path: &std::path::Path) -> Result<Option<Vec<u8>>, Failure> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => std::fs::read(path)
            .map(Some)
            .map_err(|_| Failure::HookInstallFailed),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(Failure::HookInstallFailed),
    }
}

type HookInstallChange = Option<(Option<Vec<u8>>, Vec<u8>)>;

fn prepare_hook_install(path: &Path, command: &str) -> Result<HookInstallChange, Failure> {
    use serde_json::{Map, Value, json};

    let original = read_hook_settings(path)?;
    let mut settings: Value = match &original {
        Some(bytes) => serde_json::from_slice(bytes).map_err(|_| Failure::HookInstallFailed)?,
        None => Value::Object(Map::new()),
    };
    let groups = settings
        .as_object_mut()
        .ok_or(Failure::HookInstallFailed)?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(Failure::HookInstallFailed)?
        .entry("UserPromptSubmit")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or(Failure::HookInstallFailed)?;
    let mut found = false;
    let mut changed = false;
    for group in groups.iter_mut().filter(|group| {
        group
            .get("matcher")
            .is_none_or(|matcher| matches!(matcher.as_str(), Some("" | "*")))
    }) {
        for handler in group
            .get_mut("hooks")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let existing = handler.get("command").and_then(Value::as_str);
            if handler.get("type").and_then(Value::as_str) == Some("command")
                && existing.is_some_and(is_receipt_hook)
            {
                found = true;
                if existing != Some(command) {
                    handler["command"] = json!(command);
                    changed = true;
                }
            }
        }
    }
    if !found {
        groups.push(json!({
            "hooks": [{"type": "command", "command": command, "timeout": 1}]
        }));
    } else if !changed {
        return Ok(None);
    }
    let mut output =
        serde_json::to_vec_pretty(&settings).map_err(|_| Failure::HookInstallFailed)?;
    output.push(b'\n');
    Ok(Some((original, output)))
}

fn persist_hook_install(
    path: &std::path::Path,
    original: Option<&[u8]>,
    content: &[u8],
) -> Result<(), Failure> {
    use std::io::Write as _;

    let run = || -> std::io::Result<()> {
        let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(parent)?;
        let mut pending = tempfile::NamedTempFile::new_in(parent)?;
        pending.write_all(content)?;
        if original.is_some() {
            pending
                .as_file()
                .set_permissions(std::fs::symlink_metadata(path)?.permissions())?;
        }
        pending.as_file().sync_all()?;
        if read_hook_settings(path)
            .map_err(std::io::Error::other)?
            .as_deref()
            != original
        {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        if original.is_some() {
            pending.persist(path)?;
        } else {
            pending.persist_noclobber(path)?;
        }
        Ok(())
    };
    run().map_err(|_| Failure::HookInstallFailed)
}

/// Provider input for one prompt hook invocation.
pub struct HookSubmission {
    pub session_id: String,
    pub prompt: String,
}

/// Return the observed prompt and session for the acceptance event alone.
pub fn read_hook_submission(input: impl std::io::Read) -> Option<HookSubmission> {
    #[derive(serde::Deserialize)]
    struct Event {
        hook_event_name: String,
        session_id: String,
        prompt: String,
    }

    let event: Event = serde_json::from_reader(std::io::BufReader::new(input)).ok()?;
    if event.hook_event_name != "UserPromptSubmit" || event.session_id.trim().is_empty() {
        return None;
    }
    Some(HookSubmission {
        session_id: event.session_id,
        prompt: event.prompt,
    })
}

#[cfg(test)]
mod receipt_hook_input_tests {
    use super::read_hook_submission;

    #[test]
    fn reads_only_the_prompt_submission_event() {
        let json = r#"{"hook_event_name":"UserPromptSubmit","session_id":"observed","prompt":"a\r\nb","transcript_path":"ignored"}"#;
        let submission = read_hook_submission(json.as_bytes()).unwrap();
        assert_eq!(submission.session_id, "observed");
        assert_eq!(submission.prompt, "a\r\nb");
        assert!(
            read_hook_submission(json.replace("UserPromptSubmit", "Stop").as_bytes()).is_none()
        );
        assert!(read_hook_submission(json.replace("observed", " ").as_bytes()).is_none());
        assert!(read_hook_submission(&b"not json"[..]).is_none());
    }
}
