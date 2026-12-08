//! Command-line definitions shared by the azami executable and its help.

mod catalog;
mod failure;
pub mod formation_picker;
mod help;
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
    /// Help and version output is printed during parsing and has no command.
    pub command: Option<Command>,
}

/// Resolve presentation before parsing, independently of operational settings.
pub fn parse() -> Result<ParsedInvocation, Failure> {
    let args: Vec<_> = std::env::args_os().collect();
    let flag = leading_language(&args)?;
    let language = presentation::language(flag);
    let command = parse_command(args, language)?;
    Ok(ParsedInvocation { language, command })
}

fn leading_language(args: &[OsString]) -> Result<Option<&OsStr>, Failure> {
    let mut remaining = args.iter().skip(1);
    let language = match remaining.next() {
        Some(arg) if arg == "--lang" => {
            let value = remaining.next().ok_or_else(invalid_arguments)?;
            if value.as_encoded_bytes().starts_with(b"-") {
                return Err(invalid_arguments());
            }
            Some(value.as_os_str())
        }
        Some(arg) if arg.as_encoded_bytes().starts_with(b"--lang=") => {
            // Configuration treats a non-Unicode preference as unavailable.
            Some(
                arg.to_str()
                    .map_or(arg.as_os_str(), |arg| OsStr::new(&arg["--lang=".len()..])),
            )
        }
        Some(arg) if arg == "--" => return Ok(None),
        _ => None,
    };

    let misplaced = remaining
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--lang" || arg.as_encoded_bytes().starts_with(b"--lang="));
    if misplaced {
        return Err(invalid_arguments());
    }
    Ok(language)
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
        }) => Err(Failure::InvalidArguments {
            message: "--check-ready cannot be used with migrate.",
            next_command: "azami server migrate --help",
        }),
        Ok(cli) => Ok(Some(cli.command)),
        Err(output) if !output.use_stderr() => {
            let _ = output.print();
            Ok(None)
        }
        Err(_) => Err(invalid_arguments()),
    }
}

fn invalid_arguments() -> Failure {
    Failure::InvalidArguments {
        message: "Invalid command-line arguments.",
        next_command: "azami --help",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_language_leaves_arguments_after_the_terminator_untouched() {
        let args = ["azami", "--lang", "ja", "server", "--", "--lang=en"]
            .map(OsString::from)
            .to_vec();
        assert!(matches!(leading_language(&args), Ok(Some(language)) if language == "ja"));
        let terminated = ["azami", "--", "--lang=en"].map(OsString::from);
        assert!(matches!(leading_language(&terminated), Ok(None)));
    }
}
