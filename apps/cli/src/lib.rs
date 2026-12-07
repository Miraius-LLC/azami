//! Command-line definitions shared by the azami executable and its help.

mod failure;

use std::{net::IpAddr, path::PathBuf};

use clap::{Parser, Subcommand};
pub use failure::{Failure, FailureReport};

#[derive(Parser)]
#[command(
    name = "azami",
    version,
    about = "Coordinate coding agents in formations."
)]
struct Cli {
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

/// Parse an invocation. Help and version requests print to stdout and return no command.
pub fn parse() -> Result<Option<Command>, Failure> {
    match Cli::try_parse() {
        Ok(Cli {
            command:
                Command::Server {
                    check_ready: true,
                    action: Some(ServerCommand::Migrate),
                    ..
                },
        }) => Err(Failure::InvalidArguments {
            message: "--check-ready cannot be used with migrate.",
            next_command: "azami server migrate --help",
        }),
        Ok(cli) => Ok(Some(cli.command)),
        Err(output) if !output.use_stderr() => {
            let _ = output.print();
            Ok(None)
        }
        Err(_) => Err(Failure::InvalidArguments {
            message: "Invalid command-line arguments.",
            next_command: "azami --help",
        }),
    }
}
