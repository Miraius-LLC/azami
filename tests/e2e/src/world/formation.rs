//! Public CLI setup for Teams in the process harness.

use serde_json::Value;
use std::io;

use crate::{
    Member, Result, World,
    team::{Seat, TeamCheck, assert_team_alive, verify_closed_team},
};

use super::departure::{assert_unseated, ready_seating_target};

pub struct SeatedTeam {
    pub id: String,
    pub reviewer_id: String,
    pub verifier_id: String,
}

impl SeatedTeam {
    pub async fn create(
        world: &World,
        windows: &mut [Member; crate::counts::TEAM_WINDOWS],
        name: &str,
    ) -> Result<Self> {
        let [lead, reviewer, verifier] = windows;
        Self::seat(world, [lead, reviewer, verifier], name).await
    }

    /// Form a Team using the Member labels from the public window inventory.
    pub async fn create_for_labels(
        lead: &mut Member,
        name: &str,
        reviewer: &str,
        verifier: &str,
    ) -> Result<Self> {
        lead.await_target_labels(&[reviewer, verifier]).await?;
        let id = starts_team(lead, name).await?;
        Self::add_members(lead, id, reviewer, verifier).await
    }

    pub(crate) async fn seat(
        world: &World,
        base: [&mut Member; crate::counts::TEAM_WINDOWS],
        name: &str,
    ) -> Result<Self> {
        let (team, _) = Self::seat_with_members(world, base, &mut [], name).await?;
        Ok(team)
    }

    pub(crate) async fn seat_with_members(
        world: &World,
        [lead, reviewer, verifier]: [&mut Member; crate::counts::TEAM_WINDOWS],
        additional: &mut [Member],
        name: &str,
    ) -> Result<(Self, Vec<(String, String)>)> {
        let reviewer_target = ready_seating_target(world, reviewer).await?;
        let verifier_target = ready_seating_target(world, verifier).await?;
        let mut targets = Vec::new();
        for (index, window) in additional.iter_mut().enumerate() {
            let role = format!("member-{}", index + crate::counts::MEMBER_WINDOWS + 1);
            targets.push((role, ready_seating_target(world, window).await?));
        }
        let id = starts_team(lead, name).await?;
        Self::add_with_targets(lead, id, &reviewer_target, &verifier_target, targets).await
    }

    pub(crate) async fn add_members(
        lead: &mut Member,
        id: String,
        reviewer_target: &str,
        verifier_target: &str,
    ) -> Result<Self> {
        let (team, _) =
            Self::add_with_targets(lead, id, reviewer_target, verifier_target, Vec::new()).await?;
        Ok(team)
    }

    async fn add_with_targets(
        lead: &mut Member,
        id: String,
        reviewer_target: &str,
        verifier_target: &str,
        targets: Vec<(String, String)>,
    ) -> Result<(Self, Vec<(String, String)>)> {
        let entries = [
            format!("reviewer@{reviewer_target}"),
            format!("verifier@{verifier_target}"),
        ]
        .into_iter()
        .chain(
            targets
                .iter()
                .map(|(role, target)| format!("{role}@{target}")),
        )
        .collect::<Vec<_>>();
        let mut args = vec!["member", "add", "--team", &id];
        for entry in &entries {
            args.extend(["--new-role", entry.as_str()]);
        }
        let response = lead.invoke(&args, None).await?;
        let team = Self::from_additions(id, &response)?;
        let additional = targets
            .into_iter()
            .map(|(role, _)| {
                let id = addition(&response, &role)?;
                Ok((id, role))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((team, additional))
    }

    pub(crate) fn from_additions(id: String, response: &Value) -> Result<Self> {
        let reviewer_id = addition(response, "reviewer")?;
        let verifier_id = addition(response, "verifier")?;
        Ok(Self {
            id,
            reviewer_id,
            verifier_id,
        })
    }

    pub async fn check_alive(
        &self,
        windows: &mut [Member; crate::counts::TEAM_WINDOWS],
        others: &[Member],
        other_teams: &[&str],
        previous: &[String],
        foreign_inputs: &[&str],
    ) -> Result<()> {
        let [lead, reviewer, verifier] = windows;
        let other_windows: Vec<_> = others.iter().collect();
        let previous_teams: Vec<_> = previous.iter().map(String::as_str).collect();
        assert_team_alive(
            TeamCheck {
                team: &self.id,
                other_windows: &other_windows,
                other_teams,
                previous_teams: &previous_teams,
                foreign_inputs,
            },
            [
                Seat::new("lead", "lead", lead),
                Seat::new(&self.reviewer_id, "reviewer", reviewer),
                Seat::new(&self.verifier_id, "verifier", verifier),
            ],
        )
        .await
    }

    pub async fn close(&self, windows: &mut [Member; crate::counts::TEAM_WINDOWS]) -> Result<()> {
        let [lead, ..] = windows;
        lead.invoke(&["team", "close", &self.id], None).await?;
        verify_closed_team(lead, &self.id).await?;
        for window in windows {
            assert_unseated(window).await?;
        }
        Ok(())
    }
}

fn addition(response: &Value, role: &str) -> Result<String> {
    response["result"]["added"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["role_id"] == role)
        .and_then(|row| row["member_id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("missing added Role {role}: {response}")).into())
}

pub async fn starts_team(lead: &mut Member, name: &str) -> Result<String> {
    // An unseated caller's inventory succeeds only after the Server verifies its window.
    lead.await_targets(1).await?;
    let created = lead.invoke(&["team", "create", name], None).await?;
    created["result"]["team_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other(format!("missing Team ID: {created}")).into())
}
