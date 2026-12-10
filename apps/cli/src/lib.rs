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
    path::PathBuf,
};

pub use azami_i18n::Language;
pub use catalog::product_catalog;
use clap::{Args, FromArgMatches, Parser, Subcommand};
pub use config::{ConfigCommand, LocalConfig, explain_config};
pub use failure::{Failure, FailureReport};
pub use formation::{
    AssignArgs, CloseArgs, InboxArgs, MemberArgs, ReportArgs, RunSubcommand, end_run,
    member_client, operator_client, write_member_status, write_run_end_result, write_run_status,
};
pub use output::{SuccessReport, write_json};

const JSON_OPTION: &str = "json";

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
    /// Give a Member work or close an Assignment after accepting its result.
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
    /// Serve the MCP endpoint over standard input and output (planned).
    Mcp,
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
