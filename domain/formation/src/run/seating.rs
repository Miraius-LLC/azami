//! Seating rules and atomic replay for a Formation Run.

use std::collections::HashSet;

use thiserror::Error;

use super::{ReplayError, Run, RunEvent, RunTransition, TransitionError};
use crate::{MemberId, RoleId, TaskId};

#[derive(Debug, Error)]
#[error("Several open Tasks belong to the Member")]
pub struct OpenTaskSelectionError;

/// Authenticated principal captured before a seating command changes authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeatingActor {
    EnrolledWorker {
        node_id: String,
    },
    Operator {
        operator_id: String,
    },
    Member {
        member: MemberId,
        role: RoleId,
        session_id: String,
    },
}

/// The Worker-verified pane and session identity for a seat.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SeatBinding {
    pub node_id: String,
    pub pane_id: String,
    pub session_id: String,
    /// Verified window used to place a seat before its session is known.
    pub window_id: Option<String>,
}

impl SeatBinding {
    pub(super) fn matches_notice_destination(&self, recorded: &Self) -> bool {
        self.node_id == recorded.node_id
            && self.pane_id == recorded.pane_id
            && self.session_id == recorded.session_id
            && recorded
                .window_id
                .as_ref()
                .is_none_or(|window| self.window_id.as_ref() == Some(window))
    }

    fn session(&self) -> Option<(&str, &str)> {
        (!self.session_id.is_empty()).then_some((&self.node_id, &self.session_id))
    }

    pub fn awaiting_session(&self) -> bool {
        self.session_id.is_empty() && self.window_id.as_ref().is_some_and(|id| !id.is_empty())
    }

    /// Match a verified window across moves. When either binding has no window ID,
    /// match the observed pane and session on the same Node.
    pub fn same_delivery_window(&self, other: &Self) -> bool {
        self.node_id == other.node_id
            && match (&self.window_id, &other.window_id) {
                (Some(left), Some(right)) => left == right,
                _ => self.pane_id == other.pane_id && self.session_id == other.session_id,
            }
    }

    /// Check whether two placements would seat the same conversation or pending window.
    pub fn overlaps_seating(&self, other: &Self) -> bool {
        self.session()
            .is_some_and(|session| Some(session) == other.session())
            || ((self.awaiting_session() || other.awaiting_session()) && self.overlaps(other))
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.node_id == other.node_id
            && (self.pane_id == other.pane_id
                || self
                    .session()
                    .is_some_and(|session| Some(session) == other.session())
                || self
                    .window_id
                    .as_ref()
                    .is_some_and(|window| Some(window) == other.window_id.as_ref()))
    }
}

/// One explicit change in a confirmed seating plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeatingChange {
    Add {
        role: RoleId,
        member: MemberId,
        binding: SeatBinding,
    },
    Vacate {
        role: RoleId,
        member: MemberId,
    },
    Transfer {
        role: RoleId,
        outgoing: MemberId,
        successor: MemberId,
        binding: SeatBinding,
        tasks: Vec<TaskId>,
    },
    Reseat {
        source: RoleId,
        destination: RoleId,
        member: MemberId,
        binding: SeatBinding,
    },
}

impl SeatingChange {
    /// The Role that determines where an entry is recorded in Formation order.
    #[must_use]
    pub fn ordering_role(&self) -> &RoleId {
        match self {
            Self::Add { role, .. } | Self::Vacate { role, .. } | Self::Transfer { role, .. } => {
                role
            }
            Self::Reseat { source, .. } => source,
        }
    }

    /// The proposed Worker binding when this entry places a Member.
    #[must_use]
    pub fn target_binding(&self) -> Option<&SeatBinding> {
        self.placement().map(|(_, _, binding)| binding)
    }

    fn withdrawal(&self) -> Option<(&RoleId, &MemberId)> {
        match self {
            Self::Add { .. } => None,
            Self::Vacate { role, member } => Some((role, member)),
            Self::Transfer { role, outgoing, .. } => Some((role, outgoing)),
            Self::Reseat { source, member, .. } => Some((source, member)),
        }
    }

    pub fn placement(&self) -> Option<(&RoleId, &MemberId, &SeatBinding)> {
        match self {
            Self::Add {
                role,
                member,
                binding,
            } => Some((role, member, binding)),
            Self::Vacate { .. } => None,
            Self::Transfer {
                role,
                successor,
                binding,
                ..
            } => Some((role, successor, binding)),
            Self::Reseat {
                destination,
                member,
                binding,
                ..
            } => Some((destination, member, binding)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SeatingError {
    #[error("The Run has ended.")]
    RunEnded,
    #[error("The seating plan has no entries.")]
    EmptyPlan,
    #[error("The Role is not defined in the Formation.")]
    UnknownRole,
    #[error("The expected Member no longer occupies the Role.")]
    OccupantChanged,
    #[error("The destination Role is occupied.")]
    OccupiedRole,
    #[error("The seating plan repeats a Role, Member, or session.")]
    Conflict,
    #[error("The Member has open Assignments.")]
    OpenTasks,
    #[error("The transfer must name each open Assignment exactly once.")]
    HandoverSetChanged,
    #[error("The Assignment has an unresolved Delivery input permit.")]
    DeliveryInputUnresolved,
    #[error("The coordinator Role must remain occupied.")]
    CoordinatorRequired,
    #[error("The proposed pane and session cannot occupy this seat.")]
    IneligibleSession,
}

impl SeatingError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::RunEnded => "run_ended",
            Self::EmptyPlan | Self::UnknownRole => "invalid_arguments",
            Self::OccupantChanged | Self::OccupiedRole => "role_occupant_changed",
            Self::Conflict => "seating_plan_conflict",
            Self::OpenTasks => "member_has_open_assignments",
            Self::HandoverSetChanged => "handover_set_changed",
            Self::DeliveryInputUnresolved => "delivery_input_unresolved",
            Self::CoordinatorRequired => "coordinator_role_required",
            Self::IneligibleSession => "target_session_ineligible",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{reason}")]
pub struct SeatingPlanError {
    pub entry: Option<usize>,
    pub role: Option<RoleId>,
    pub task: Option<TaskId>,
    pub blocking_delivery: Option<crate::DeliveryId>,
    pub reason: SeatingError,
}

impl Run {
    /// Resolve a Member ID or Role selector against this Run's occupied seats.
    #[must_use]
    pub fn select_seated_member(&self, selector: &str) -> Option<&MemberId> {
        let (selector, exact) = crate::split_member_selector(selector);
        let member = self.seat_bindings.get_key_value(&MemberId(selector.into()));
        if exact || member.is_some() {
            return member.map(|(member, _)| member);
        }
        crate::select_member(
            selector,
            self.effective_roles().filter_map(|role| {
                let member = self.occupant(&role.id)?;
                self.seat_binding(member)?;
                Some((member.0.as_str(), role.id.0.as_str(), member))
            }),
        )
    }

    /// Whether an explicit fresh restart can leave this seat without work or
    /// an unresolved input admission.
    #[must_use]
    pub fn can_restart_member(&self, member: &MemberId, binding: &SeatBinding) -> bool {
        matches!(self.unique_open_task_for(member), Ok(None))
            && !self
                .deliveries
                .values()
                .any(|delivery| delivery.destination == *binding && delivery.input_unresolved())
    }

    /// Check the authenticated principal against the pre-command Run state.
    pub fn can_manage_seating(&self, actor: &SeatingActor) -> bool {
        if self.is_ended() {
            return false;
        }
        match actor {
            SeatingActor::Operator { operator_id } => self.operator_id() == Some(operator_id),
            SeatingActor::EnrolledWorker { .. } => false,
            SeatingActor::Member {
                member,
                role,
                session_id,
            } => {
                !session_id.is_empty()
                    && role == &self.start.definition.coordinator
                    && self.occupant(role) == Some(member)
                    && self
                        .seat_binding(member)
                        .is_some_and(|binding| &binding.session_id == session_id)
            }
        }
    }

    /// Identifies the seating state and open work relevant to a confirmed plan.
    pub fn seating_revision(&self, changes: &[SeatingChange]) -> Vec<usize> {
        Self::seating_revision_from_snapshot(changes, self.last_seating_change, |member| {
            self.last_open_work_change.get(member).copied()
        })
    }

    /// Capture seating and open-work revisions for confirmation before the
    /// caller has selected a plan. Members appear in Formation Role order.
    pub fn seating_revision_snapshot(&self) -> (usize, impl Iterator<Item = (&MemberId, usize)>) {
        let members = self.effective_roles().filter_map(|role| {
            let member = self.occupant(&role.id)?;
            let revision = self
                .last_open_work_change
                .get(member)
                .copied()
                .unwrap_or_default();
            Some((member, revision))
        });
        (self.last_seating_change, members)
    }

    /// Build the expected revision for a plan from revisions captured at read
    /// time. A missing Member revision represents no recorded open-work change.
    pub fn seating_revision_from_snapshot(
        changes: &[SeatingChange],
        seating: usize,
        mut open_work: impl FnMut(&MemberId) -> Option<usize>,
    ) -> Vec<usize> {
        let mut members: Vec<_> = changes
            .iter()
            .filter_map(SeatingChange::withdrawal)
            .map(|(_, member)| member)
            .collect();
        members.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        members.dedup();
        std::iter::once(seating)
            .chain(
                members
                    .into_iter()
                    .map(|member| open_work(member).unwrap_or_default()),
            )
            .collect()
    }

    /// The recorded binding of a seated Member, if the Event carried one.
    pub fn seat_binding(&self, member: &MemberId) -> Option<&SeatBinding> {
        self.seat_bindings.get(member)
    }

    pub(super) fn rebind_member(
        &mut self,
        member: &MemberId,
        destination: &SeatBinding,
        administrator_recovery: bool,
    ) -> Result<(), TransitionError> {
        let old = self
            .seat_bindings
            .get(member)
            .ok_or(TransitionError::MemberNotSeated)?;
        if self.is_ended()
            || (administrator_recovery
                && self.occupant(&self.start_facts().definition.coordinator) != Some(member))
            || (old.node_id != destination.node_id && !administrator_recovery)
            || old == destination
            || destination.pane_id.is_empty()
            || destination.session_id.is_empty()
            || !self.rebind_target_is_vacant(member, destination)
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        for state in self.deliveries.values_mut().filter(|state| {
            &state.destination == old
                && state.task.as_ref().is_some_and(|id| {
                    self.tasks.get(id).is_some_and(|task| {
                        &task.task.member == member && task.generation == state.task_generation
                    })
                })
        }) {
            state.retired = true;
        }
        for (delivery, recipient) in &self.message_notices {
            if recipient == member
                && let Some(state) = self.deliveries.get_mut(delivery)
                && &state.destination == old
            {
                state.retired = true;
            }
        }
        self.seat_bindings
            .insert(member.clone(), destination.clone());
        Ok(())
    }

    pub(super) fn attach_member_session(
        &mut self,
        member: &MemberId,
        window: &str,
        session: &str,
    ) -> Result<(), TransitionError> {
        let old = self
            .seat_binding(member)
            .ok_or(TransitionError::MemberNotSeated)?;
        if self.is_ended()
            || !old.awaiting_session()
            || old.window_id.as_deref() != Some(window)
            || session.is_empty()
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        let destination = SeatBinding {
            node_id: old.node_id.clone(),
            pane_id: old.pane_id.clone(),
            session_id: session.to_owned(),
            window_id: None,
        };
        if !self.rebind_target_is_vacant(member, &destination) {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        let old = old.clone();
        for delivery in self
            .deliveries
            .values_mut()
            .filter(|delivery| delivery.destination == old && !delivery.retired)
        {
            delivery.destination = destination.clone();
        }
        self.seat_bindings.insert(member.clone(), destination);
        Ok(())
    }

    /// A replacement can reuse its old target, or a target free in this Team.
    pub fn rebind_target_is_vacant(&self, member: &MemberId, destination: &SeatBinding) -> bool {
        !self
            .seat_bindings
            .iter()
            .any(|(occupant, binding)| occupant != member && binding.overlaps(destination))
    }

    /// Validate against one base and apply the final seating atomically.
    ///
    /// The caller supplies already-authorized, current observations. On
    /// failure, the original seating and Tasks remain intact.
    pub fn apply_seating_plan(
        &mut self,
        changes: &[SeatingChange],
    ) -> Result<(), SeatingPlanError> {
        if self.is_ended() {
            return Err(SeatingPlanError {
                entry: None,
                role: None,
                task: None,
                blocking_delivery: None,
                reason: SeatingError::RunEnded,
            });
        }
        if changes.is_empty() {
            return Err(SeatingPlanError {
                entry: None,
                role: None,
                task: None,
                blocking_delivery: None,
                reason: SeatingError::EmptyPlan,
            });
        }

        let withdrawals: HashSet<_> = changes
            .iter()
            .filter_map(SeatingChange::withdrawal)
            .map(|(role, _)| role)
            .collect();
        let coordinator = &self.start.definition.coordinator;
        let coordinator_placed = changes.iter().any(|change| {
            change
                .placement()
                .is_some_and(|(role, _, _)| role == coordinator)
        });
        let mut withdrawn = HashSet::new();
        let mut placed = HashSet::new();
        let mut members = HashSet::new();
        let mut targets = Vec::<&SeatBinding>::new();

        for (index, change) in changes.iter().enumerate() {
            let reject = |role: &RoleId, reason, task| SeatingPlanError {
                entry: Some(index),
                role: Some(role.clone()),
                task,
                blocking_delivery: None,
                reason,
            };
            if let Some((role, member)) = change.withdrawal() {
                if self.occupant(role) != Some(member) {
                    return Err(reject(role, SeatingError::OccupantChanged, None));
                }
                if !withdrawn.insert(role) {
                    return Err(reject(role, SeatingError::Conflict, None));
                }
                if let Some((task, delivery)) = self.unresolved_notice_input(member) {
                    let mut error = reject(role, SeatingError::DeliveryInputUnresolved, Some(task));
                    error.blocking_delivery = Some(delivery);
                    return Err(error);
                }
                let open = self.open_tasks_for(member);
                if let SeatingChange::Transfer { tasks, .. } = change {
                    let supplied: HashSet<_> = tasks.iter().collect();
                    let missing = open.iter().find(|id| !supplied.contains(*id));
                    let extra = tasks.iter().find(|id| !open.contains(id));
                    if supplied.len() != tasks.len() || missing.is_some() || extra.is_some() {
                        return Err(reject(
                            role,
                            SeatingError::HandoverSetChanged,
                            missing.copied().or(extra).cloned(),
                        ));
                    }
                    for task in open {
                        if self.require_no_unresolved_input(Some(task)).is_err() {
                            return Err(reject(
                                role,
                                SeatingError::DeliveryInputUnresolved,
                                Some(task.clone()),
                            ));
                        }
                    }
                } else if let Some(task) = open.first() {
                    let mut error = reject(role, SeatingError::OpenTasks, Some((*task).clone()));
                    error.blocking_delivery = open.iter().find_map(|task| {
                        match self.require_no_unresolved_input(Some(task)) {
                            Err(TransitionError::DeliveryInputUnresolved { delivery }) => {
                                Some(delivery)
                            }
                            _ => None,
                        }
                    });
                    return Err(error);
                }
                if role == coordinator
                    && !coordinator_placed
                    && matches!(change, SeatingChange::Vacate { .. })
                {
                    return Err(reject(role, SeatingError::CoordinatorRequired, None));
                }
            }
            if let Some((role, member, binding)) = change.placement() {
                if !self
                    .effective_roles()
                    .any(|candidate| candidate.id == *role)
                {
                    return Err(reject(role, SeatingError::UnknownRole, None));
                }
                if self.occupant(role).is_some() && !withdrawals.contains(role) {
                    return Err(reject(role, SeatingError::OccupiedRole, None));
                }
                if !placed.insert(role)
                    || !members.insert(member)
                    || targets
                        .iter()
                        .any(|target| target.overlaps_seating(binding))
                {
                    return Err(reject(role, SeatingError::Conflict, None));
                }
                targets.push(binding);
                if binding.session_id.is_empty() && !binding.awaiting_session() {
                    return Err(reject(role, SeatingError::IneligibleSession, None));
                }
                let base_binding = self.seat_binding(member);
                if let SeatingChange::Reseat { source, .. } = change {
                    if source == role || base_binding != Some(binding) {
                        return Err(reject(role, SeatingError::IneligibleSession, None));
                    }
                } else {
                    if self.member_roles.contains_key(member) {
                        return Err(reject(role, SeatingError::Conflict, None));
                    }
                    if self
                        .seat_bindings
                        .values()
                        .any(|seat| seat.overlaps_seating(binding))
                    {
                        return Err(reject(role, SeatingError::IneligibleSession, None));
                    }
                }
            }
        }

        if !coordinator_placed
            && (withdrawals.contains(coordinator) || self.occupant(coordinator).is_none())
        {
            let entry = changes.iter().position(|change| {
                change
                    .withdrawal()
                    .is_some_and(|(role, _)| role == coordinator)
            });
            return Err(SeatingPlanError {
                entry,
                role: Some(coordinator.clone()),
                task: None,
                blocking_delivery: None,
                reason: SeatingError::CoordinatorRequired,
            });
        }

        for change in changes {
            if let Some((role, member)) = change.withdrawal() {
                self.withdraw_notices(member);
                self.occupants.remove(role);
                self.seat_bindings.remove(member);
            }
        }
        for change in changes {
            if let Some((role, member, binding)) = change.placement() {
                self.occupants.insert(role.clone(), member.clone());
                self.member_roles.insert(member.clone(), role.clone());
                self.seat_bindings.insert(member.clone(), binding.clone());
            }
            if let SeatingChange::Transfer {
                successor, tasks, ..
            } = change
            {
                for id in tasks {
                    let state = self.tasks.get_mut(id).expect("validated open Assignment");
                    state.reassign(successor);
                }
            }
        }
        Ok(())
    }

    /// Return the currently assigned open Task identifiers in stable order.
    pub fn open_tasks_for(&self, member: &MemberId) -> Vec<&TaskId> {
        let mut ids: Vec<_> = self
            .tasks
            .iter()
            .filter(|(_, state)| state.task.member == *member && !state.closed)
            .map(|(id, _)| id)
            .collect();
        ids.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        ids
    }

    /// Identify the only open Task without collecting or ordering its peers.
    pub fn unique_open_task_for(
        &self,
        member: &MemberId,
    ) -> Result<Option<&TaskId>, OpenTaskSelectionError> {
        let mut ids = self
            .tasks
            .iter()
            .filter(|(_, state)| state.task.member == *member && !state.closed)
            .map(|(id, _)| id);
        let first = ids.next();
        if ids.next().is_some() {
            return Err(OpenTaskSelectionError);
        }
        Ok(first)
    }

    pub(super) fn replay_seating_batch(
        &mut self,
        events: &[RunEvent],
        first: usize,
        count: usize,
        initial: bool,
        preceding: usize,
    ) -> Result<usize, ReplayError> {
        let invalid = || ReplayError::InvalidEvent {
            index: first.saturating_sub(1),
            source: TransitionError::InvalidSeatingBatch,
        };
        let end = first.checked_add(count).ok_or_else(invalid)?;
        let batch = events.get(first..end).ok_or_else(invalid)?;
        let mut changes = Vec::new();
        for event in batch {
            if event.run != self.id {
                return Err(invalid());
            }
            match &event.transition {
                RunTransition::ChangeSeat(change)
                    if !initial || matches!(change, SeatingChange::Add { .. }) =>
                {
                    changes.push(change.clone());
                }
                RunTransition::SeatingHandover {
                    task, successor, ..
                } if !initial => match changes.last_mut() {
                    Some(SeatingChange::Transfer {
                        successor: expected,
                        tasks,
                        ..
                    }) if successor == expected => {
                        tasks.push(task.clone());
                    }
                    _ => return Err(invalid()),
                },
                _ => return Err(invalid()),
            }
        }
        self.apply_seating_plan(&changes)
            .map_err(|source| ReplayError::InvalidSeatingPlan {
                index: first.saturating_sub(1),
                source,
            })?;
        self.event_count = preceding + end;
        let seating_change = self.event_count - 1;
        self.last_seating_change = seating_change;
        for change in changes {
            if let SeatingChange::Transfer {
                outgoing,
                successor,
                tasks,
                ..
            } = change
                && !tasks.is_empty()
            {
                self.last_open_work_change.insert(outgoing, seating_change);
                self.last_open_work_change.insert(successor, seating_change);
            }
        }
        Ok(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_confirmed_revision_uses_only_unique_withdrawn_members_in_id_order() {
        let role = RoleId("reviewer".into());
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        let changes = [
            SeatingChange::Transfer {
                role: role.clone(),
                outgoing: MemberId("z-member".into()),
                successor: MemberId("successor".into()),
                binding: binding.clone(),
                tasks: Vec::new(),
            },
            SeatingChange::Add {
                role: role.clone(),
                member: MemberId("new-member".into()),
                binding: binding.clone(),
            },
            SeatingChange::Reseat {
                source: role.clone(),
                destination: RoleId("tester".into()),
                member: MemberId("a-member".into()),
                binding,
            },
            SeatingChange::Vacate {
                role,
                member: MemberId("z-member".into()),
            },
        ];
        let expected =
            Run::seating_revision_from_snapshot(&changes, 11, |member| match member.0.as_str() {
                "a-member" => None,
                "z-member" => Some(7),
                unexpected => panic!("Unexpected revision lookup for {unexpected}"),
            });
        assert_eq!(expected, [11, 0, 7]);
    }
}
