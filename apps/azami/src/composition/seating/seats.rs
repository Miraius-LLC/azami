use azami_cli::{
    Failure, MemberAddRecovery, MemberAddition, MemberArgs, added_member_id, enrolled_create_id,
    member_add_intent, member_add_request,
};
use azami_client::{
    ApplySeatingPlanRequest, ClientError, DiscoveredMemberSeat, PickerSeat, ReadPickerViewRequest,
    ReadPickerViewResponse, ReadRunStatusRequest, ReadRunStatusResponse, SeatAdd, SeatReseat,
    SeatTarget, SeatVacate, SeatingChange,
};

use super::{AdditionRow, AdjustmentOutcome, Enrolled, SeatEvidence};
use crate::MemberConfiguration;
use azami_config::ResolvedSettings;
use tokio::time::{Instant, timeout_at};

pub(super) struct Team {
    actor: MemberArgs,
    origin: crate::MemberConnectionBinding,
    pub(super) status: ReadRunStatusResponse,
    revision: Option<String>,
}

impl Team {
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
                    revision: None,
                    status,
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

    pub(super) async fn read_seating(
        &mut self,
        enrolled: &Enrolled,
        settings: &ResolvedSettings<'_>,
        deadline: Instant,
    ) -> Result<ReadPickerViewResponse, super::PaneReadFailure> {
        let client = timeout_at(
            deadline,
            enrolled.member_client(settings, &self.actor, &self.origin),
        )
        .await
        .map_err(|_| super::PaneReadFailure::Timeout)?
        .map_err(|error| super::picker_connection_failure(&error))?;
        match timeout_at(
            deadline,
            client.read_picker_view(ReadPickerViewRequest {
                run_id: Some(self.actor.run.clone()),
                ..Default::default()
            }),
        )
        .await
        {
            Ok(Ok(view)) => {
                let seating = view
                    .seating
                    .as_option()
                    .filter(|seating| {
                        seating.run_id == self.actor.run
                            && !seating.seating_plan_revision.is_empty()
                    })
                    .ok_or(super::PaneReadFailure::Message("herdr-picker-incompatible"))?;
                self.revision = Some(seating.seating_plan_revision.clone());
                Ok(view)
            }
            Ok(Err(ClientError::DeadlineExceeded)) | Err(_) => Err(super::PaneReadFailure::Timeout),
            Ok(Err(error)) => Err(super::read_failure(&error)),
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
        lookup: bool,
    ) -> Result<azami_client::EndRunResponse, Failure> {
        super::super::picker_entry::close_from_picker(
            &self.actor,
            &self.origin,
            &review.command,
            review.status.closure_seating_revision,
            language,
            lookup,
        )
        .await
    }

    pub(super) fn review(
        &self,
        rows: &mut [AdditionRow],
        new_roles: bool,
        language: azami_cli::Language,
    ) -> Option<Addition> {
        if rows.is_empty() || !self.can_add() {
            return None;
        }
        let command = enrolled_create_id();
        let mut intent = Vec::new();
        let mut seats = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter_mut().enumerate() {
            let binding = &row.binding;
            let role = &row.role;
            let target = SeatTarget {
                node_id: binding.node.clone(),
                pane_id: binding.pane.clone(),
                window_id: binding.pending_window().map(str::to_owned),
                session_id: binding.session.clone(),
                binding_revision: binding.revision.clone(),
                ..Default::default()
            };
            let option = MemberAddition::for_confirmed_target(role.clone(), &target);
            intent.push(if new_roles { option.new_role() } else { option });
            let member = added_member_id(&command, index, role);
            seats.push(SeatAdd {
                role_id: role.clone(),
                member_id: member.clone(),
                target: target.into(),
                ..Default::default()
            });
        }
        Some(Addition {
            request: ApplySeatingPlanRequest {
                formation_notice_language: Some(language.tag().into()),
                ..member_add_request(
                    &self.actor,
                    command,
                    self.revision.clone()?,
                    member_add_intent(&self.actor, &intent),
                    seats,
                )
            },
            inputs: intent,
            bindings: rows.iter().map(|row| row.binding.clone()).collect(),
        })
    }

    async fn prepare_addition(
        &self,
        addition: &Addition,
        lookup: bool,
    ) -> Result<azami_client::formation_entry::PreparedFormationEntry, Failure> {
        let request = &addition.request;
        let intent = request
            .seating_intent
            .as_deref()
            .ok_or_else(crate::formation_entry::incompatible)?;
        self.prepare_plan(&request.command_id, intent, lookup).await
    }

    async fn prepare_plan(
        &self,
        command_id: &str,
        intent: &[u8],
        lookup: bool,
    ) -> Result<azami_client::formation_entry::PreparedFormationEntry, Failure> {
        use crate::formation_entry::{actor, deadline, incompatible, prepare_seating};

        let proof = prepare_seating(
            &self.actor,
            intent,
            command_id,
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

    pub(super) async fn adjust(
        &self,
        changes: &super::SeatChanges,
        additions: Option<&Addition>,
        command_id: &str,
        lookup: bool,
    ) -> Result<AdjustmentOutcome, Failure> {
        use crate::formation_entry::incompatible;
        use azami_client::formation_entry::execute_formation_entry_response::Result as Reply;

        let intent = serde_json::to_vec(&(
            2,
            changes,
            additions.and_then(|addition| addition.request.seating_intent.as_deref()),
        ))
        .map_err(|_| incompatible())?;
        let proof = self.prepare_plan(command_id, &intent, lookup).await?;
        let view = proof
            .scope
            .seating_view
            .as_option()
            .ok_or_else(incompatible)?;
        if view.committed_seating_run_id.as_deref() == Some(&self.actor.run) {
            return Ok(AdjustmentOutcome::Applied);
        }
        if lookup {
            return Ok(AdjustmentOutcome::Unknown);
        }
        let seating = view.seating.as_option().ok_or_else(incompatible)?;
        let check = |row: &super::SeatedMember| {
            seating
                .seats
                .iter()
                .find(|seat| {
                    seat.member_id == row.member
                        && seat.role_id == row.role
                        && seat.node_id == row.node
                        && seat.pane_id == row.pane
                        && evidence(view, seat) == row.evidence
                })
                .ok_or(Failure::InvalidSeatingSelection { subcommand: "seat" })
        };
        let mut plan = additions.map_or_else(Vec::new, |addition| addition.request.changes.clone());
        for row in &changes.removals {
            check(row)?;
            plan.push(SeatingChange {
                action: SeatVacate {
                    role_id: row.role.clone(),
                    member_id: row.member.clone(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            });
        }
        if let Some(pair) = &changes.exchange {
            for (row, other) in [(&pair[0], &pair[1]), (&pair[1], &pair[0])] {
                check(row)?;
                if row
                    .binding
                    .as_ref()
                    .is_none_or(|binding| binding.session != row.evidence.session)
                {
                    return Err(Failure::InvalidSeatingSelection { subcommand: "seat" });
                }
                let binding_revision = row
                    .evidence
                    .revision
                    .clone()
                    .ok_or(Failure::InvalidSeatingSelection { subcommand: "seat" })?;
                plan.push(SeatingChange {
                    action: SeatReseat {
                        source_role_id: row.role.clone(),
                        destination_role_id: other.role.clone(),
                        member_id: row.member.clone(),
                        target: SeatTarget {
                            node_id: row.node.clone(),
                            pane_id: row.pane.clone(),
                            session_id: row.evidence.session.clone(),
                            binding_revision,
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                });
            }
        }
        let seating_plan_revision = seating.seating_plan_revision.clone();
        match proof
            .execute(
                ApplySeatingPlanRequest {
                    command_id: command_id.to_owned(),
                    run_id: self.actor.run.clone(),
                    changes: plan,
                    seating_plan_revision,
                    seating_intent: Some(intent),
                    ..Default::default()
                }
                .into(),
            )
            .await
            .map_err(Failure::MemberConnection)?
        {
            Reply::AppliedSeating(result) if result.run_id == self.actor.run => {
                Ok(AdjustmentOutcome::Applied)
            }
            _ => Err(Failure::MemberConnection(ClientError::OutcomeUnknown)),
        }
    }
}

pub(super) fn evidence(view: &ReadPickerViewResponse, seat: &PickerSeat) -> SeatEvidence {
    let revision = view.panes.iter().find_map(|observation| {
        let pane = observation.pane.as_option()?;
        (observation.node_id == seat.node_id
            && observation.freshness == azami_client::ObservationFreshness::Current
            && pane.pane_id == seat.pane_id
            && pane.session.as_option()?.session_id == seat.session_id)
            .then_some(observation.binding_revision.as_ref())
            .flatten()
            .filter(|revision| !revision.is_empty())
            .cloned()
    });
    SeatEvidence {
        session: seat.session_id.clone(),
        window: seat.window_id.clone(),
        revision,
    }
}

pub(super) struct ClosureReview {
    pub(super) status: ReadRunStatusResponse,
    pub(super) command: String,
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
        })
    }

    pub(super) fn can_close(&self) -> bool {
        self.status.close_ready == Some(true)
    }
}

pub(super) struct Addition {
    request: ApplySeatingPlanRequest,
    inputs: Vec<MemberAddition>,
    pub(super) bindings: Vec<super::Binding>,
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
