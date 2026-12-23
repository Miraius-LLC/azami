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
    /// Restore a Member's seat after its agent session changes.
    Rebind(RebindArgs),
    /// Recover your seat after Claude restarts in the same live pane.
    Reconnect(ReconnectArgs),
    /// Open a new Claude Code conversation after the person exits the old one.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Restart(RestartArgs),
    /// Discover all active seats for the current local pane.
    #[command(name = "show")]
    Current(ShowArgs),
    /// List authorized Member rows in the selected Team.
    #[command(alias = "ls")]
    List(ListArgs),
}

#[derive(Args)]
pub struct RebindArgs {
    /// Exact Member or occupied Role ID. Use the original Member ID to reconcile.
    pub member: String,
    /// Exact reference from the preview. Omit it to show candidate replacements.
    pub target: Option<String>,
    /// Select the Team by name or immutable ID.
    #[arg(long, value_name = "NAME-OR-ID")]
    pub team: Option<String>,
    /// Restore the owning Operator's coordinator. Requires an immutable Team ID.
    #[arg(long, requires = "team")]
    pub operator: bool,
    /// With --operator and no TARGET, inspect the original Command ID without writing.
    #[arg(long)]
    pub command_id: Option<String>,
    /// Inspect the original ID and confirmed target without writing.
    #[arg(long, requires_all = ["command_id", "target", "team"], conflicts_with = "operator")]
    pub reconcile: bool,
}

impl RebindArgs {
    pub fn command_id(&self) -> Option<String> {
        self.command_id.clone().or_else(|| {
            self.target
                .as_ref()
                .map(|_| crate::formation::new_command_id("rebind"))
        })
    }
}

#[derive(Args)]
pub struct ReconnectArgs {
    /// Select an eligible Team by immutable ID.
    #[arg(long, value_name = "TEAM-ID")]
    pub team: Option<String>,
    /// Look up the outcome of an earlier request without writing.
    #[arg(long, value_name = "COMMAND-ID", conflicts_with = "team")]
    pub command_id: Option<String>,
}

impl ReconnectArgs {
    pub fn request_id(&self) -> String {
        self.command_id
            .clone()
            .unwrap_or_else(|| crate::formation::new_command_id("reconnect"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{}", self.code())]
pub enum ReconnectFailure {
    WorkerUnavailable,
    Unsupported,
    CallerUnverified,
    DestinationPending,
    SourceAlive,
    SourceUnknown,
    MissingHistory,
    DifferentTerminal,
    NoPlacement,
    Ambiguous,
    CannotConfirm,
}

impl ReconnectFailure {
    pub fn code(self) -> &'static str {
        match self {
            Self::WorkerUnavailable => "reconnect_worker_unavailable",
            Self::Unsupported => "reconnect_unsupported",
            Self::CallerUnverified => "reconnect_caller_unverified",
            Self::DestinationPending => "reconnect_destination_pending",
            Self::SourceAlive => "reconnect_source_alive",
            Self::SourceUnknown => "reconnect_source_unknown",
            Self::MissingHistory => "reconnect_missing_history",
            Self::DifferentTerminal => "reconnect_different_terminal",
            Self::NoPlacement => "reconnect_no_placement",
            Self::Ambiguous => "reconnect_ambiguous",
            Self::CannotConfirm => "reconnect_cannot_confirm",
        }
    }

    pub fn retry_safe(self) -> bool {
        matches!(self, Self::DestinationPending)
    }
}

pub fn rebind_message(language: Language, suffix: &str) -> String {
    let key = format!("cli-member-rebind-{suffix}");
    product_message(language, &key)
        .or_else(|| product_message(Language::English, &key))
        .unwrap_or(key)
}

#[derive(Args)]
pub struct RestartArgs {
    /// The current Member whose terminal the coordinator wants to restart.
    #[arg(required = true)]
    pub member: String,
    /// Select the Team by name or immutable ID.
    #[arg(long)]
    pub team: Option<String>,
    /// Open a fresh conversation and seat a new Member in the same Role.
    /// Without a verified Worker observation, only local launch is available.
    #[arg(
        long,
        required_unless_present = "command_id",
        conflicts_with = "command_id"
    )]
    pub fresh: bool,
    /// Inspect an existing request without starting another conversation.
    #[arg(long, requires = "team")]
    pub command_id: Option<String>,
}

#[derive(Args)]
pub struct ListArgs {
    /// Select the Team by name or immutable ID.
    #[arg(long, value_name = "NAME-OR-ID")]
    pub team: Option<String>,
    #[arg(value_name = "NAME-OR-ID")]
    pub positional: Option<String>,
    #[arg(long)]
    pub operator: bool,
}
impl ListArgs {
    pub(crate) fn normalize(&mut self) -> Result<(), Failure> {
        if let (Some(a), Some(b)) = (&self.team, &self.positional)
            && a != b
        {
            return Err(Failure::InvalidArguments);
        }
        self.team = self.team.take().or(self.positional.take());
        if self.operator && self.team.is_none() {
            return Err(Failure::InvalidArguments);
        }
        Ok(())
    }
}

/// A displayed Member target never selects the verified caller.
#[derive(Args)]
pub struct ShowArgs {
    /// Select the Team by name or immutable ID.
    #[arg(long = "team", value_name = "NAME-OR-ID")]
    pub team: Option<String>,
    #[arg(value_name = "MEMBER")]
    pub positional: Option<String>,
    #[arg(long)]
    pub member: Option<String>,
    #[arg(long)]
    pub operator: bool,
    #[arg(skip)]
    pub equivalent: Option<String>,
}

impl ShowArgs {
    pub(crate) fn normalize(&mut self) -> Result<(), crate::Failure> {
        if let (Some(a), Some(b)) = (&self.positional, &self.member)
            && a != b
        {
            if [a.as_str(), b.as_str()]
                .iter()
                .any(|value| matches!(*value, "self" | "coordinator"))
            {
                self.equivalent = Some(a.clone());
            } else {
                return Err(crate::Failure::InvalidArguments);
            }
        }
        self.member = self.member.take().or(self.positional.take());
        if self.operator
            && (self.team.is_none() || self.member.as_deref().is_none_or(|target| target == "self"))
        {
            return Err(Failure::InvalidArguments);
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Seat {
    #[serde(rename = "team_id")]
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
                "azami team show --team {}",
                quote_shell_word(&seat.run_id)
            )],
            run_id: seat.run_id,
            member_id: seat.member_id,
            role: seat.role,
        })
        .collect::<Vec<_>>();
    let empty = seats.is_empty();
    const SEATING_HELP: &str = "azami help team";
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
                    next_commands: if empty { vec![SEATING_HELP] } else { vec![] },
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
            "Team: {} | Member: {} | Role: {}\nnext: {}",
            seat.run_id, seat.member_id, seat.role, seat.next_commands[0]
        )
        .map_err(Failure::OutputFailed)?;
    }
    if empty {
        writeln!(output, "next: {SEATING_HELP}").map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

/// Resolve an exact Member ID or seated Role ID from already authorized rows.
pub fn select_overview_member<'a>(
    rows: impl Iterator<Item = &'a azami_client::RunMemberStatus>,
    target: &str,
) -> Option<&'a str> {
    azami_formation::select_member(
        target,
        rows.map(|row| {
            let role = if row.seat.is_set() {
                row.role_id.as_str()
            } else {
                ""
            };
            (row.member_id.as_str(), role, row.member_id.as_str())
        }),
    )
}

/// Filter only the server-authorized rows; a target cannot expand visibility.
pub fn select_overview(
    status: &azami_client::ReadRunStatusResponse,
    own_member: Option<&str>,
    target: Option<&str>,
) -> Result<azami_client::RunMemberOverview, Failure> {
    use azami_client::ClientError;
    let mut overview = status
        .member_overview
        .as_option()
        .cloned()
        .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))?;
    if !matches!(overview.scope.as_str(), "run" | "self") {
        return Err(Failure::MemberConnection(
            ClientError::MemberCredentialRejected,
        ));
    }
    if let Some(target) = target {
        if target == "coordinator" {
            if overview
                .members
                .iter()
                .any(|row| row.is_coordinator.is_none())
            {
                return Err(Failure::MemberConnection(ClientError::ProtocolIncompatible));
            }
            overview
                .members
                .retain(|row| row.is_coordinator == Some(true));
        } else {
            let target = if target == "self" {
                own_member.ok_or(Failure::InvalidArguments)?
            } else {
                target
            };
            let selected =
                select_overview_member(overview.members.iter(), target).map(str::to_owned);
            overview
                .members
                .retain(|row| selected.as_deref() == Some(row.member_id.as_str()));
        }
        if overview.members.len() != 1 {
            return Err(Failure::MemberConnection(
                ClientError::MemberCredentialRejected,
            ));
        }
    }
    Ok(overview)
}

pub fn write_overview(
    overview: &azami_client::RunMemberOverview,
    team: &str,
    own_member: Option<&str>,
    origin: &str,
    mut output: impl Write,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let context = crate::run_member_status::Context {
        run: team,
        member: own_member,
        origin,
    };
    let value = crate::run_member_status::overview(Some(overview), &context);
    if json {
        return crate::write_json(output, &serde_json::json!({"result":{"team_id":team,"member_overview":value},"actor":{"mode":if own_member.is_some(){"member"}else{"operator"},"team_id":team,"member_id":own_member}})).map_err(Failure::OutputFailed);
    }
    writeln!(
        output,
        "Team: {} | Actor: {}",
        team.escape_debug(),
        own_member.unwrap_or("Operator").escape_debug()
    )
    .map_err(Failure::OutputFailed)?;
    crate::run_member_status::write(&value, &context, output, language, 100)
}
