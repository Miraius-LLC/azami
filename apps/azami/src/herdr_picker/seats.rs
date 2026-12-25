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
use azami_plugin_herdr::picker::panes::RoleChoices;
use tokio::time::{Instant, timeout_at};

pub(super) struct Team {
    actor: MemberArgs,
    origin: crate::MemberConnectionBinding,
    pub(super) status: ReadRunStatusResponse,
    revision: Option<String>,
    choices: RoleChoices,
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
            choices: RoleChoices::default(),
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
                    choices: RoleChoices::default(),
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
        self.choices.selected_bindings()
    }

    pub(super) fn selected(&self, binding: &Binding) -> Option<&str> {
        self.choices.selected(binding)
    }

    pub(super) fn toggle(&mut self, pane: &Pane) -> bool {
        let can_add = self.can_add();
        self.choices
            .toggle(pane, can_add, &self.status.vacant_role_ids)
    }

    pub(super) fn can_name_role(&self, pane: &Pane) -> bool {
        self.choices.can_name_role(pane, self.can_add())
    }

    pub(super) fn set_new_role(&mut self, pane: &Pane, role: &str) -> bool {
        let can_add = self.can_add();
        let known = self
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
                });
        self.choices.set_new_role(pane, role, can_add, known)
    }

    pub(super) fn cycle(&mut self, pane: &Pane, forward: bool) {
        self.choices
            .cycle(pane, forward, &self.status.vacant_role_ids);
    }

    pub(super) fn review(&self, panes: &[Pane], language: azami_cli::Language) -> Option<Addition> {
        if self.choices.rows.is_empty() {
            return None;
        }
        let command = enrolled_create_id();
        let mut targets = std::collections::HashSet::new();
        let mut intent = Vec::new();
        let mut changes = Vec::new();
        let mut rows = Vec::new();
        for (index, (binding, role)) in self.choices.rows.iter().enumerate() {
            let (row, pane) = panes
                .iter()
                .enumerate()
                .find(|(_, pane)| pane.binding.as_ref() == Some(binding))?;
            if !targets.insert((&binding.node, &binding.pane)) {
                return None;
            }
            let label = if pane.label.trim().is_empty() {
                &binding.pane
            } else {
                &pane.label
            };
            let target = SeatTarget {
                node_id: binding.node.clone(),
                pane_id: binding.pane.clone(),
                session_id: binding.session.clone(),
                binding_revision: binding.revision.clone(),
                window_id: binding.window_id.clone(),
                ..Default::default()
            };
            let option = MemberAddition::for_confirmed_target(role.clone(), &target);
            intent.push(if self.choices.new_roles {
                option.new_role()
            } else {
                option
            });
            let member = added_member_id(&command, index, role);
            changes.push(SeatingChange {
                action: SeatAdd {
                    role_id: role.clone(),
                    member_id: member.clone(),
                    target: target.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            });
            rows.push(AdditionRow {
                member,
                role: role.clone(),
                label: label.clone(),
                activity: pane.activity,
                binding: binding.clone(),
                row,
            });
        }
        Some(Addition {
            rows,
            request: ApplySeatingPlanRequest {
                run_id: self.actor.run.clone(),
                command_id: command,
                changes,
                seating_plan_revision: self.revision.clone()?,
                seating_intent: Some(member_add_intent(&self.actor, &intent)),
                formation_notice_language: Some(language.tag().into()),
                ..Default::default()
            },
            inputs: intent,
            attempted: false,
            failure: None,
        })
    }

    async fn prepare_addition(
        &self,
        addition: &Addition,
        lookup: bool,
    ) -> Result<azami_client::formation_entry::PreparedFormationEntry, Failure> {
        use crate::formation_entry::{actor, deadline, incompatible, prepare_seating};

        let request = &addition.request;
        let intent = request.seating_intent.as_deref().ok_or_else(incompatible)?;
        let proof = prepare_seating(
            &self.actor,
            intent,
            &request.command_id,
            lookup,
            &mut Some(self.origin.clone()),
            deadline().await?,
            Some(self.origin.pane.clone()),
        )
        .await?;
        let selected = actor(&proof)?;
        if selected.run != self.actor.run || selected.as_member != self.actor.as_member {
            return Err(incompatible());
        }
        Ok(proof)
    }

    pub(super) async fn recorded(&self, addition: &Addition) -> Result<bool, Failure> {
        let proof = self.prepare_addition(addition, true).await?;
        let view = proof
            .scope
            .seating_view
            .as_option()
            .ok_or(Failure::MemberConnection(ClientError::ProtocolIncompatible))?;
        addition.recovery(&self.actor).confirmed(view)
    }

    pub(super) async fn confirm(&self, addition: &Addition) -> Result<Option<String>, Failure> {
        use azami_client::formation_entry::execute_formation_entry_response::Result as Reply;

        let proof = self.prepare_addition(addition, false).await?;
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
    pub(super) seats_changed: bool,
}

impl ClosureReview {
    pub(super) fn from_status(status: ReadRunStatusResponse, actor: &MemberArgs) -> Option<Self> {
        let overview = status.member_overview.as_option()?;
        status.closure_seating_revision?;
        if status.run_id != actor.run
            || status.ended
            || !overview.members.iter().any(|member| {
                member.member_id == actor.as_member && member.is_coordinator == Some(true)
            })
        {
            return None;
        }
        Some(Self {
            status,
            command: azami_cli::team_close_command_id(None),
            seats_changed: false,
        })
    }

    pub(super) fn can_close(&self) -> bool {
        !self.seats_changed && self.status.close_ready == Some(true)
    }
}

pub(super) struct AdditionRow {
    pub(super) member: String,
    pub(super) role: String,
    pub(super) label: String,
    pub(super) activity: azami_plugin_herdr::picker::Activity,
    pub(super) binding: Binding,
    pub(super) row: usize,
}

pub(super) struct Addition {
    pub(super) rows: Vec<AdditionRow>,
    request: ApplySeatingPlanRequest,
    inputs: Vec<MemberAddition>,
    pub(super) attempted: bool,
    pub(super) failure: Option<Failure>,
}

impl Addition {
    pub(super) fn recovery<'a>(&'a self, actor: &'a MemberArgs) -> MemberAddRecovery<'a> {
        MemberAddRecovery {
            actor,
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

    fn team() -> Team {
        Team {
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
            choices: RoleChoices::default(),
        }
    }

    fn pane() -> Pane {
        let binding = Binding {
            node: "node".into(),
            pane: "pane".into(),
            session: "session".into(),
            revision: "pane-revision".into(),
            window_id: None,
        };
        Pane {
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
        }
    }

    #[test]
    fn removing_the_last_new_role_allows_selecting_a_vacant_role() {
        let mut team = team();
        let pane = pane();
        let binding = pane.binding.as_ref().unwrap();

        assert!(team.set_new_role(&pane, "temporary"));
        assert_eq!(team.selected(binding), Some("temporary"));
        assert!(!team.toggle(&pane));
        assert_eq!(team.selected(binding), None);

        assert!(!team.toggle(&pane));
        assert_eq!(team.selected(binding), Some("review"));
    }
    #[test]
    fn closure_follows_server_readiness_when_task_details_are_missing() {
        let team = team();
        let mut status = team.status;
        status.run_id.clone_from(&team.actor.run);
        status.open_assignments = 1;
        status.closure_seating_revision = Some(17);
        status.close_ready = Some(false);
        assert!(
            !ClosureReview::from_status(status.clone(), &team.actor)
                .unwrap()
                .can_close()
        );

        status.close_ready = None;
        assert!(
            !ClosureReview::from_status(status.clone(), &team.actor)
                .unwrap()
                .can_close()
        );

        status.close_ready = Some(true);
        let ready = ClosureReview::from_status(status.clone(), &team.actor).unwrap();
        assert!(ready.can_close());
        assert_eq!(ready.status.closure_seating_revision, Some(17));

        status.closure_seating_revision = None;
        assert!(ClosureReview::from_status(status, &team.actor).is_none());

        let mut status = ready.status;
        status.run_id = "run:other-team".into();
        assert!(ClosureReview::from_status(status, &team.actor).is_none());
    }

    #[test]
    fn picker_addition_intent_tracks_role_targets_without_using_labels() {
        let mut team = team();
        let first = pane();
        let mut second = first.clone();
        second.id = "other-pane".into();
        second.binding.as_mut().unwrap().pane.clone_from(&second.id);
        let mut panes = [first, second];
        assert!(team.set_new_role(&panes[0], "first"));
        assert!(team.set_new_role(&panes[1], "second"));

        for new_roles in [false, true] {
            team.choices.new_roles = new_roles;
            let intent = |team: &Team, panes: &[Pane]| {
                team.review(panes, azami_cli::Language::English)
                    .unwrap()
                    .request
                    .seating_intent
            };
            let original = intent(&team, &panes);
            let label = std::mem::replace(&mut panes[1].label, "Renamed window".into());
            assert_eq!(intent(&team, &panes), original);
            panes[1].label = label;
            let first_binding = team.choices.rows[0].0.clone();
            team.choices.rows[0].0 = team.choices.rows[1].0.clone();
            team.choices.rows[1].0 = first_binding;
            assert_ne!(intent(&team, &panes), original);
        }
    }

    #[test]
    fn addition_reviews_distinct_targets_with_the_same_label() {
        let mut team = team();
        let first = pane();
        let mut second = first.clone();
        second.id = "other-pane".into();
        second.binding.as_mut().unwrap().pane.clone_from(&second.id);
        assert!(team.set_new_role(&first, "first"));
        assert!(team.set_new_role(&second, "second"));
        let panes = [first, second];
        let review = team.review(&panes, azami_cli::Language::English).unwrap();
        assert_eq!(review.rows[0].label, review.rows[1].label);
        assert_eq!(review.rows[0].row, 0);
        assert_eq!(review.rows[1].row, 1);
        assert_ne!(review.rows[0].binding.pane, review.rows[1].binding.pane);

        team.choices.rows[1].0 = team.choices.rows[0].0.clone();
        assert!(team.review(&panes, azami_cli::Language::English).is_none());
    }
}
