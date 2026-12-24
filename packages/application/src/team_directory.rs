//! Team directory authorization against a single Ledger snapshot.

use std::collections::BTreeSet;

use crate::{LoadRunError, RunAuthorizationError, RunIntent, RunLifecycle, RunPrincipal};
use azami_formation::{RoleId, Run};
use azami_storage::LedgerError;

/// Check the owner requirement for a matching directory seat and return the
/// owner and whether this seat is the Team's coordinator.
///
/// # Errors
/// Rejects a Team without an owning Operator.
pub fn member_team_directory_owner<'a>(
    team: &'a Run,
    role: &RoleId,
) -> Result<(&'a str, bool), RunAuthorizationError> {
    let owner = team
        .operator_id()
        .filter(|owner| !owner.trim().is_empty())
        .ok_or(RunAuthorizationError::Denied)?;
    Ok((owner, *role == team.start_facts().definition.coordinator))
}

/// A directory row, never a Member or work projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamDirectoryEntry {
    pub team_id: String,
    pub team_name: Option<String>,
    pub coordinator_node_id: Option<String>,
}

/// Authorized rows and private context material used to bind pagination.
#[derive(Debug)]
pub struct TeamDirectory {
    pub entries: Vec<TeamDirectoryEntry>,
    /// Server-internal only: hash this before creating a public cursor.
    pub context: Vec<String>,
}

impl RunLifecycle {
    /// Read the summary source for one active Team created by the authenticated Node.
    ///
    /// # Errors
    /// Returns a credential, observation or Ledger failure.
    pub async fn read_enrolled_team_summary(
        &self,
        binding: &azami_formation::SeatBinding,
        credential: (&str, &[u8; 32]),
        team: Result<&azami_formation::RunId, &azami_formation::TeamName>,
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<Run>, LedgerError> {
        let teams = self
            .storage
            .read_enrolled_team_directory(&binding.node_id, credential, confirm)
            .await?;
        let mut matches = teams.into_iter().filter(|run| match team {
            Ok(id) => run.id() == id,
            Err(selector) => selector.matches_selector(run.id(), run.name()),
        });
        let selected = matches.next();
        Ok(selected.filter(|_| matches.next().is_none()))
    }

    /// Read the enrolled Node's own Teams using the original creation record.
    ///
    /// # Errors
    /// Returns a credential, observation or Ledger failure.
    pub async fn read_enrolled_team_directory(
        &self,
        node: &str,
        credential: (&str, &[u8; 32]),
        machine: Option<&str>,
        context: Vec<String>,
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<TeamDirectory, LedgerError> {
        let teams = self
            .storage
            .read_enrolled_team_directory(node, credential, confirm)
            .await?;
        let mut entries = Vec::new();
        for team in teams {
            let coordinator_node_id = team
                .occupant(&team.start_facts().definition.coordinator)
                .and_then(|member| team.seat_binding(member))
                .filter(|binding| binding.node_id == node)
                .map(|binding| binding.node_id.clone());
            if machine.is_none_or(|machine| coordinator_node_id.as_deref() == Some(machine)) {
                entries.push(TeamDirectoryEntry {
                    team_id: team.id().0.clone(),
                    team_name: team.name().map(|name| name.as_str().to_owned()),
                    coordinator_node_id,
                });
            }
        }
        Ok(TeamDirectory { entries, context })
    }

    /// Read all active Teams visible to the verified context set, optionally on one Node.
    ///
    /// # Errors
    /// Rejects invalid seats, ordinary Members, Workers and unknown owners.
    pub async fn read_team_directory(
        &self,
        principal: &RunPrincipal,
        machine: Option<&str>,
    ) -> Result<TeamDirectory, LoadRunError> {
        let teams = self.storage.read_team_directory_snapshot().await?;
        authorize_team_directory(&teams, principal, machine).map_err(LoadRunError::from)
    }
}

/// Project directory rows from an authorized ledger snapshot.
///
/// # Errors
/// Rejects a principal with no active coordinator authority.
pub fn authorize_team_directory(
    teams: &[Run],
    principal: &RunPrincipal,
    machine: Option<&str>,
) -> Result<TeamDirectory, RunAuthorizationError> {
    let mut coordinator_teams = BTreeSet::new();
    let mut context = Vec::new();
    let (operator, node) = match principal {
        RunPrincipal::Operator { operator_id } if !operator_id.trim().is_empty() => {
            context.extend(["operator".into(), operator_id.clone()]);
            (Some(operator_id.as_str()), None)
        }
        RunPrincipal::Member { run, binding, .. } => {
            // A token for a retired seat cannot bootstrap another seat's authority.
            let anchor = teams
                .iter()
                .find(|team| team.id() == run)
                .ok_or(RunAuthorizationError::Denied)?;
            principal.authorize(anchor, RunIntent::Status)?;
            if anchor.is_ended() {
                return Err(RunAuthorizationError::Denied);
            }
            context.extend([
                "member".into(),
                binding.node_id.clone(),
                binding.pane_id.clone(),
                binding.session_id.clone(),
            ]);
            for team in teams.iter().filter(|team| !team.is_ended()) {
                for role in team.effective_roles() {
                    if let Some(member) = team.occupant(&role.id)
                        && team.seat_binding(member) == Some(binding)
                    {
                        let (owner, coordinator) = member_team_directory_owner(team, &role.id)?;
                        context.extend([
                            team.id().0.clone(),
                            member.0.clone(),
                            role.id.0.clone(),
                            owner.into(),
                        ]);
                        if coordinator {
                            coordinator_teams.insert(team.id().0.as_str());
                        }
                    }
                }
            }
            if coordinator_teams.is_empty() {
                return Err(RunAuthorizationError::Denied);
            }
            (None, Some(binding.node_id.as_str()))
        }
        _ => return Err(RunAuthorizationError::Denied),
    };
    let entries = teams
        .iter()
        .filter(|team| !team.is_ended())
        .filter(|team| {
            operator.is_some_and(|operator| team.operator_id() == Some(operator))
                || coordinator_teams.contains(team.id().0.as_str())
                || team
                    .start_facts()
                    .enrolled_create
                    .as_ref()
                    .is_some_and(|creator| Some(creator.node_id.as_str()) == node)
        })
        .filter_map(|team| {
            let coordinator_node_id = team
                .occupant(&team.start_facts().definition.coordinator)
                .and_then(|member| team.seat_binding(member))
                .filter(|binding| node.is_none_or(|node| binding.node_id == node))
                .map(|binding| binding.node_id.clone());
            if machine.is_some_and(|machine| coordinator_node_id.as_deref() != Some(machine)) {
                return None;
            }
            Some(TeamDirectoryEntry {
                team_id: team.id().0.clone(),
                team_name: team.name().map(|name| name.as_str().to_owned()),
                coordinator_node_id,
            })
        })
        .collect();
    Ok(TeamDirectory { entries, context })
}
