//! Command-line definitions shared by the azami executable and its help.

mod catalog;
mod failure;
pub mod formation_picker;
mod help;
mod output;
mod presentation;

use std::{
    ffi::{OsStr, OsString},
    net::IpAddr,
    path::PathBuf,
};

use azami_i18n::Language;
pub use catalog::product_catalog;
use clap::{FromArgMatches, Parser, Subcommand};
pub use failure::{Failure, FailureReport};
pub use output::{SuccessReport, write_json};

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
    #[arg(long)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
pub enum Command {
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
    /// Start the Node Worker (planned).
    Worker,
    /// Serve the MCP endpoint over standard input and output (planned).
    Mcp,
}

#[derive(Subcommand)]
pub enum ServerCommand {
    /// Apply pending ledger migrations using the server's database settings.
    Migrate,
}

/// The presentation language and command selected for one invocation.
pub struct ParsedInvocation {
    pub language: Language,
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
    let json = remaining.first().is_some_and(|arg| arg == "--json");
    let misplaced = remaining
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--lang" || arg.as_encoded_bytes().starts_with(b"--lang="));
    let command = if flag.is_err() || misplaced {
        Err(Failure::InvalidArguments)
    } else {
        parse_command(args, language)
    };
    ParsedInvocation {
        language,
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

fn parse_command(args: Vec<OsString>, language: Language) -> Result<Option<Command>, Failure> {
    let result = help::command(language)
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    match result {
        Ok(Cli {
            command:
                Command::Server {
                    check_ready: true,
                    action: Some(ServerCommand::Migrate),
                    ..
                },
            ..
        }) => Err(Failure::InvalidMigrationOptions),
        Ok(cli) => Ok(Some(cli.command)),
        Err(output) if !output.use_stderr() => {
            let _ = output.print();
            Ok(None)
        }
        Err(_) => Err(Failure::InvalidArguments),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_output_survives_a_command_parse_failure() {
        for args in [
            &["azami", "--lang", "ja", "--json", "unknown"][..],
            &["azami", "--lang=ja", "--json", "unknown"][..],
        ] {
            let invocation = parse_invocation(args.iter().map(OsString::from).collect());
            assert_eq!(invocation.language, Language::Japanese);
            assert!(invocation.json);
            assert!(matches!(invocation.command, Err(Failure::InvalidArguments)));
        }
    }
}
