//! Command-line definitions shared by the azami executable and its help.

mod catalog;
mod config;
mod diagnostics;
mod failure;
mod formation;
pub mod formation_picker;
mod help;
mod hook_settings;
mod output;
mod pane_readiness;
mod presentation;
mod seating_target;
mod worker_pairing;
mod worker_running;

use std::{
    ffi::{OsStr, OsString},
    net::IpAddr,
    path::PathBuf,
};

pub use azami_i18n::Language;
pub use catalog::product_catalog;
use clap::{Args, FromArgMatches, Parser, Subcommand};
pub use config::{ConfigCommand, LocalConfig, explain_config};
pub use diagnostics::{Diagnostic, DiagnosticReason, ParseDiagnostic};
pub use failure::{Failure, FailureReport, ServiceFailure};
pub use formation::{
    AssignArgs, AssignmentReportsArgs, CancelArgs, CloseArgs, InboxArgs, MemberArgs, ReportArgs,
    RunSubcommand, end_run, member_client, operator_client, write_member_status,
    write_run_end_result, write_run_status,
};
pub use hook_settings::HookSettingsResult;
pub use output::{SuccessReport, service_message, write_json};
pub use worker_pairing::{worker_join_prompt, write_worker_pairing};
pub use worker_running::{
    WorkerDisplay, WorkerDisplayEvent, WorkerNotice, worker_notices_enabled, write_worker_notice,
};

/// Identity embedded at compilation; source state covers build inputs only.
pub mod build_identity {
    include!(concat!(env!("OUT_DIR"), "/build_identity.rs"));
}

const JSON_OPTION: &str = "json";
const HOOK_RECEIPT_COMMAND: &str = "hook-receipt";

/// Quote one literal argument for a POSIX shell command.
pub fn quote_shell_word(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[derive(Parser)]
#[command(
    name = "azami",
    version = build_identity::DISPLAY_VERSION,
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
    /// Remove local agent integrations.
    Uninstall {
        #[command(subcommand)]
        target: UninstallTarget,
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
    /// Cancel an open Assignment and record the reason.
    Cancel(CancelArgs),
    /// Read one page of reports for an Assignment.
    Reports(AssignmentReportsArgs),
}

#[derive(Subcommand)]
pub enum InstallTarget {
    /// Install delivery receipt hooks for Claude Code and Codex.
    Hooks,
}

#[derive(Subcommand)]
pub enum UninstallTarget {
    /// Remove Azami delivery receipt hooks for Claude Code and Codex.
    Hooks,
}

#[derive(Subcommand)]
pub enum ServerCommand {
    /// Apply pending ledger migrations using the server's database settings.
    Migrate,
}

#[derive(Subcommand)]
pub enum WorkerCommand {
    /// Start the enrolled Worker at login in this user session.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Install {
        /// Preserve this executable entry for future restarts.
        #[arg(long)]
        executable: Option<PathBuf>,
        /// Use this absolute directory for the service process.
        #[arg(long)]
        working_directory: Option<PathBuf>,
    },
    /// Inspect the owned login service, its process, and logs.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Status,
    /// Gracefully stop and restart the owned login service.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Restart,
    /// Remove the owned login service, retaining enrollment and logs.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Uninstall,
    /// Join a server using a one-time pairing input read from standard input.
    Join { server: String },
    /// Restore the server origin using the saved Worker credential.
    Recover { server: String },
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

/// The endpoint selected for the private receipt hook.
pub enum HookReceiptInvocation {
    Invalid,
    Environment,
    InstalledCodex { socket: PathBuf, home: PathBuf },
}

/// Identify the private receipt entry point before clap can emit output.
pub fn hook_receipt_invocation() -> Option<HookReceiptInvocation> {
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
    if language.is_err() {
        return Some(HookReceiptInvocation::Invalid);
    }
    Some(match flags {
        [] => HookReceiptInvocation::Environment,
        [flag] if !leading_json && flag == "--json" => HookReceiptInvocation::Environment,
        [socket_flag, socket, home_flag, home]
            if socket_flag == "--worker-socket"
                && home_flag == "--codex-home"
                && std::path::Path::new(socket).is_absolute()
                && std::path::Path::new(home).is_absolute() =>
        {
            HookReceiptInvocation::InstalledCodex {
                socket: socket.into(),
                home: home.into(),
            }
        }
        _ => HookReceiptInvocation::Invalid,
    })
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
        error => {
            let detail = match error {
                Some(Err(error)) => {
                    diagnostics::parse(&error, &args, &help::command(Language::English))
                }
                _ => None,
            };
            // clap cannot return matches for an invalid command. Recover only the output mode.
            let json = options.any(|arg| {
                arg.as_encoded_bytes().strip_prefix(b"--") == Some(JSON_OPTION.as_bytes())
            });
            (
                json,
                Err(detail.map_or(Failure::InvalidArguments, |detail| {
                    Failure::ParseArguments(Box::new(detail))
                })),
            )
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
    if let Command::Assign(AssignmentCommand { create, action }) = &command {
        if create.is_some() == action.is_some() {
            return Err(Failure::InvalidArguments);
        }
        if let Some(create) = create {
            create.validate_command_id()?;
        }
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_service_actions_are_platform_scoped_and_keep_enrollment_separate() {
        for action in ["install", "status", "restart", "uninstall"] {
            assert_eq!(
                Cli::try_parse_from(["azami", "worker", action]).is_ok(),
                cfg!(any(target_os = "macos", target_os = "linux"))
            );
        }
        assert!(
            Cli::try_parse_from(["azami", "worker", "join", "https://example.invalid"]).is_ok()
        );
        assert!(Cli::try_parse_from(["azami", "worker", "install", "--token", "example"]).is_err());
    }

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
            assert_eq!(
                invocation.command.err().unwrap().report().code,
                "invalid_arguments"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn formation_run_id_must_be_utf8() {
        use std::os::unix::ffi::OsStringExt as _;

        let mut args: Vec<_> = ["azami", "--json", "status", "--run"]
            .into_iter()
            .map(OsString::from)
            .collect();
        args.push(OsString::from_vec(vec![b'r', 0xff]));
        let invocation = parse_invocation(args);
        assert!(invocation.json);
        assert_eq!(
            invocation.command.err().unwrap().report().code,
            "invalid_arguments"
        );
    }
}

/// Register the Azami receipt handler in both provider settings files.
pub fn install_agent_hooks(
    codex_socket: Option<&std::path::Path>,
) -> Result<HookSettingsResult, Failure> {
    hook_settings::install_agent_hooks(codex_socket)
}

/// Atomically replace the installed Codex hook's latest failure diagnostic.
///
/// # Errors
/// Returns an I/O error if the record cannot be written in the Codex home.
pub fn record_codex_hook_failure(home: &std::path::Path, diagnostic: &str) -> std::io::Result<()> {
    use std::io::Write as _;

    let mut pending = tempfile::NamedTempFile::new_in(home)?;
    writeln!(pending, "{diagnostic}")?;
    pending
        .persist(home.join("azami-hook-receipt-error.log"))
        .map_err(|failure| failure.error)?;
    Ok(())
}

/// Remove Azami-managed receipt handlers from both provider settings files.
pub fn uninstall_agent_hooks() -> Result<HookSettingsResult, Failure> {
    hook_settings::uninstall_agent_hooks()
}

#[cfg(test)]
mod hook_install_tests {
    use super::hook_settings::receipt_hook_command;

    #[cfg(unix)]
    #[test]
    fn generated_hook_quotes_its_path_and_tolerates_a_missing_binary() {
        use std::{os::unix::fs::PermissionsExt as _, process::Command};

        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("-Azami's\nbinary");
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
