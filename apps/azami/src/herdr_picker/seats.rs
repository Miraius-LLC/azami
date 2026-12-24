use azami_cli::{
    Failure, MemberAddRecovery, MemberAddition, MemberArgs, added_member_id, enrolled_create_id,
    member_add_intent,
};
use azami_client::{
    ApplySeatingPlanRequest, ClientError, DiscoveredMemberSeat, ReadPickerViewRequest,
    ReadRunStatusRequest, ReadRunStatusResponse, SeatAdd, SeatTarget, SeatingChange,
};

use super::{Binding, Enrolled, Pane};
use crate::MemberConfiguration;
use azami_config::ResolvedSettings;
use tokio::time::{Instant, timeout_at};

pub(super) struct Team {
    actor: MemberArgs,
    origin: crate::MemberConnectionBinding,
    pub(super) status: ReadRunStatusResponse,
    revision: Option<String>,
    choices: Vec<(Binding, String)>,
    new_roles: bool,
}

impl Team {
    pub(super) async fn read(
        enrolled: &Enrolled,
        settings: &ResolvedSettings<'_>,
        seat: &DiscoveredMemberSeat,
        deadline: Instant,
    ) -> Result<(Option<Self>, bool), &'static str> {
        let actor = MemberArgs {
            run: seat.run_id.clone(),
            as_member: seat.member_id.clone(),
        };
        let origin = enrolled
            .member_binding(settings)
            .ok_or("herdr-picker-create-connect")?;
        let client = timeout_at(deadline, enrolled.member_client(settings, &actor, &origin))
            .await
            .map_err(|_| super::READ_TIMEOUT)?
            .map_err(|error| super::picker_connection_error(&error))?;
        let status = timeout_at(
            deadline,
            client.read_run_status(ReadRunStatusRequest {
                run_id: actor.run.clone(),
                ..Default::default()
            }),
        )
        .await
        .map_err(|_| super::READ_TIMEOUT)?
        .map_err(|error| super::read_error(&error))?;
        if status.run_id != actor.run || status.ended {
            return Ok((None, false));
        }
        let mut team = Self {
            actor,
            origin,
            revision: Self::add_revision(&status),
            status,
            choices: Vec::new(),
            new_roles: false,
        };
        if !team.is_coordinator() || team.revision.is_some() {
            return Ok((Some(team), false));
        }
        let timed_out = match Self::revision_from_client(&client, &team.actor.run, deadline).await {
            Ok(revision) => {
                team.revision = revision;
                false
            }
            Err(_) => true,
        };
        Ok((Some(team), timed_out))
    }

    pub(super) fn from_statuses(
        statuses: Vec<(MemberArgs, ReadRunStatusResponse)>,
        origin: &crate::MemberConnectionBinding,
        team_index: usize,
    ) -> (Vec<DiscoveredMemberSeat>, Option<Self>) {
        let mut teams: Vec<_> = statuses
            .into_iter()
            .filter_map(|(actor, status)| {
                if status.ended {
                    return None;
                }
                let member = status
                    .member_overview
                    .as_option()?
                    .members
                    .iter()
                    .find(|member| member.member_id == actor.as_member)?;
                let seat = DiscoveredMemberSeat {
                    run_id: actor.run.clone(),
                    member_id: actor.as_member.clone(),
                    role: member.role_id.clone(),
                    team_name: status.team_name.clone(),
                    ..Default::default()
                };
                let team = Self {
                    actor,
                    origin: origin.clone(),
                    revision: Self::add_revision(&status),
                    status,
                    choices: Vec::new(),
                    new_roles: false,
                };
                Some((seat, team))
            })
            .collect();
        teams.sort_by(|(left, _), (right, _)| {
            (&left.run_id, &left.member_id).cmp(&(&right.run_id, &right.member_id))
        });
        let index = team_index.min(teams.len().saturating_sub(1));
        let mut selected = None;
        let seats = teams
            .into_iter()
            .enumerate()
            .map(|(position, (seat, team))| {
                if index == position {
                    selected = Some(team);
                }
                seat
            })
            .collect();
        (seats, selected)
    }

    pub(super) fn source(&self) -> (&MemberArgs, &crate::MemberConnectionBinding) {
        (&self.actor, &self.origin)
    }

    // The Picker only adds seats. Add-only plans have no outgoing Member
    // revisions, so the seating change revision in Team status is sufficient.
    fn add_revision(status: &ReadRunStatusResponse) -> Option<String> {
        status
            .closure_seating_revision
            .map(|revision| revision.to_string())
    }

    pub(super) fn needs_revision(&self) -> bool {
        self.is_coordinator() && self.revision.is_none()
    }

    pub(super) fn set_revision(&mut self, revision: String) {
        self.revision = Some(revision);
    }

    pub(super) async fn read_revision(
        enrolled: &Enrolled,
        settings: &ResolvedSettings<'_>,
        actor: &MemberArgs,
        origin: &crate::MemberConnectionBinding,
        deadline: Instant,
    ) -> Result<Option<String>, &'static str> {
        let client = timeout_at(deadline, enrolled.member_client(settings, actor, origin))
            .await
            .map_err(|_| super::READ_TIMEOUT)?
            .map_err(|error| super::picker_connection_error(&error))?;
        Self::revision_from_client(&client, &actor.run, deadline).await
    }

    async fn revision_from_client(
        client: &azami_client::Client,
        run: &str,
        deadline: Instant,
    ) -> Result<Option<String>, &'static str> {
        match timeout_at(
            deadline,
            client.read_picker_view(ReadPickerViewRequest {
                run_id: Some(run.into()),
                ..Default::default()
            }),
        )
        .await
        {
            Ok(Ok(view)) => Ok(view
                .seating
                .into_option()
                .filter(|seating| seating.run_id == run)
                .map(|seating| seating.seating_plan_revision)
                .filter(|revision| !revision.is_empty())),
            Ok(Err(ClientError::DeadlineExceeded)) | Err(_) => Err(super::READ_TIMEOUT),
            Ok(Err(_)) => Ok(None),
        }
    }

    pub(super) fn can_add(&self) -> bool {
        self.is_coordinator() && self.revision.is_some()
    }

    pub(super) fn is_coordinator(&self) -> bool {
        self.status
            .member_overview
            .as_option()
            .is_some_and(|overview| {
                overview.members.iter().any(|member| {
                    member.member_id == self.actor.as_member && member.is_coordinator == Some(true)
                })
            })
    }

    pub(super) async fn review_closure(&self, enrolled: &Enrolled) -> Option<ClosureReview> {
        let configuration = MemberConfiguration::for_pane(self.origin.pane.clone()).ok()?;
        let client = enrolled
            .member_client(&configuration.resolve().ok()?, &self.actor, &self.origin)
            .await
            .ok()?;
        let status = client
            .read_run_status(ReadRunStatusRequest {
                run_id: self.actor.run.clone(),
                ..Default::default()
            })
            .await
            .ok()?;
        ClosureReview::from_status(status, &self.actor)
    }

    pub(super) async fn close(
        &self,
        review: &ClosureReview,
        language: azami_cli::Language,
    ) -> Result<azami_client::EndRunResponse, Failure> {
        crate::formation_entry::close_from_picker(
            &self.actor,
            &self.origin,
            &review.command,
            review.status.closure_seating_revision,
            language,
        )
        .await
    }

    pub(super) fn selected_bindings(&self) -> impl Iterator<Item = &Binding> {
        self.choices.iter().map(|(binding, _)| binding)
    }

    pub(super) fn selected(&self, binding: &Binding) -> Option<&str> {
        self.choices
            .iter()
            .find(|(target, _)| target == binding)
            .map(|(_, role)| role.as_str())
    }

    pub(super) fn toggle(&mut self, pane: &Pane) -> bool {
        let Some(target) = pane.binding.as_ref().filter(|_| self.can_add()) else {
            return false;
        };
        if let Some(index) = self
            .choices
            .iter()
            .position(|(binding, _)| binding == target)
        {
            self.choices.remove(index);
            if self.choices.is_empty() {
                self.new_roles = false;
            }
            false
        } else if !self.new_roles
            && let Some(role) = self
                .status
                .vacant_role_ids
                .iter()
                .find(|role| !self.choices.iter().any(|(_, chosen)| chosen == *role))
        {
            self.choices.push((target.clone(), role.clone()));
            false
        } else {
            self.choices.is_empty() || self.new_roles
        }
    }

    pub(super) fn can_name_role(&self, pane: &Pane) -> bool {
        self.can_add() && pane.binding.is_some() && (self.new_roles || self.choices.is_empty())
    }

    pub(super) fn set_new_role(&mut self, pane: &Pane, role: &str) -> bool {
        let Some(binding) = pane.binding.as_ref().filter(|_| self.can_name_role(pane)) else {
            return false;
        };
        if role.trim().is_empty()
            || role.contains('@')
            || self
                .status
                .vacant_role_ids
                .iter()
                .any(|known| known == role)
            || self
                .status
                .member_overview
                .as_option()
                .is_some_and(|overview| {
                    overview.members.iter().any(|member| member.role_id == role)
                })
            || self
                .choices
                .iter()
                .any(|(target, chosen)| target != binding && chosen == role)
        {
            return false;
        }
        self.choices.retain(|(target, _)| target != binding);
        self.choices.push((binding.clone(), role.into()));
        self.new_roles = true;
        true
    }

    pub(super) fn cycle(&mut self, pane: &Pane, forward: bool) {
        let Some((_, current)) = self
            .choices
            .iter_mut()
            .find(|(binding, _)| Some(binding) == pane.binding.as_ref())
        else {
            return;
        };
        let roles = &self.status.vacant_role_ids;
        let Some(index) = roles.iter().position(|role| role == current) else {
            return;
        };
        let next = if forward {
            (index + 1) % roles.len()
        } else {
            (index + roles.len() - 1) % roles.len()
        };
        let old = std::mem::replace(current, roles[next].clone());
        if let Some((_, role)) = self
            .choices
            .iter_mut()
            .find(|(binding, role)| Some(binding) != pane.binding.as_ref() && role == &roles[next])
        {
            *role = old;
        }
    }

    pub(super) fn review(&self, panes: &[Pane], language: azami_cli::Language) -> Option<Addition> {
        if self.choices.is_empty() {
            return None;
        }
        let command = enrolled_create_id();
        let mut labels = std::collections::HashSet::new();
        let mut intent = Vec::new();
        let mut changes = Vec::new();
        let mut rows = Vec::new();
        for (index, (binding, role)) in self.choices.iter().enumerate() {
            let pane = panes
                .iter()
                .find(|pane| pane.binding.as_ref() == Some(binding))?;
            if !labels.insert(pane.label.as_str()) {
                return None;
            }
            let option = format!("{role}@{}", pane.label)
                .parse::<MemberAddition>()
                .ok()?;
            intent.push(if self.new_roles {
                option.new_role()
            } else {
                option
            });
            let member = added_member_id(&command, index, role);
            changes.push(SeatingChange {
                action: SeatAdd {
                    role_id: role.clone(),
                    member_id: member.clone(),
                    target: SeatTarget {
                        node_id: binding.node.clone(),
                        pane_id: binding.pane.clone(),
                        session_id: binding.session.clone(),
                        binding_revision: binding.revision.clone(),
                        window_id: binding.window_id.clone(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            });
            rows.push((member, role.clone(), pane.label.clone(), pane.activity));
        }
        Some(Addition {
            rows,
            request: ApplySeatingPlanRequest {
                run_id: self.actor.run.clone(),
                command_id: command,
                changes,
                seating_plan_revision: self.revision.clone()?,
                seating_intent: Some(member_add_intent(&self.actor, false, &intent)),
                formation_notice_language: Some(language.tag().into()),
                ..Default::default()
            },
            inputs: intent,
            attempted: false,
            failure: None,
        })
    }

    pub(super) async fn recorded(&self, addition: &Addition) -> Result<bool, Failure> {
        let proof = crate::formation_entry::prepare_picker_addition(
            &self.actor,
            &self.origin,
            &addition.request,
            true,
        )
        .await?;
        let view = proof
            .scope
            .seating_view
            .as_option()
            .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))?;
        addition.recovery(&self.actor).confirmed(view)
    }

    pub(super) async fn confirm(&self, addition: &Addition) -> Result<Option<String>, Failure> {
        use azami_client::formation_entry::execute_formation_entry_response::Result as Reply;

        let proof = crate::formation_entry::prepare_picker_addition(
            &self.actor,
            &self.origin,
            &addition.request,
            false,
        )
        .await?;
        let result = proof
            .execute(addition.request.clone().into())
            .await
            .map_err(Failure::MemberConnection)?;
        let Reply::AppliedSeating(result) = result else {
            return Err(Failure::MemberConnection(ClientError::OutcomeUnknown));
        };
        if result.run_id != self.actor.run {
            return Err(Failure::MemberConnection(ClientError::OutcomeUnknown));
        }
        Ok(result.formation_notice_status)
    }
}

pub(super) struct ClosureReview {
    pub(super) status: ReadRunStatusResponse,
    pub(super) command: String,
    pub(super) previous_correction: Option<Vec<String>>,
}

impl ClosureReview {
    pub(super) fn from_status(status: ReadRunStatusResponse, actor: &MemberArgs) -> Option<Self> {
        let overview = status.member_overview.as_option()?;
        let tasks = overview
            .members
            .iter()
            .flat_map(|member| &member.open_tasks);
        if status.run_id != actor.run
            || status.ended
            || status.open_assignments != u64::try_from(tasks.clone().count()).ok()?
            || tasks
                .into_iter()
                .any(|task| task.summary.as_deref().is_none_or(str::is_empty))
            || !overview.members.iter().any(|member| {
                member.member_id == actor.as_member && member.is_coordinator == Some(true)
            })
        {
            return None;
        }
        Some(Self {
            status,
            command: azami_cli::team_close_command_id(None),
            previous_correction: None,
        })
    }

    pub(super) fn can_close(&self) -> bool {
        self.previous_correction.is_none()
            && self.status.close_ready != Some(false)
            && self.status.open_assignments == 0
    }
}

pub(super) struct Addition {
    pub(super) rows: Vec<(String, String, String, azami_plugin_herdr::picker::Activity)>,
    request: ApplySeatingPlanRequest,
    inputs: Vec<MemberAddition>,
    pub(super) attempted: bool,
    pub(super) failure: Option<Failure>,
}

impl Addition {
    pub(super) fn recovery<'a>(&'a self, actor: &'a MemberArgs) -> MemberAddRecovery<'a> {
        MemberAddRecovery {
            actor,
            operator: false,
            additions: &self.inputs,
            command_id: &self.request.command_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_client::{RunMemberOverview, RunMemberStatus};
    use azami_plugin::{SessionId, TargetId};

    #[test]
    fn removing_the_last_new_role_allows_selecting_a_vacant_role() {
        let mut team = Team {
            actor: MemberArgs {
                run: "run:team".into(),
                as_member: "lead".into(),
            },
            origin: crate::MemberConnectionBinding {
                origin: "http://127.0.0.1:7420".into(),
                pane: TargetId("lead-pane".into()),
                session: SessionId("lead-session".into()),
                owned_generation: String::new(),
            },
            status: ReadRunStatusResponse {
                vacant_role_ids: vec!["review".into()],
                member_overview: Some(RunMemberOverview {
                    members: vec![RunMemberStatus {
                        member_id: "lead".into(),
                        is_coordinator: Some(true),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .into(),
                ..Default::default()
            },
            revision: Some("revision".into()),
            choices: Vec::new(),
            new_roles: false,
        };
        let binding = Binding {
            node: "node".into(),
            pane: "pane".into(),
            session: "session".into(),
            revision: "pane-revision".into(),
            window_id: None,
        };
        let pane = Pane {
            node: binding.node.clone(),
            id: binding.pane.clone(),
            label: "Review window".into(),
            state: super::super::PaneState::Ready,
            binding: Some(binding.clone()),
            activity: Default::default(),
            agent: None,
            group: None,
            place: Default::default(),
            source: false,
        };

        assert!(team.set_new_role(&pane, "temporary"));
        assert_eq!(team.selected(&binding), Some("temporary"));
        assert!(!team.toggle(&pane));
        assert_eq!(team.selected(&binding), None);

        assert!(!team.toggle(&pane));
        assert_eq!(team.selected(&binding), Some("review"));
    }
}
