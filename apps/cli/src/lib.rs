//! Command-line definitions shared by the azami executable and its help.

mod catalog;
mod config;
mod diagnostics;
mod failure;
mod formation;
mod help;
pub use failure::EnrollmentFailure;
mod hook_settings;
mod member_commands;
pub use member_commands::{MoveHere, MoveSeat};
pub mod member_current;
pub mod member_selection;
mod output;
mod pane_readiness;
mod presentation;
mod run_member_status;
mod seating_target;
pub mod skills;
pub mod task_selection;
pub mod task_wait;
pub mod team_directory;
pub mod team_messages;
mod worker_registration;
mod worker_running;

use std::{
    ffi::{OsStr, OsString},
    net::IpAddr,
    path::PathBuf,
};

pub use azami_formation::TeamName;
pub use azami_i18n::Language;
pub use catalog::product_catalog;
use clap::{FromArgMatches, Parser, Subcommand};
pub use config::{
    ConfigCommand, LocalConfig, PluginCommand, agent_hook_status, explain_config,
    formation_communication_tag, with_public_config,
};
pub use diagnostics::{Diagnostic, DiagnosticReason, ParseDiagnostic};
pub use failure::{
    CoordinatorRecoveryFailure, Failure, FailureReport, ServiceFailure, WindowRead,
    WorkerRetirementReason,
};
pub use formation::escape_terminal_text;
#[cfg(windows)]
pub use formation::windows_report_retry_arguments;
pub use formation::{
    CancelArgs, CloseArgs, CreateTaskArgs, InboxArgs, MemberAddRecovery, MemberAddition,
    MemberArgs, RecordedWrite, ReportArgs, RunSubcommand, TaskReportsArgs, added_member_id,
    default_team_formation, enrolled_create_id, enrolled_create_source, lookup_enrolled_create,
    member_add_intent, member_add_request, member_client, read_enrolled_panes,
    report_retry_command, submit_enrolled_create, task_completion_failure, team_close_command_id,
    team_close_failure, team_inspection_command, team_receipt_inspection_command,
    team_rename_command_id, team_rename_failure, write_member_panes, write_member_status,
    write_prepared_member_status, write_run_end_notice_result, write_run_end_result,
    write_task_create_result, write_task_report_result, write_task_reports,
    write_team_rename_result,
};
pub use hook_settings::antigravity::{
    AntigravitySetting, inspect as inspect_antigravity_settings,
    install_setting as install_antigravity_setting, settings_path as antigravity_settings_path,
    setup_guidance as antigravity_setup_guidance,
};
pub use hook_settings::{
    CLAUDE_LAUNCH_START_MATCHER, HookSettingsResult, read_claude_launch_start,
};
pub use output::{SuccessReport, service_message, setup_message, write_json};
pub use run_member_status::format_unix_millis;
pub use worker_registration::{node_registration_command, write_node_deleted};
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

pub use azami_message::formation::quote_powershell_word;

/// Quote one argument for the native Windows command-line parser.
pub fn quote_windows_argument(value: &str) -> String {
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            slashes += 1;
        } else {
            quoted.extend(std::iter::repeat_n(
                '\\',
                if ch == '"' { 2 * slashes + 1 } else { slashes },
            ));
            quoted.push(ch);
            slashes = 0;
        }
    }
    quoted.extend(std::iter::repeat_n('\\', 2 * slashes));
    quoted.push('"');
    quoted
}

/// Quote an argument in guidance meant to run in the current platform's shell.
pub fn quote_command_word(value: &str) -> String {
    if cfg!(windows) {
        quote_powershell_word(value)
    } else {
        quote_shell_word(value)
    }
}

#[derive(Parser)]
#[cfg_attr(windows, command(bin_name = "azami"))]
#[command(
    name = "azami",
    disable_help_subcommand = true,
    disable_version_flag = true,
    version = build_identity::DISPLAY_VERSION,
    about = "Coordinate coding agents in formations."
)]
struct Cli {
    /// Show the build version.
    #[arg(short = 'v', long, action = clap::ArgAction::Version)]
    version: Option<bool>,
    /// Select the display language. Place this option immediately after azami.
    #[arg(long, value_name = "LANGUAGE")]
    lang: Option<OsString>,
    /// Write command results and diagnostics as JSON.
    #[arg(long = JSON_OPTION, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

/// The clap definition for Azami's command and argument structure.
pub fn command_definition() -> clap::Command {
    <Cli as clap::CommandFactory>::command()
}

pub const SETUP_COMMAND: &str = "setup";

#[derive(Subcommand)]
pub enum Command {
    /// Show detailed object help or human setup guidance.
    Help {
        #[arg(value_parser = help::topic_parser())]
        topic: Option<String>,
    },
    /// Discover the current local Member seats.
    #[command(subcommand)]
    Member(member_current::MemberCommand),
    /// Create Tasks, read reports, cancel work, or accept results.
    #[command(subcommand)]
    Task(TaskCommand),
    /// Exchange private text between verified Member seats.
    #[command(subcommand)]
    Message(team_messages::MessageCommand),
    /// Prepare local agent integrations and the Worker service.
    #[command(name = SETUP_COMMAND)]
    Setup {
        /// Apply the selected local setup plan without prompting.
        #[arg(short = 'y', long)]
        yes: bool,
        /// Limit setup to this agent.
        #[arg(long, value_enum)]
        agent: Option<HookAgent>,
    },
    /// Install, inspect, remove, or read bundled agent skills.
    #[command(display_order = 105)]
    Skills {
        #[command(subcommand)]
        action: skills::SkillsCommand,
    },
    /// Run the central server.
    #[command(display_order = 100)]
    Server {
        /// Read server settings from this TOML file.
        #[arg(long, global = true)]
        config: Option<PathBuf>,
        #[command(subcommand)]
        action: ServerCommand,
    },
    /// Manage a Team.
    #[command(name = "team")]
    Run {
        #[command(subcommand)]
        action: formation::RunSubcommand,
    },
    /// Launch an interactive agent in this terminal.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    Agent {
        #[command(subcommand)]
        action: AgentCommand,
    },
    /// Inspect verified seating targets.
    Pane {
        #[command(subcommand)]
        action: PaneCommand,
    },
    /// Inspect effective settings.
    #[command(display_order = 102)]
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },
    /// Manage bundled integrations and their agent skills.
    Plugin {
        #[command(subcommand)]
        action: PluginCommand,
    },
    /// Register and inspect the local Node.
    Node {
        #[command(subcommand)]
        action: NodeCommand,
    },
    /// Run the enrolled Node Worker.
    #[command(display_order = 101)]
    Worker {
        #[command(subcommand)]
        action: WorkerCommand,
    },
    /// Manage local agent receipt hooks.
    #[command(display_order = 103)]
    Hooks {
        #[command(subcommand)]
        action: HooksCommand,
    },
    #[command(name = HOOK_RECEIPT_COMMAND, hide = true)]
    HookReceipt,
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[derive(Subcommand)]
pub enum AgentCommand {
    /// Launch an interactive agent under Azami in this terminal.
    Create {
        runtime: ManagedAgentRuntime,
        /// Select the Team by ID for the owned Codex conversation.
        #[arg(long, value_name = "TEAM-ID", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        team: Option<String>,
        /// Select a Member by ID within the selected Team.
        #[arg(long, value_name = "MEMBER-ID", requires = "team", value_parser = clap::builder::NonEmptyStringValueParser::new())]
        member: Option<String>,
        /// Arguments passed to Codex after `--`.
        #[arg(last = true, allow_hyphen_values = true)]
        #[cfg_attr(windows, arg(conflicts_with = "team"))]
        arguments: Vec<std::ffi::OsString>,
    },
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[derive(Clone, Copy, clap::ValueEnum)]
pub enum ManagedAgentRuntime {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Claude,
    Codex,
}

#[derive(Subcommand)]
pub enum TaskCommand {
    /// Record progress or a result for a Task.
    Write(ReportArgs),
    /// Read assigned work and cancellation notices.
    List(InboxArgs),
    /// Wait for a report from one or more Tasks and read its body.
    Wait(task_wait::TaskWaitArgs),
    /// Give a Member a bounded Task.
    Create(CreateTaskArgs),
    /// Accept the result and close a Task.
    Close(CloseArgs),
    /// Cancel an open Task with an optional reason.
    Cancel(CancelArgs),
    /// Read one page of reports for a Task.
    #[command(name = "read")]
    Reports(TaskReportsArgs),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HookAgent {
    Codex,
    Claude,
    Agy,
}

impl HookAgent {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Agy];

    pub const fn skill_agent(self) -> Option<skills::Agent> {
        match self {
            Self::Claude => Some(skills::Agent::Claude),
            Self::Codex => Some(skills::Agent::Codex),
            Self::Agy => None,
        }
    }

    pub fn name(self) -> &'static str {
        self.skill_agent().map_or("agy", skills::Agent::name)
    }
}

#[derive(Subcommand)]
pub enum HooksCommand {
    /// Install delivery receipt hooks for local agents.
    Install {
        /// Limit installation to this agent.
        #[arg(long, value_enum)]
        agent: Option<HookAgent>,
    },
    /// Remove Azami-managed receipt hooks and Antigravity settings.
    Uninstall,
}

#[derive(Subcommand)]
pub enum PaneCommand {
    /// List verified targets before choosing seats.
    List {
        /// Limit agent windows to this immutable Node ID.
        #[arg(long, value_parser = parse_node_id)]
        node: Option<String>,
    },
}

fn parse_node_id(value: &str) -> Result<String, String> {
    if value.strip_prefix("node:").is_some_and(|digest| {
        !digest.is_empty()
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }) {
        Ok(value.to_owned())
    } else {
        Err("Use the immutable Node ID reported by Azami.".into())
    }
}

#[derive(Subcommand)]
pub enum ServerCommand {
    /// Run the central server.
    Start {
        /// Override the configured API listener address.
        #[arg(long)]
        listen: Option<String>,
        /// Override the bind address while preserving the configured port.
        #[arg(long, conflicts_with = "listen")]
        bind_address: Option<IpAddr>,
    },
    /// Stop the local Server after draining its requests.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Stop,
    /// Restart the local Server with its original invocation.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Restart,
    /// Inspect readiness or startup configuration.
    Show {
        #[command(subcommand)]
        subject: Option<ServerShowSubject>,
    },
    /// Administer enrolled Nodes through the private local socket.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Node {
        #[command(subcommand)]
        action: ServerNodeCommand,
    },
}

#[derive(Subcommand)]
pub enum ServerShowSubject {
    /// Validate startup settings without starting the server.
    Config {
        /// Override the configured API listener address.
        #[arg(long)]
        listen: Option<String>,
        /// Override the bind address while preserving the configured port.
        #[arg(long, conflicts_with = "listen")]
        bind_address: Option<IpAddr>,
    },
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[derive(Subcommand)]
pub enum ServerNodeCommand {
    /// List active Nodes and open enrollment requests.
    List,
    /// Verify the request and approve its enrollment.
    Add,
    /// Revoke one Node, or reset restored credentials in backup recovery mode.
    Delete {
        #[arg(required_unless_present = "all")]
        node: Option<String>,
        #[arg(long, conflicts_with = "node")]
        all: bool,
    },
    /// Cancel a pending or approved enrollment attempt.
    Cancel {
        #[arg(value_name = "ATTEMPT_ID")]
        attempt: String,
    },
}

#[derive(Subcommand)]
pub enum NodeCommand {
    /// Register at SERVER and configure the Worker to start at login.
    Add {
        #[arg(value_name = "SERVER")]
        server: String,
        /// Rotate the credential of the existing Node.
        #[arg(long)]
        replace: bool,
        /// Use this Worker executable for the login service.
        #[arg(long)]
        executable: Option<PathBuf>,
        /// Start the login service in this directory.
        #[arg(long)]
        working_directory: Option<PathBuf>,
        /// Use these Worker deployment settings for the login service.
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Show local enrollment and Worker service status.
    Show,
    /// Remove the Worker login service and the locally saved Node credential.
    Delete,
}

#[derive(Subcommand)]
pub enum WorkerCommand {
    /// Run the enrolled Worker in the foreground.
    Start {
        /// Read Worker deployment settings from this TOML file.
        #[arg(long = "config", id = "worker_config")]
        config: Option<PathBuf>,
    },
    /// Stop the managed Worker and retain its service and enrollment.
    Stop,
    /// Restart the managed Worker.
    Restart,
}

/// Actions shared by the platform-specific Worker service managers.
pub enum WorkerAction {
    Start,
    Stop,
    Restart,
    Install {
        executable: Option<PathBuf>,
        working_directory: Option<PathBuf>,
    },
    Status,
    Uninstall,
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

/// Resolve presentation for a private executable entry that accepts no positional arguments.
pub fn private_invocation(name: &OsStr) -> Option<(Language, bool, Result<(), Failure>)> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (preference, args) = leading_language(&args);
    let (leading_json, args) = match args {
        [flag, rest @ ..] if flag == "--json" => (true, rest),
        _ => (false, args),
    };
    let [command, flags @ ..] = args else {
        return None;
    };
    if command != name {
        return None;
    }
    let language = presentation::language(preference.as_ref().ok().copied().flatten());
    let trailing_json = matches!(flags, [flag] if flag == "--json");
    let options = preference.and_then(|_| {
        if flags.is_empty() || (trailing_json && !leading_json) {
            Ok(())
        } else {
            Err(Failure::InvalidArguments)
        }
    });
    Some((language, leading_json || trailing_json, options))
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

#[cfg(test)]
#[test]
fn ordinary_member_show_does_not_build_localized_help() {
    let builds = help::LOCALIZED_BUILDS.with(std::cell::Cell::get);
    let invocation = parse_invocation(
        ["azami", "--lang", "ja", "--json", "member", "show"]
            .map(OsString::from)
            .to_vec(),
    );
    assert!(matches!(invocation.command, Ok(Some(Command::Member(_)))));
    assert_eq!(invocation.language, Language::Japanese);
    assert!(invocation.json);
    assert_eq!(
        help::LOCALIZED_BUILDS.with(std::cell::Cell::get) - builds,
        0,
        "localized help trees built for a successful Member show"
    );
}

fn parse_invocation(args: Vec<OsString>) -> ParsedInvocation {
    let (flag, remaining) = leading_language(args.get(1..).unwrap_or_default());
    let language = presentation::language(flag.as_ref().ok().copied().flatten());
    let mut options = remaining.iter().take_while(|arg| *arg != "--");
    let misplaced = options
        .clone()
        .any(|arg| arg == "--lang" || arg.as_encoded_bytes().starts_with(b"--lang="));
    let parsed = (flag.is_ok() && !misplaced).then(|| {
        command_definition()
            .try_get_matches_from(&args)
            .or_else(|_| help::command(language).try_get_matches_from(&args))
            .and_then(|matches| Cli::from_arg_matches(&matches).map(|cli| (cli, matches)))
    });
    let (json, command) = match parsed {
        Some(Ok((
            Cli {
                command: Command::Help { topic },
                ..
            },
            _,
        ))) => {
            print!("{}", help::topic(language, topic.as_deref()));
            (false, Ok(None))
        }
        Some(Ok((cli, matches))) => (
            cli.json,
            validate_targets(&matches)
                .and_then(|()| validate_command(cli.command))
                .map(Some),
        ),
        Some(Err(output)) if !output.use_stderr() => {
            let _ = output.print();
            (false, Ok(None))
        }
        error => {
            let reserved_member = error
                .as_ref()
                .and_then(|result| result.as_ref().err())
                .and_then(std::error::Error::source)
                .and_then(<dyn std::error::Error>::downcast_ref::<formation::SeatSelectionError>)
                .is_some_and(|source| {
                    matches!(source, formation::SeatSelectionError::ReservedMember)
                });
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
                Err(if reserved_member {
                    Failure::ReservedMemberId
                } else {
                    detail.map_or(Failure::InvalidArguments, |detail| {
                        if detail.command == diagnostics::ArgumentCommand::MessageWrite
                            && matches!(
                                detail.detail.reason,
                                DiagnosticReason::ConflictingArguments
                            )
                        {
                            Failure::MessageLookupWithWriteInput
                        } else if detail.command == diagnostics::ArgumentCommand::MemberAdd
                            && matches!(
                                detail.detail.reason,
                                DiagnosticReason::ConflictingArguments
                            )
                        {
                            Failure::MemberAddMixedModes
                        } else if detail.command == diagnostics::ArgumentCommand::MemberAdd
                            && matches!(detail.detail.reason, DiagnosticReason::MissingArgument)
                        {
                            Failure::MemberAddMissingTarget
                        } else if let Some(flag) = detail.missing_target {
                            Failure::MissingTarget {
                                flag,
                                help: detail.help,
                            }
                        } else {
                            Failure::ParseArguments(Box::new(detail))
                        }
                    })
                }),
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

// Inspect explicit inputs before defaults are normalized to the internal empty
// sentinel. Argument names come from the canonical command tree, never argv.
fn validate_targets(matches: &clap::ArgMatches) -> Result<(), Failure> {
    use clap::parser::ValueSource;
    let Some((object, object_args)) = matches.subcommand() else {
        return Ok(());
    };
    let Some((verb, args)) = object_args.subcommand() else {
        return Ok(());
    };
    let help = || format!("azami {object} {verb} --help");
    let raw = |id| {
        args.ids()
            .any(|present| present.as_str() == id)
            .then(|| args.value_source(id))
            .flatten()
            .filter(|source| *source == ValueSource::CommandLine)
            .and_then(|_| args.get_raw(id))
    };
    let positional = if (object, verb) == ("member", "list") {
        "positional"
    } else {
        "team_positional"
    };
    let team = ["run", "team", positional];
    let task = ["task", "tasks"];
    let member: &[&str] = match (object, verb) {
        ("member", "delete") => &["entries"],
        _ => &["member"],
    };
    let selectors: &[(&str, &[&str], bool)] = &[
        ("--team", team.as_slice(), false),
        ("--task", task.as_slice(), false),
        ("--member", member, false),
        (
            "--add",
            if (object, verb) == ("member", "add") {
                &["entries"]
            } else {
                &[]
            },
            false,
        ),
    ];
    for &(flag, ids, required) in selectors {
        let supplied: Vec<Vec<_>> = ids
            .iter()
            .filter_map(|id| raw(id).map(Iterator::collect))
            .collect();
        if (supplied.is_empty() && required)
            || supplied
                .iter()
                .flatten()
                .any(|value| value.to_str().is_some_and(|value| value.trim().is_empty()))
        {
            return Err(Failure::MissingTarget {
                flag: match flag {
                    "--task" => "TASK",
                    "--member" if (object, verb) == ("member", "show") => "MEMBER",
                    _ => flag,
                },
                help: help(),
            });
        }
        if supplied.windows(2).any(|pair| pair[0] != pair[1]) {
            return Err(Failure::ConflictingTarget { flag, help: help() });
        }
        if flag == "--team"
            && supplied.iter().flatten().any(|value| {
                value.to_str().is_none_or(|value| {
                    TeamName::parse_selector(value).is_err()
                        && !(value.strip_prefix("run:").is_some_and(|id| !id.is_empty())
                            && !value.chars().any(char::is_control))
                })
            })
        {
            return Err(Failure::InvalidTeamSelector { help: help() });
        }
        if flag == "--task"
            && supplied.iter().flatten().any(|value| {
                value.to_str().is_some_and(|id| {
                    // The preceding release issued IDs with the assignment namespace.
                    !id.starts_with("task:")
                        && !id.starts_with("assignment:")
                        && !(matches!(
                            (object, verb),
                            ("task", "read" | "wait" | "write" | "close" | "cancel")
                        ) && azami_formation::ShortReference::parse(id).is_some())
                })
            })
        {
            return Err(Failure::TaskIdPrefixRequired { help: help() });
        }
    }
    Ok(())
}

fn validate_command(mut command: Command) -> Result<Command, Failure> {
    command = match command {
        Command::Member(member_current::MemberCommand::Add(args)) => Command::Run {
            action: args.command(),
        },
        Command::Member(member_current::MemberCommand::Delete(args)) => Command::Run {
            action: args.command(),
        },
        Command::Member(member_current::MemberCommand::Move(args)) => {
            args.validate()?;
            if args.moves_role() {
                Command::Run {
                    action: args.command(),
                }
            } else {
                Command::Member(member_current::MemberCommand::Move(args))
            }
        }
        command => command,
    };
    if let Command::Run { action } = &mut command {
        action.normalize_authority()?;
    }
    match &mut command {
        Command::Message(args) => args.validate()?,
        Command::Task(TaskCommand::List(args)) => args.validate_continuation()?,
        Command::Task(TaskCommand::Write(args)) => args.validate()?,
        _ => {}
    }
    if let Command::Task(TaskCommand::Create(create)) = &command {
        create.validate()?;
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{Args, CommandFactory};

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    #[test]
    fn owned_codex_accepts_explicit_team_and_member_selection() {
        let command = Cli::try_parse_from([
            "azami",
            "agent",
            "create",
            "codex",
            "--team",
            "run:fixture",
            "--member",
            "member-2",
        ])
        .unwrap()
        .command;
        assert!(matches!(
            command,
            Command::Agent {
                action: AgentCommand::Create {
                    runtime: ManagedAgentRuntime::Codex,
                    team: Some(team),
                    member: Some(member),
                    ..
                }
            } if team == "run:fixture" && member == "member-2"
        ));
        assert!(
            Cli::try_parse_from(["azami", "agent", "create", "codex", "--member", "member-2",])
                .is_err()
        );
        assert!(Cli::try_parse_from(["azami", "agent", "run", "codex"]).is_err());
    }

    #[test]
    fn directory_and_member_reads_keep_targets_separate_from_authority() {
        for args in [
            vec!["azami", "team", "list"],
            vec!["azami", "member", "show", "coordinator"],
            vec!["azami", "member", "list", "run:a"],
        ] {
            assert!(
                parse_invocation(args.into_iter().map(OsString::from).collect())
                    .command
                    .is_ok()
            );
        }
        for args in [
            vec!["azami", "team", "list", "--operator"],
            vec!["azami", "member", "list", "run:a", "--operator"],
            vec!["azami", "team", "list", "--team", "run:a"],
            vec!["azami", "team", "list", "--as-member", "lead"],
            vec!["azami", "member", "show", "--operator"],
            vec!["azami", "member", "list", "--operator"],
            vec!["azami", "member", "list", "run:a", "--team", "run:b"],
        ] {
            assert!(
                parse_invocation(args.into_iter().map(OsString::from).collect())
                    .command
                    .is_err()
            );
        }
    }

    #[test]
    fn local_node_credential_actions_reject_unused_worker_config() {
        for args in [
            [
                "azami",
                "worker",
                "trust-import",
                "trust.json",
                "--config",
                "worker.toml",
            ],
            [
                "azami",
                "worker",
                "--config",
                "worker.toml",
                "trust-import",
                "trust.json",
            ],
            [
                "azami",
                "worker",
                "forget",
                "https://example.test",
                "--config",
                "worker.toml",
            ],
            [
                "azami",
                "worker",
                "--config",
                "worker.toml",
                "forget",
                "https://example.test",
            ],
        ] {
            assert!(
                parse_invocation(args.into_iter().map(OsString::from).collect())
                    .command
                    .is_err(),
                "{args:?}"
            );
        }
        assert!(
            Cli::try_parse_from([
                "azami",
                "worker",
                "join",
                "https://example.test",
                "--code",
                "TEST"
            ])
            .is_err()
        );
    }

    #[test]
    fn setup_and_enrollment_guide_examples_parse() {
        assert!(Cli::try_parse_from(["azami", "approve", "https://example.invalid"]).is_err());
        for example in [
            "azami setup",
            "azami setup --yes",
            "azami node add https://server.example.com:7420",
            "azami node add https://server.example.com:7420 --replace",
            "azami --json pane list",
        ] {
            Cli::try_parse_from(example.split_whitespace())
                .unwrap_or_else(|error| panic!("{example}: {error}"));
        }
    }

    #[test]
    fn inventory_accepts_only_current_node_ids() {
        let parsed = Cli::try_parse_from(["azami", "pane", "list"]).unwrap();
        assert!(matches!(parsed.command, Command::Pane { .. }));
        assert!(Cli::try_parse_from(["azami", "target", "list"]).is_err());
        let id = format!("node:{}", "a".repeat(32));
        assert!(
            Cli::try_parse_from(["azami", "pane", "list", "--operator", "--node", &id]).is_err()
        );
        let parsed = Cli::try_parse_from(["azami", "pane", "list", "--node", &id]).unwrap();
        assert!(
            matches!(parsed.command, Command::Pane { action: PaneCommand::List { node: Some(value) }} if value == id)
        );
        for option in ["--team", "--run", "--as-member"] {
            assert!(Cli::try_parse_from(["azami", "pane", "list", option, "fixture"]).is_err());
        }
        let team = Cli::try_parse_from(["azami", "team", "list", "--node", &id]).unwrap();
        assert!(matches!(
            team.command,
            Command::Run { action: RunSubcommand::List(args) } if args.node.as_deref() == Some(id.as_str())
        ));
        for command in ["pane", "team"] {
            for invalid in [
                "",
                "abc",
                &"a".repeat(64),
                &format!("node:{}", "z".repeat(32)),
            ] {
                assert!(
                    Cli::try_parse_from(["azami", command, "list", "--node", invalid]).is_err()
                );
            }
            let parsed = parse_invocation(
                ["azami", "--json", command, "list", "--machine", &id]
                    .into_iter()
                    .map(OsString::from)
                    .collect(),
            );
            let Err(error) = parsed.command else {
                panic!("expected removed --machine to be refused");
            };
            let report = error.report();
            assert_eq!(report.code, "invalid_arguments");
            let help = format!("azami {command} list --help");
            assert!(report.next_commands.contains(&help.as_str()));
        }
    }

    #[test]
    fn canonical_object_paths_replace_plural_and_list_aliases() {
        for args in [
            vec!["azami", "member", "show"],
            vec!["azami", "task", "list"],
            vec!["azami", "pane", "list"],
        ] {
            assert!(Cli::try_parse_from(args.clone()).is_ok(), "{args:?}");
        }
        for args in [
            vec!["azami", "run", "status"],
            vec!["azami", "member", "current"],
            vec!["azami", "member", "self"],
            vec!["azami", "report"],
            vec!["azami", "inbox"],
            vec!["azami", "task", "reports"],
        ] {
            assert!(Cli::try_parse_from(args.clone()).is_err(), "{args:?}");
        }
        for (object, plural) in [
            ("team", "teams"),
            ("member", "members"),
            ("task", "tasks"),
            ("pane", "panes"),
        ] {
            for args in [
                ["azami", plural, "list"],
                ["azami", plural, "ls"],
                ["azami", object, "ls"],
                ["azami", "help", plural],
            ] {
                assert!(
                    parse_invocation(args.into_iter().map(OsString::from).collect())
                        .command
                        .is_err(),
                    "{args:?}"
                );
            }
        }
        let mut cli = Cli::command();
        let help = cli.render_long_help().to_string();
        assert!(!help.contains("[aliases:"));
        assert!(help.contains("team"));
        assert!(!help.contains("teams"));
    }

    #[test]
    fn stage_one_member_batches_normalize_once_and_reject_mixing() {
        for args in [
            vec!["azami", "member", "add", "builder@a", "reviewer@b"],
            vec!["azami", "member", "delete", "member-2", "member-3"],
            vec![
                "azami", "member", "move", "member-2", "member-3", "--role", "reviewer", "--role",
                "builder",
            ],
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(
                validate_command(cli.command),
                Ok(Command::Run {
                    action: RunSubcommand::Seat { .. }
                })
            ));
        }
        for args in [
            vec!["azami", "team", "seat", "--add", "builder@a"],
            vec!["azami", "member", "delete"],
            vec!["azami", "member", "move"],
            vec!["azami", "member", "add", "builder@a", "--plan", "plan.toml"],
            vec![
                "azami",
                "member",
                "add",
                "builder@a",
                "--vacate",
                "reviewer",
            ],
            vec!["azami", "member", "add", "builder@a", "--as-member", "lead"],
        ] {
            assert!(Cli::try_parse_from(args.clone()).is_err(), "{args:?}");
        }
        assert!(
            Cli::try_parse_from(["azami", "member", "add", "builder@a", "--add", "builder@b"])
                .is_err()
        );
    }

    #[test]
    fn pruned_forms_use_claps_unknown_argument_errors() {
        use clap::error::ErrorKind;

        for args in [
            &["member", "show", "--member", "reviewer"][..],
            &["task", "read", "--page-size", "1"],
            &["message", "read", "--page-size", "1"],
            &["team", "list", "--page-size", "1"],
        ] {
            let error = Cli::try_parse_from(["azami"].into_iter().chain(args.iter().copied()))
                .err()
                .expect("the retired argument should be unknown");
            assert_eq!(error.kind(), ErrorKind::UnknownArgument);
        }
        for (object, verbs) in [
            ("member", &["bind", "rebind"][..]),
            ("node", &["update"][..]),
            ("skills", &["add", "update", "remove"][..]),
            ("plugin", &["add", "update", "remove"][..]),
            ("hooks", &["add", "update", "remove"][..]),
        ] {
            for verb in verbs {
                let error = Cli::try_parse_from(["azami", object, verb])
                    .err()
                    .expect("the retired verb should be unknown");
                assert_eq!(
                    error.kind(),
                    ErrorKind::InvalidSubcommand,
                    "{object} {verb}"
                );
            }
        }
    }

    #[test]
    fn seat_move_selects_the_positional_forms() {
        for target in [&["reviewer"][..], &["reviewer", "p2"][..]] {
            let argv = ["azami", "member", "move", "--team", "run:example"]
                .into_iter()
                .chain(target.iter().copied());
            let cli = Cli::try_parse_from(argv).unwrap();
            let Command::Member(member_current::MemberCommand::Move(args)) =
                validate_command(cli.command).unwrap()
            else {
                panic!("expected a Member move");
            };
            if target.len() == 1 {
                let args = args.into_here().unwrap();
                assert_eq!(args.member, "reviewer");
                assert!(!args.reconcile);
            } else {
                let args = args.into_seat().unwrap();
                assert_eq!(args.member, "reviewer");
                assert_eq!(args.pane, "p2");
                assert!(!args.reconcile);
            }
        }
        for tail in [
            &["--move", "role=reviewer"][..],
            &["--here", "reviewer"],
            &["--member", "reviewer", "--pane", "p2"],
            &["reviewer", "--reconcile"],
            &["a", "b", "--role", "one"],
            &["a", "b", "c"],
        ] {
            let argv = ["azami", "member", "move"]
                .into_iter()
                .chain(tail.iter().copied());
            let parsed = Cli::try_parse_from(argv)
                .ok()
                .and_then(|cli| validate_command(cli.command).ok());
            assert!(parsed.is_none(), "{tail:?}");
        }
    }

    #[test]
    fn role_move_compiles_one_ordered_batch() {
        let cli = Cli::try_parse_from([
            "azami", "member", "move", "first", "second", "--role", "review", "--role", "build",
        ])
        .unwrap();
        let Command::Run {
            action: RunSubcommand::Seat { reseat, .. },
        } = validate_command(cli.command).unwrap()
        else {
            panic!("Role moves must use a single seating plan");
        };
        assert_eq!(
            reseat,
            [
                "review=first".parse().unwrap(),
                "build=second".parse().unwrap(),
            ]
        );
    }

    #[test]
    fn member_move_retires_reconnect_and_restart_verbs() {
        for verb in ["reconnect", "restart"] {
            assert!(Cli::try_parse_from(["azami", "member", verb, "reviewer"]).is_err());
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn member_move_fresh_selects_restart_or_read_only_lookup() {
        for command in [None, Some("original")] {
            let mut argv = vec![
                "azami", "member", "move", "reviewer", "--fresh", "--team", "run:team",
            ];
            if let Some(command) = command {
                argv.extend(["--command-id", command]);
            }
            let Command::Member(member_current::MemberCommand::Move(args)) =
                validate_command(Cli::try_parse_from(argv).unwrap().command).unwrap()
            else {
                panic!("expected a fresh move");
            };
            assert!(args.opens_fresh());
            let args = args.into_restart().unwrap();
            assert_eq!(args.fresh, command.is_none());
            assert_eq!(args.command_id.as_deref(), command);
        }
        assert!(
            Cli::try_parse_from([
                "azami", "member", "move", "reviewer", "--fresh", "--role", "docs",
            ])
            .is_err()
        );
    }

    #[test]
    fn closure_targets_are_positional_and_team_closure_requires_a_selector() {
        for args in [
            vec!["azami", "team", "close"],
            vec!["azami", "task", "close", "task:a", "--task", "task:b"],
            vec!["azami", "task", "close", "task:a", "--task", "task:a"],
            vec!["azami", "team", "close", "run:a", "--team", "run:b"],
        ] {
            let parsed = Cli::try_parse_from(args.clone())
                .ok()
                .and_then(|cli| validate_command(cli.command).ok());
            assert!(parsed.is_none(), "{args:?}");
        }
        for args in [
            vec!["azami", "task", "create", "--summary", "work"],
            vec!["azami", "team", "rename", "--name", "example"],
            vec!["azami", "team", "close", "run:a"],
            vec!["azami", "team", "close", "named-team"],
            vec!["azami", "task", "close"],
            vec!["azami", "task", "close", "--team", "run:a"],
            vec!["azami", "task", "close", "task:a"],
            vec!["azami", "task", "wait", "task:a", "task:b"],
        ] {
            assert!(validate_command(Cli::try_parse_from(args).unwrap().command).is_ok());
        }
        assert!(Cli::try_parse_from(["azami", "task", "write", "--task", "task:a"]).is_err());
        assert!(Cli::try_parse_from(["azami", "team", "create"]).is_err());
        assert!(Cli::try_parse_from(["azami", "team", "create", "named-team"]).is_ok());
    }

    #[test]
    fn stage_one_authority_does_not_accept_actor_flags() {
        for args in [
            vec!["azami", "team", "show", "run:a", "--operator"],
            vec!["azami", "team", "show", "--as-member", "member-3"],
            vec!["azami", "task", "list", "--as-member", "member-3"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        let Command::Run { action } = validate_command(
            Cli::try_parse_from(["azami", "team", "show", "run:a"])
                .unwrap()
                .command,
        )
        .unwrap() else {
            panic!("team command expected");
        };
        assert!(action.member_actor().is_some());
    }

    #[test]
    fn stage_one_seating_reserves_member_symbols_not_roles() {
        assert!(
            "coordinator=lead@pane"
                .parse::<formation::SeatSelection>()
                .is_ok()
        );
        for value in ["lead=self@pane", "lead=coordinator@pane"] {
            assert!(value.parse::<formation::SeatSelection>().is_err());
        }
    }

    #[test]
    fn member_add_accepts_omitted_windows_without_mixing_role_modes() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(
                ["azami", "member", "add"]
                    .into_iter()
                    .chain(args.iter().copied()),
            )
        };
        assert!(
            parse(&[
                "--team",
                "run:a",
                "--new-role",
                "a@pane-a",
                "--new-role",
                "b@pane-b"
            ])
            .is_ok()
        );
        assert!(parse(&["--new-role", "a"]).is_ok());
        assert!(parse(&["a"]).is_ok());
        assert!(parse(&[]).is_ok());
        for args in [
            &["--new-role", "a@"][..],
            &["a@old", "--new-role", "b@new"],
            &["--new-role", "b@new", "--add", "a@old"],
            &["--new-role", "b@new", "a@old"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
        for language in [Language::English, Language::Japanese] {
            let matches = help::command(language)
                .try_get_matches_from([
                    "azami",
                    "member",
                    "add",
                    "--team",
                    "run:a",
                    "--new-role",
                    "a@pane-a",
                ])
                .unwrap();
            assert!(validate_targets(&matches).is_ok());
            let help = help::command(language)
                .try_get_matches_from(["azami", "member", "add", "--help"])
                .unwrap_err()
                .to_string();
            assert!(help.contains("--new-role <ROLE[@LABEL]>"), "{help}");
        }
    }

    #[test]
    fn member_add_rejects_other_seating_operations_in_either_order() {
        for args in [
            vec!["azami", "member", "add", "review@pane"],
            vec!["azami", "member", "add", "--team", "run:a", "review@pane"],
            vec!["azami", "member", "add", "one@a", "two@b", "three@c"],
        ] {
            assert!(Cli::try_parse_from(args).is_ok());
        }
        for extra in [
            vec!["--seat", "review=new@pane"],
            vec!["--vacate", "review"],
            vec!["--reseat", "one=two"],
            vec!["--new-role", "new@pane"],
        ] {
            let prefix = ["azami", "member", "add", "review@pane"];
            assert!(Cli::try_parse_from(prefix.into_iter().chain(extra.iter().copied())).is_err());
            assert!(
                Cli::try_parse_from(
                    ["azami", "member", "add"]
                        .into_iter()
                        .chain(extra)
                        .chain(["review@pane"])
                )
                .is_err()
            );
        }
        for args in [
            vec!["azami", "member", "add", "--as-member"],
            vec!["azami", "run", "seat", "review@pane"],
            vec!["azami", "run", "seat", "--as-member", "--add"],
            vec!["azami", "member", "add", "--seat", "review@pane"],
            vec!["azami", "run", "seat", "--as-member", "review@pane"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
    }

    #[test]
    fn positional_add_batch_preserves_role_and_label_order() {
        let parsed = Cli::try_parse_from([
            "azami", "member", "add", "third@c", "first@a", "fourth@d", "second@b",
        ])
        .unwrap();
        let Command::Run {
            action: RunSubcommand::Seat { add, .. },
        } = validate_command(parsed.command).unwrap()
        else {
            panic!("expected normalized member add");
        };
        assert_eq!(
            serde_json::to_value(add).unwrap(),
            serde_json::json!([
                {"role":"third", "label":"c"}, {"role":"first", "label":"a"},
                {"role":"fourth", "label":"d"}, {"role":"second", "label":"b"},
            ])
        );
    }

    #[test]
    fn team_commands_default_to_member_and_require_explicit_destructive_targets() {
        for args in [
            vec!["azami", "team", "show"],
            vec!["azami", "team", "close", "run:x"],
            vec![
                "azami",
                "team",
                "create",
                "test-team",
                "--formation",
                "team.toml",
                "--seat",
                "lead=lead@pane",
            ],
            vec!["azami", "member", "add", "review@pane"],
        ] {
            assert!(
                parse_invocation(args.into_iter().map(OsString::from).collect())
                    .command
                    .is_ok()
            );
        }
        for args in [
            vec!["azami", "team", "show", "--as-member"],
            vec!["azami", "team", "close"],
            vec![
                "azami",
                "team",
                "create",
                "test-team",
                "--operator",
                "--team",
                "run:x",
                "--formation",
                "team.toml",
                "--seat",
                "lead=lead@pane",
            ],
        ] {
            assert!(
                parse_invocation(args.into_iter().map(OsString::from).collect())
                    .command
                    .is_err()
            );
        }
    }

    #[test]
    fn node_manages_enrollment_and_worker_manages_runtime() {
        assert!(
            Cli::try_parse_from([
                "azami",
                "worker",
                "start",
                "--config",
                "/absolute/worker.toml"
            ])
            .is_ok()
        );
        for action in ["stop", "restart"] {
            assert!(
                Cli::try_parse_from(["azami", "worker", action]).is_ok(),
                "{action}"
            );
        }
        for action in [
            "install",
            "status",
            "uninstall",
            "recover",
            "forget",
            "revoke",
            "trust-import",
        ] {
            assert!(
                Cli::try_parse_from(["azami", "worker", action]).is_err(),
                "{action}"
            );
        }
        for args in [
            vec!["node", "add", "https://example.invalid"],
            vec!["node", "show"],
            vec!["node", "delete"],
        ] {
            assert!(Cli::try_parse_from(["azami"].into_iter().chain(args)).is_ok());
        }
        for args in [
            vec![
                "node",
                "add",
                "trust",
                "fixture.json",
                "--config",
                "worker.toml",
            ],
            vec![
                "node",
                "delete",
                "https://example.invalid",
                "--config",
                "worker.toml",
            ],
            vec!["node", "add", "https://example.invalid", "--code", "TEST"],
            vec!["node", "add", "https://example.invalid", "--service"],
            vec!["node", "delete", "https://example.invalid"],
            vec!["node", "add", "trust", "fixture.json"],
            vec![
                "node",
                "add",
                "https://example.invalid",
                "--ca",
                "fixture.pem",
            ],
        ] {
            assert!(
                parse_invocation(
                    ["azami"]
                        .into_iter()
                        .chain(args.iter().copied())
                        .map(OsString::from)
                        .collect()
                )
                .command
                .is_err(),
                "{args:?}"
            );
        }
        assert!(
            Cli::try_parse_from(["azami", "worker", "join", "https://example.invalid"]).is_err()
        );
        assert!(Cli::try_parse_from(["azami", "worker", "install", "--token", "example"]).is_err());
    }

    #[test]
    fn task_wait_allows_selector_omission_and_rejects_invalid_timeout() {
        assert!(Cli::try_parse_from(["azami", "task", "wait", "--team", "run:x"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "azami",
                "task",
                "wait",
                "task:a",
                "--team",
                "run:x",
                "--progress"
            ])
            .is_ok()
        );
        for args in [
            vec![
                "azami",
                "task",
                "wait",
                "task:a",
                "--team",
                "run:x",
                "--timeout",
                "0",
            ],
            vec!["azami", "assign", "wait", "task:a"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
    }

    #[test]
    fn formation_assignment_commands_keep_raw_binding_out_of_arguments() {
        let cases: &[&[&str]] = &[
            &[
                "task",
                "close",
                "assignment-1",
                "--team",
                "run-1",
                "--command-id",
                "close-1",
            ],
            &[
                "task",
                "create",
                "--team",
                "run-1",
                "reviewer",
                "--summary",
                "Review",
                "--acceptance",
                "Pass",
            ],
            &[
                "task",
                "write",
                "--team",
                "run-1",
                "assignment-1",
                "--kind",
                "result",
            ],
            &[
                "task",
                "list",
                "--team",
                "run-1",
                "--after",
                "v1:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef:7",
            ],
            &["team", "show", "run-1"],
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
    fn run_seat_help_explains_add_replace_remove_in_both_languages() {
        for language in [Language::English, Language::Japanese] {
            let error = help::command(language)
                .try_get_matches_from(["azami", "member", "add", "--help"])
                .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::DisplayHelp);
            let text = error.to_string();
            for required in ["Formation", "identity_pending", "azami pane list", "--team"] {
                assert!(text.contains(required), "{text}");
            }
            let (ready, check, previous) = if language == Language::Japanese {
                (
                    "会話が始まる前でも追加できます",
                    "エージェントが動いているか",
                    "1 ターン終えて",
                )
            } else {
                (
                    "before its conversation starts",
                    "an agent is running",
                    "complete one turn",
                )
            };
            for required in [ready, check] {
                assert!(text.contains(required), "{text}");
            }
            assert!(!text.contains(previous), "{text}");
            let commands: Vec<_> = text
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with("azami "))
                .collect();
            assert_eq!(
                commands,
                [
                    "azami member add review@review-pane",
                    "azami member add --new-role docs@docs-pane",
                ],
            );
            assert!(
                text.find(commands[1]).unwrap() < text.find("--new-role <ROLE[@LABEL]>").unwrap()
            );
            for command in commands {
                assert!(
                    Cli::try_parse_from(command.split_whitespace()).is_ok(),
                    "{command}"
                );
            }
        }
    }

    #[test]
    fn introductory_examples_follow_setup_order_and_parse_without_dispatch() {
        for language in [Language::English, Language::Japanese] {
            let text = crate::catalog::cached_product_catalog(language)
                .unwrap()
                .render("cli-example", &[])
                .unwrap();
            let commands: Vec<_> = text
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with("azami "))
                .collect();
            assert_eq!(
                commands,
                [
                    "azami server start --help",
                    "azami setup --help",
                    "azami worker start --help",
                    "azami pane list --help",
                    "azami team create --help",
                    "azami task create --help",
                ]
            );
            for command in commands {
                let error = Cli::try_parse_from(command.split_whitespace())
                    .err()
                    .unwrap();
                assert_eq!(
                    error.kind(),
                    clap::error::ErrorKind::DisplayHelp,
                    "{command}"
                );
            }
        }
    }

    #[test]
    fn obsolete_assignment_commands_and_option_are_rejected() {
        for action in ["create", "close", "cancel", "read"] {
            assert!(Cli::try_parse_from(["azami", "assign", action]).is_err());
        }
        let prefix = [
            "azami", "task", "write", "--team", "run:old", "--kind", "result",
        ];
        assert!(
            Cli::try_parse_from(prefix.into_iter().chain(["--assignment", "assignment:old"]))
                .is_err()
        );
        assert!(Cli::try_parse_from(prefix.into_iter().chain(["assignment:old"])).is_ok());
    }

    #[test]
    fn task_create_accepts_new_work_without_completion_conditions() {
        for language in [Language::English, Language::Japanese] {
            let help = crate::help::command(language)
                .find_subcommand_mut("task")
                .unwrap()
                .find_subcommand_mut("create")
                .unwrap()
                .render_long_help()
                .to_string();
            assert!(help.contains("id=MEMBER_ID"), "{help}");
        }
        for options in [
            &[][..],
            &["-c", "original"][..],
            &["--acceptance", "Reviewed"][..],
        ] {
            let parsed = parse_invocation(
                ["azami", "task", "create", "reviewer", "--summary", "Review"]
                    .into_iter()
                    .chain(options.iter().copied())
                    .map(OsString::from)
                    .collect(),
            );
            assert!(parsed.command.is_ok(), "{options:?}");
        }
    }

    #[test]
    fn assignment_creation_group_covers_every_creation_argument() {
        use std::collections::BTreeSet;

        let command = CreateTaskArgs::augment_args(clap::Command::new("task create"));
        let group = command
            .get_groups()
            .find(|group| Some(group.get_id().clone()) == CreateTaskArgs::group_id())
            .unwrap();
        assert_eq!(
            group.get_args().collect::<BTreeSet<_>>(),
            command.get_arguments().map(clap::Arg::get_id).collect(),
        );
    }

    #[test]
    fn assignment_cli_routes_only_one_intent() {
        for action in ["create", "close", "cancel", "read"] {
            let mut root = Cli::command();
            let task = root.find_subcommand_mut("task").unwrap();
            assert!(task.find_subcommand(action).is_some());
        }
        for args in [
            vec!["azami", "assign"],
            vec!["azami", "task"],
            vec!["azami", "task", "create", "close"],
        ] {
            assert!(
                parse_invocation(args.into_iter().map(OsString::from).collect())
                    .command
                    .is_err()
            );
        }
        for args in [
            &["close", "assignment-1", "--team", "run-1"][..],
            &["task", "create", "--team", "run-1"][..],
            &[
                "task",
                "create",
                "--summary",
                "Review",
                "close",
                "assignment-1",
                "--team",
                "run-1",
            ][..],
        ] {
            assert!(
                parse_invocation(
                    std::iter::once("azami")
                        .chain(args.iter().copied())
                        .map(OsString::from)
                        .collect()
                )
                .command
                .is_err(),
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
    hook_settings::apply_agent_hooks(codex_socket, true, None)
}

/// Return the selected provider's settings path using the hook installer's rules.
pub fn agent_hook_settings_path(agent: HookAgent) -> Option<PathBuf> {
    hook_settings::provider_path(agent)
}

/// Check the provider's hook settings without editing them.
pub fn inspect_agent_hook_settings(agent: HookAgent) -> Result<(), Failure> {
    hook_settings::inspect_agent_settings(agent)
}

/// Register the same receipt hooks for only the selected provider.
pub fn install_agent_hooks_for(
    agent: HookAgent,
    codex_socket: Option<&std::path::Path>,
) -> Result<HookSettingsResult, Failure> {
    hook_settings::apply_agent_hooks(codex_socket, true, Some(agent))
}

/// Atomically replace the installed hook's latest failure diagnostic.
///
/// # Errors
/// Returns an I/O error if the record cannot be written in the provider directory.
pub fn record_hook_failure(home: &std::path::Path, diagnostic: &str) -> std::io::Result<()> {
    use std::io::Write as _;

    let mut pending = tempfile::NamedTempFile::new_in(home)?;
    writeln!(pending, "{diagnostic}")?;
    pending
        .persist(home.join("azami-hook-receipt-error.log"))
        .map_err(|failure| failure.error)?;
    Ok(())
}

/// Remove Azami-managed receipt handlers from both provider settings files.
pub fn uninstall_agent_hooks(
    codex_socket: Option<&std::path::Path>,
) -> Result<HookSettingsResult, Failure> {
    hook_settings::apply_agent_hooks(codex_socket, false, None)
}

#[cfg(all(test, unix))]
mod hook_install_tests {
    use super::hook_settings::receipt_hook_command;

    #[test]
    fn generated_hook_quotes_its_path_and_tolerates_a_missing_binary() {
        use std::process::Command;

        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("-Azami's\nbinary");
        crate::executable_fixture::write_executable(
            &executable,
            "#!/bin/sh\n[ \"$#:$1\" = 1:hook-receipt ] && : > invoked\necho diagnostic >&2\nexit 2\n",
            0o700,
        );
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
    /// Present only on the qualified Claude hook payload.
    pub claude_prompt_id: Option<String>,
}

/// Read the Claude hook payload once, retaining a positive clear transition.
pub fn read_claude_hook(input: impl std::io::Read) -> Option<ClaudeHook> {
    let event: HookInput = serde_json::from_reader(std::io::BufReader::new(input)).ok()?;
    let clear = |field| {
        event.fields.get(field).and_then(serde_json::Value::as_str) == Some("clear")
            && !event.session_id.is_empty()
    };
    match hook_settings::claude_session_start(&event) {
        Some(hook_settings::ClaudeSessionStart::Clear) => {
            return Some(ClaudeHook::ClearStart(event.session_id));
        }
        Some(
            hook_settings::ClaudeSessionStart::Launch | hook_settings::ClaudeSessionStart::Fork,
        ) => {
            return Some(ClaudeHook::Observed(event.session_id));
        }
        None if event.hook_event_name == "SessionEnd" && clear("reason") => {
            return Some(ClaudeHook::ClearEnd(event.session_id));
        }
        None => {}
    }
    parse_hook_submission(event).map(ClaudeHook::Prompt)
}

pub enum ClaudeHook {
    ClearStart(String),
    ClearEnd(String),
    Observed(String),
    Prompt(HookSubmission),
}

/// Return the observed prompt and session for the acceptance event alone.
pub fn read_hook_submission(input: impl std::io::Read) -> Option<HookSubmission> {
    parse_hook_submission(serde_json::from_reader(std::io::BufReader::new(input)).ok()?)
}

#[derive(serde::Deserialize)]
struct HookInput {
    hook_event_name: String,
    session_id: String,
    prompt: Option<String>,
    #[serde(flatten)]
    fields: serde_json::Map<String, serde_json::Value>,
}

fn parse_hook_submission(mut event: HookInput) -> Option<HookSubmission> {
    if event.hook_event_name != "UserPromptSubmit" || event.session_id.trim().is_empty() {
        return None;
    }
    let claude_prompt_id = if event.fields.len() == 4
        && ["cwd", "permission_mode", "transcript_path"]
            .into_iter()
            .all(|field| {
                event
                    .fields
                    .get(field)
                    .is_some_and(serde_json::Value::is_string)
            }) {
        match event.fields.remove("prompt_id") {
            Some(serde_json::Value::String(id)) => Some(id),
            _ => None,
        }
    } else {
        None
    };
    Some(HookSubmission {
        session_id: event.session_id,
        prompt: event.prompt?,
        claude_prompt_id,
    })
}

#[cfg(test)]
mod receipt_hook_input_tests {
    use super::{ClaudeHook, read_claude_hook, read_hook_submission};

    #[test]
    fn only_a_clear_session_start_produces_transition_evidence() {
        let clear = r#"{"hook_event_name":"SessionStart","session_id":"next","source":"clear"}"#;
        assert!(
            matches!(read_claude_hook(clear.as_bytes()), Some(ClaudeHook::ClearStart(id)) if id == "next")
        );
        for source in ["startup", "resume", "fork"] {
            assert!(matches!(
                read_claude_hook(clear.replace("clear", source).as_bytes()),
                Some(ClaudeHook::Observed(id)) if id == "next"
            ));
        }
        assert!(read_claude_hook(clear.replace("clear", "compact").as_bytes()).is_none());
        let end = r#"{"hook_event_name":"SessionEnd","session_id":"old","reason":"clear"}"#;
        assert!(
            matches!(read_claude_hook(end.as_bytes()), Some(ClaudeHook::ClearEnd(id)) if id == "old")
        );
        assert!(read_hook_submission(clear.as_bytes()).is_none());
    }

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

    #[test]
    fn a_changed_hook_payload_keeps_receipts_but_has_no_use_identity() {
        let json = r#"{"hook_event_name":"UserPromptSubmit","session_id":"observed","prompt":"body","transcript_path":"fixture","cwd":"fixture","permission_mode":"default","prompt_id":"prompt"}"#;
        assert_eq!(
            read_hook_submission(json.as_bytes())
                .unwrap()
                .claude_prompt_id
                .as_deref(),
            Some("prompt")
        );
        let changed = json.replace(
            r#""prompt_id":"prompt""#,
            r#""prompt_id":"prompt","new_field":true"#,
        );
        let submission = read_hook_submission(changed.as_bytes()).unwrap();
        assert!(submission.claude_prompt_id.is_none());
        assert_eq!(submission.prompt, "body");
    }
}

#[cfg(test)]
mod noun_command_tests {
    use super::*;
    use clap::{CommandFactory, error::ErrorKind};

    #[test]
    fn moved_paths_require_actions_and_preserve_global_flags_and_values() {
        Cli::command().debug_assert();
        for args in [
            vec!["pane", "list"],
            vec!["team", "show", "run:fixture"],
            vec!["server", "start", "--bind-address", "0.0.0.0"],
            vec![
                "server",
                "--config",
                "with spaces.toml",
                "start",
                "--listen",
                "127.0.0.1:7420",
            ],
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            vec!["server", "stop", "--config", "with spaces.toml"],
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            vec!["server", "restart", "--config", "with spaces.toml"],
            vec!["server", "show", "--config", "with spaces.toml"],
            vec![
                "server",
                "show",
                "config",
                "--config",
                "with spaces.toml",
                "--bind-address",
                "0.0.0.0",
            ],
            vec!["worker", "start", "--config", "with spaces.toml"],
            vec!["node", "add", "https://example.test"],
            vec!["node", "show"],
            vec!["node", "delete"],
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            vec!["server", "node", "list"],
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            vec!["server", "node", "delete", "node:fixture"],
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            vec!["server", "node", "delete", "--all"],
            vec!["worker", "stop"],
            vec!["hooks", "install"],
            vec!["hooks", "uninstall"],
            vec!["task", "list", "--team", "fixture"],
            vec![
                "task", "write", "--team", "fixture", "fixture", "--kind", "result",
            ],
            vec!["hook-receipt"],
        ] {
            for language in ["en", "ja"] {
                let argv = ["azami", "--lang", language, "--json"]
                    .into_iter()
                    .chain(args.iter().copied());
                assert!(Cli::try_parse_from(argv).is_ok(), "{args:?}");
            }
        }
        for args in [
            vec!["status", "--team", "fixture"],
            vec!["run", "panes"],
            vec!["server"],
            vec!["server", "--check-ready"],
            vec!["server", "check-ready"],
            vec!["server", "check-config"],
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            vec!["server", "node", "list"],
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            vec!["server", "node", "delete", "node:fixture"],
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            vec!["server", "node", "delete", "--all"],
            vec!["server", "trust-export", "https://example.test"],
            vec!["server", "show", "trust", "https://example.test"],
            vec!["server", "--listen", "127.0.0.1:7420"],
            vec!["worker"],
            vec!["install", "hooks"],
            vec!["uninstall", "hooks"],
            vec!["server", "show", "--listen", "127.0.0.1:7420"],
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            vec!["server", "stop"],
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            vec!["server", "restart"],
            vec!["team", "abandon-input"],
            vec!["server", "migrate"],
            vec!["server", "start", "--", "--json"],
        ] {
            let error = Cli::try_parse_from(["azami"].into_iter().chain(args.iter().copied()))
                .err()
                .expect("old/invalid path rejected");
            assert_ne!(error.kind(), ErrorKind::DisplayHelp, "{args:?}");
        }
    }

    #[test]
    fn retired_cli_forms_refuse_before_dispatch_and_offer_current_help() {
        let cases = [
            ("report", "task write task:a --kind result"),
            ("inbox", "message read"),
            (
                "run start",
                "team create example --formation formation.toml --seat lead=lead@pane",
            ),
            ("run status", "team show run:a"),
            ("run seat", "member add reviewer@pane"),
            ("run end", "team close run:a"),
            ("run panes", "pane list"),
            ("target list", "pane list"),
            ("team seat", "member add reviewer@pane"),
            ("team abandon-input", "team show run:a"),
            ("member current", "member show"),
            ("member self", "member show"),
            ("member coordinator", "member show"),
            ("member reconnect reviewer", "member move reviewer"),
            ("member restart reviewer --fresh", "member move reviewer"),
            (
                "member add --add reviewer=reviewer@pane",
                "member add reviewer@pane",
            ),
            ("member delete --member reviewer", "member delete reviewer"),
            (
                "member move --move review=reviewer",
                "member move reviewer --role review",
            ),
            ("member move --here reviewer", "member move reviewer"),
            (
                "member move reviewer --member second",
                "member move reviewer",
            ),
            ("member move reviewer --pane p2", "member move reviewer p2"),
            (
                "member move reviewer --reconcile",
                "member move reviewer --command-id move",
            ),
            (
                "team create --team example --formation formation.toml",
                "team create example --formation formation.toml --seat lead=lead@pane",
            ),
            ("team show --team run:a", "team show run:a"),
            (
                "team rename --team run:a --name example",
                "team rename run:a --name example",
            ),
            ("team close --team run:a", "team close run:a"),
            ("team show run:a --as-member reviewer", "team show run:a"),
            ("task report", "task read task:a"),
            ("task reports", "task list"),
            (
                "task create --member reviewer --summary work",
                "task create reviewer --summary work --acceptance done",
            ),
            ("task read --task task:a", "task read task:a"),
            (
                "task write --task task:a --kind result",
                "task write task:a --kind result",
            ),
            ("task wait --task task:a", "task wait task:a"),
            (
                "task cancel --task task:a --reason withdrawn",
                "task cancel task:a --reason withdrawn",
            ),
            ("task close --task task:a", "task close task:a"),
            ("task list --run run:a", "task list --team run:a"),
            ("pane list --machine node:fixture", "pane list"),
            ("message list --sent", "message list"),
            (
                "message write member --member reviewer",
                "message write member reviewer",
            ),
            (
                "message write member --member-id reviewer",
                "message write member id=reviewer",
            ),
            ("message write --all", "message write coordinator"),
            (
                "message write --all-coordinators",
                "message write coordinator",
            ),
            (
                "worker join https://example.test --code code",
                "node add https://example.test",
            ),
            (
                "worker pairing https://example.test",
                "node add https://example.test",
            ),
            (
                "worker recover https://example.test",
                "node add https://example.test",
            ),
            (
                "worker trust-import cert.pem --config worker.toml",
                "node add https://example.test",
            ),
            (
                "worker forget https://example.test --config worker.toml",
                "node delete",
            ),
            ("worker stop --config worker.toml", "worker stop"),
            ("worker restart --config worker.toml", "worker restart"),
            ("worker --config worker.toml stop", "worker stop"),
            ("worker --config worker.toml restart", "worker restart"),
            (
                "worker --config worker.toml start",
                "worker start --config worker.toml",
            ),
            ("server --check-ready", "server show"),
            ("worker status", "node show"),
            ("worker install", "node add https://example.test"),
            ("worker uninstall", "node delete"),
            (
                "worker join https://example.test --replace",
                "node add https://example.test --replace",
            ),
            ("team show run:a --as-team run:b", "team show run:a"),
            ("member delete --vacate reviewer", "member delete reviewer"),
            (
                "member move --reseat review=reviewer",
                "member move reviewer --role review",
            ),
            (
                "message write @all-coordinators",
                "message write all-coordinators",
            ),
            ("server check-config", "server show config"),
            ("server check-ready", "server show"),
            ("server migrate", "server start"),
            ("server trust-export https://example.test", "server show"),
            ("server show trust https://example.test", "server show"),
            ("config explain", "config show"),
            ("config plugin enable herdr", "plugin install herdr"),
            ("config plugin disable herdr", "plugin uninstall herdr"),
            ("config plugin remove herdr", "plugin uninstall herdr"),
            ("hooks show", "config show"),
            ("hooks delete", "hooks uninstall"),
            ("skills delete", "skills uninstall"),
            ("plugin delete herdr", "plugin uninstall herdr"),
            ("skills show member", "skills read member"),
            ("skills status", "skills show"),
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            ("agent run codex", "agent create codex"),
        ];
        let parse = |lang, command: &str| {
            parse_invocation(
                ["azami", "--lang", lang, "--json"]
                    .into_iter()
                    .chain(command.split_whitespace())
                    .map(OsString::from)
                    .collect(),
            )
        };
        let mut failures = Vec::new();
        let mut check_refusal = |lang, retired: &str| {
            let invocation = parse(lang, retired);
            let Err(failure) = invocation.command else {
                failures.push(format!("{lang}: retired spelling is accepted: {retired}"));
                return;
            };
            let report = failure.report();
            if !invocation.json || report.exit_code != 2 || report.next_commands.is_empty() {
                failures.push(format!("{lang}: {retired}: {failure:?}"));
            }
            for help in &report.next_commands {
                let parsed = help::command(invocation.language)
                    .try_get_matches_from(help.split_whitespace());
                if !help.starts_with("azami ")
                    || !matches!(parsed, Err(error) if error.kind() == ErrorKind::DisplayHelp)
                {
                    failures.push(format!(
                        "{lang}: {retired} suggests unavailable help: {help}"
                    ));
                }
            }
        };
        let mut replacements = Vec::new();
        for lang in ["en", "ja"] {
            for (retired, current) in cases {
                check_refusal(lang, retired);
                let parsed = parse(lang, current);
                if !matches!(parsed.command, Ok(Some(_))) {
                    replacements.push(format!(
                        "{lang}: {retired} -> {current}: {:?}",
                        parsed.command.err()
                    ));
                }
            }
            for (object, plural) in [
                ("team", "teams"),
                ("member", "members"),
                ("task", "tasks"),
                ("pane", "panes"),
                ("message", "messages"),
            ] {
                for retired in [
                    format!("{plural} list"),
                    format!("{plural} ls"),
                    format!("{object} ls"),
                    format!("help {plural}"),
                ] {
                    check_refusal(lang, &retired);
                }
            }
        }
        failures.extend(replacements);
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn help_groups_preparation_without_exposing_removed_paths() {
        for language in [Language::English, Language::Japanese] {
            let mut root = help::command(language);
            let text = root.render_help().to_string();
            let routine = &text;
            assert!(text.contains("azami help setup"), "{text}");
            for command in ["team", "member", "task", "pane", "skills"] {
                assert!(
                    routine
                        .lines()
                        .any(|line| line.trim_start().starts_with(&format!("{command} "))),
                    "{text}"
                );
            }
            let preparation = help::topic(language, Some("setup"));
            for command in ["server", "worker", "hooks", "config", "skills"] {
                assert!(preparation.contains(command), "{preparation}");
                if command != "skills" {
                    assert!(
                        !text
                            .lines()
                            .any(|line| line.trim_start().starts_with(&format!("{command} "))),
                        "{text}"
                    );
                }
            }
            for command in ["status", "install", "uninstall", "formation"] {
                assert!(
                    !text
                        .lines()
                        .any(|line| line.trim_start().starts_with(&format!("{command} "))),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn container_entrypoint_cmd_and_probe_parse_without_dispatch() {
        let dockerfile = include_str!("../../azami/Dockerfile");
        let instruction = |prefix: &str| -> Vec<String> {
            serde_json::from_str(
                dockerfile
                    .lines()
                    .find_map(|line| line.strip_prefix(prefix))
                    .unwrap(),
            )
            .unwrap()
        };
        // The context has no Git metadata; without these the build is "unknown".
        let (before_build, _) = dockerfile.split_once("cargo build --locked").unwrap();
        for input in ["AZAMI_BUILD_COMMIT", "AZAMI_BUILD_SOURCE_STATE"] {
            assert!(before_build.contains(&format!("ARG {input}\n")), "{input}");
        }
        let entry = instruction("ENTRYPOINT ");
        assert_eq!(entry, ["azami", "server"]);
        let default = instruction("CMD ");
        for cmd in [
            default,
            vec!["show".into()],
            vec!["start".into(), "--listen".into(), "0.0.0.0:8320".into()],
        ] {
            assert!(Cli::try_parse_from(entry.iter().cloned().chain(cmd)).is_ok());
        }
        let compose = include_str!("../../../deploy/compose.yaml");
        let probe: Vec<String> = serde_json::from_str(
            compose
                .lines()
                .find_map(|line| line.trim().strip_prefix("test: "))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(probe[0], "CMD");
        assert!(Cli::try_parse_from(&probe[1..]).is_ok());
        let workflow = include_str!("../../../.github/workflows/server-image-check.yml");
        assert!(workflow.contains("docker exec azami-smoke-api azami server show"));
        assert!(!workflow.contains("--check-ready"));
    }
}

#[cfg(all(test, unix))]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
