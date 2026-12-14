//! Presentation of verified seats; never selects an actor or issues credentials.
use std::io::Write;

use azami_client::DiscoveredMemberSeat;
use clap::{Args, Subcommand};
use serde::Serialize;

use crate::{
    Failure, Language, SuccessReport, output::product_message, quote_shell_word, write_json,
};

#[derive(Subcommand)]
pub enum MemberCommand {
    /// Add Members to vacant Roles atomically.
    Add(crate::member_commands::Add),
    /// Remove explicitly selected Members without deleting history.
    Delete(crate::member_commands::Delete),
    /// Move Members to destination Roles; unfinished Tasks prevent moving.
    Move(crate::member_commands::Move),
    /// Discover all active seats for the current local pane.
    #[command(name = "show")]
    Current(ShowArgs),
}

/// A displayed Member target never selects the verified caller.
#[derive(Args)]
pub struct ShowArgs {
    #[arg(long = "team")]
    pub team: Option<String>,
    #[arg(value_name = "MEMBER")]
    pub positional: Option<String>,
    #[arg(long)]
    pub member: Option<String>,
    #[arg(long)]
    pub operator: bool,
}

impl ShowArgs {
    pub(crate) fn normalize(&mut self) -> Result<(), crate::Failure> {
        if let (Some(a), Some(b)) = (&self.positional, &self.member) {
            if a != b {
                return Err(crate::Failure::InvalidArguments);
            }
        }
        self.member = self.member.take().or(self.positional.take());
        Ok(())
    }
}

#[derive(Serialize)]
struct Seat {
    run_id: String,
    member_id: String,
    role: String,
    next_commands: Vec<String>,
}

#[derive(Serialize)]
struct Identity {
    seats: Vec<Seat>,
    guidance: Option<String>,
    next_commands: Vec<&'static str>,
}

/// Render only a complete, verified discovery result.
///
/// # Errors
/// Returns the shared output error if the destination cannot be written.
pub fn write_current(
    mut seats: Vec<DiscoveredMemberSeat>,
    mut output: impl Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    seats.sort_by(|a, b| (&a.run_id, &a.member_id).cmp(&(&b.run_id, &b.member_id)));
    let seats = seats
        .into_iter()
        .map(|seat| Seat {
            next_commands: vec![format!(
                "azami run status --run {} --as-member {}",
                quote_shell_word(&seat.run_id),
                quote_shell_word(&seat.member_id)
            )],
            run_id: seat.run_id,
            member_id: seat.member_id,
            role: seat.role,
        })
        .collect::<Vec<_>>();
    let empty = seats.is_empty();
    let message = |language, key| {
        product_message(language, key)
            .or_else(|| product_message(Language::English, key))
            .expect("bundled identity message")
    };
    if json {
        return write_json(
            output,
            &SuccessReport {
                result: Identity {
                    seats,
                    guidance: empty.then(|| message(Language::English, "cli-member-current-empty")),
                    next_commands: if empty {
                        vec!["azami member current"]
                    } else {
                        vec![]
                    },
                },
            },
        )
        .map_err(Failure::OutputFailed);
    }
    let key = match seats.len() {
        0 => "cli-member-current-empty",
        1 => "cli-member-current-one",
        _ => "cli-member-current-many",
    };
    writeln!(output, "{}", message(language, key)).map_err(Failure::OutputFailed)?;
    for seat in seats {
        writeln!(
            output,
            "Run: {} | Member: {} | Role: {}\nnext: {}",
            seat.run_id, seat.member_id, seat.role, seat.next_commands[0]
        )
        .map_err(Failure::OutputFailed)?;
    }
    if empty {
        writeln!(output, "next: azami member current").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
