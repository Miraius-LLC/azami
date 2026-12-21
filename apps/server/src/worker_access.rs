//! Authorization and lifetime rules for Worker and Member credentials.

mod member_tokens;

pub use member_tokens::MemberCredentials;
pub(crate) use member_tokens::PreparationRejection;

use std::{collections::HashSet, time::Instant};

use azami_config::ServerCredentialLifetimes;
use azami_formation::{MemberId, Run};

use crate::observations::{BindingRevision, ObservationProjection};

/// Principal identified by the server's authentication boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerPrincipal {
    Operator,
    CoordinatorMember,
    Member,
    Worker,
}

/// Authority to enroll or revoke Workers and exclude repositories.
pub struct WorkerManagement(());

impl WorkerManagement {
    pub fn authorize(principal: WorkerPrincipal) -> Option<Self> {
        (principal == WorkerPrincipal::Operator).then_some(Self(()))
    }
}

/// The repository and Node associated with a current seat in an active Run.
pub struct ActiveRepositorySeat<'a> {
    pub run_id: &'a str,
    pub repository_id: &'a str,
    pub node_id: &'a str,
}

/// Authorize a read against current seating and deployment exclusions.
///
/// Resolve the active seat on the server. An ended Run or vacated seat
/// supplies no authorization. The deployment exclusion set is empty by
/// default and applies across Runs.
pub fn authorize_repository_read(
    authenticated_node: &str,
    run_id: &str,
    repository_id: &str,
    active_seat: Option<&ActiveRepositorySeat<'_>>,
    excluded_repositories: &HashSet<String>,
) -> bool {
    !excluded_repositories.contains(repository_id)
        && active_seat.is_some_and(|seat| {
            seat.node_id == authenticated_node
                && seat.run_id == run_id
                && seat.repository_id == repository_id
        })
}

/// The Node, Run, Member and local binding of a current seat.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemberBinding {
    pub node_id: String,
    pub run_id: String,
    pub member_id: String,
    pub pane_id: String,
    pub session_id: String,
    pub window_id: Option<String>,
    pub placement_event: String,
}

impl MemberBinding {
    /// Use the current occupant and binding of a Run loaded by the server.
    pub fn from_run(run: &Run, member: &MemberId, placement_event: &str) -> Option<Self> {
        if run.is_ended() {
            return None;
        }
        Self::occupant_binding(run, member, placement_event)
    }

    /// Match the last coordinator's seat for post-termination receipt reads.
    pub(crate) fn ended_coordinator(
        run: &Run,
        member: &MemberId,
        placement_event: &str,
    ) -> Option<Self> {
        if !run.has_late_delivery_receipts()
            || run.occupant(&run.start_facts().definition.coordinator) != Some(member)
        {
            return None;
        }
        Self::occupant_binding(run, member, placement_event)
    }

    pub(crate) fn occupant_binding(
        run: &Run,
        member: &MemberId,
        placement_event: &str,
    ) -> Option<Self> {
        let role = run.member_role(member)?;
        if run.occupant(role) != Some(member) {
            return None;
        }
        let binding = run.seat_binding(member)?;
        Some(Self {
            node_id: binding.node_id.clone(),
            run_id: run.id().0.clone(),
            member_id: member.0.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
            window_id: binding.window_id.clone(),
            placement_event: placement_event.into(),
        })
    }

    fn revision<'a>(&self, observations: &'a ObservationProjection) -> Option<&'a BindingRevision> {
        if let Some(window) = &self.window_id
            && !matches!(observations.pane(&self.pane_id), crate::observations::PaneView::Current(pane)
                if pane.observation.window_id.as_ref() == Some(window))
        {
            return None;
        }
        observations.current_binding_revision(&self.node_id, &self.pane_id, &self.session_id)
    }
}

/// A request to verify an authorized seat at its local Worker.
pub struct PendingMemberCredential {
    binding: MemberBinding,
    revision: BindingRevision,
}

impl PendingMemberCredential {
    pub(crate) fn revision(&self) -> &BindingRevision {
        &self.revision
    }

    /// Use the current seat from the server's authorized Run view.
    pub fn prepare(
        authenticated_node: &str,
        seat: &MemberBinding,
        observations: &ObservationProjection,
    ) -> Option<Self> {
        if authenticated_node != seat.node_id {
            return None;
        }
        Some(Self {
            binding: seat.clone(),
            revision: seat.revision(observations)?.clone(),
        })
    }

    /// Consume this request after its authenticated Worker rechecks the binding.
    ///
    /// The response must belong to this request, and the seat and its
    /// observation must still match when the response is accepted.
    pub fn confirm(
        self,
        authenticated_node: &str,
        local_verification: &MemberBinding,
        current_seat: &MemberBinding,
        observations: &ObservationProjection,
        now: Instant,
        lifetimes: ServerCredentialLifetimes,
    ) -> Option<MemberCredentialAuthorization> {
        if authenticated_node != self.binding.node_id
            || local_verification != &self.binding
            || current_seat != &self.binding
            || current_seat.revision(observations) != Some(&self.revision)
        {
            return None;
        }
        Some(MemberCredentialAuthorization {
            binding: self.binding,
            revision: self.revision,
            expires_at: now.checked_add(lifetimes.member_credential())?,
        })
    }
}

/// Server-held authorization attached to a short-lived opaque credential.
pub struct MemberCredentialAuthorization {
    binding: MemberBinding,
    revision: BindingRevision,
    expires_at: Instant,
}

impl MemberCredentialAuthorization {
    /// Recheck expiry and binding before identifying the caller as this Member.
    pub fn authenticate(
        &self,
        current_seat: &MemberBinding,
        observations: &ObservationProjection,
        now: Instant,
    ) -> bool {
        now < self.expires_at
            && current_seat == &self.binding
            && current_seat.revision(observations) == Some(&self.revision)
    }
}
