//! Authorization and lifetime rules for Worker and Member credentials.

mod member_tokens;

pub use member_tokens::MemberCredentials;

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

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

    /// Create the state behind a Worker pairing link.
    ///
    /// Use the canonical server origin. In the transport adapter, associate
    /// the link token with this state without retaining the bearer value.
    pub fn pairing_link(
        &self,
        origin: &str,
        node_id: &str,
        now: Instant,
        lifetimes: ServerCredentialLifetimes,
    ) -> PairingLink {
        PairingLink {
            origin: origin.to_owned(),
            node_id: node_id.to_owned(),
            issued_at: now,
            lifetime: lifetimes.worker_pairing_link(),
            active: true,
        }
    }

    pub fn revoke_pairing_link(&self, link: &mut PairingLink) {
        link.active = false;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnrollmentScope {
    Client,
    Worker,
}

#[derive(Debug, Eq, PartialEq)]
pub enum PairingOutcome<'a> {
    Enrolled(&'a str),
    OriginMismatch,
    ScopeMismatch,
    RequestNewLink,
}

/// State associated with one authenticated presentation of a pairing link.
pub struct PairingLink {
    origin: String,
    node_id: String,
    issued_at: Instant,
    lifetime: Duration,
    active: bool,
}

impl PairingLink {
    /// Redeem a recognized link for its assigned Node.
    ///
    /// Consume the link after the registration transaction succeeds. The
    /// origin comes from the server's canonical origin.
    pub async fn redeem<E>(
        &mut self,
        origin: &str,
        scope: EnrollmentScope,
        now: Instant,
        register: impl AsyncFnOnce(&str) -> Result<(), E>,
    ) -> Result<PairingOutcome<'_>, E> {
        if !self.active || now.duration_since(self.issued_at) >= self.lifetime {
            return Ok(PairingOutcome::RequestNewLink);
        }
        if origin != self.origin {
            return Ok(PairingOutcome::OriginMismatch);
        }
        if scope != EnrollmentScope::Worker {
            return Ok(PairingOutcome::ScopeMismatch);
        }
        register(&self.node_id).await?;
        self.active = false;
        Ok(PairingOutcome::Enrolled(&self.node_id))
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
}

impl MemberBinding {
    /// Use the current occupant and binding of a Run loaded by the server.
    pub fn from_run(run: &Run, member: &MemberId) -> Option<Self> {
        let role = run.member_role(member)?;
        if run.is_ended() || run.occupant(role) != Some(member) {
            return None;
        }
        let binding = run.seat_binding(member)?;
        Some(Self {
            node_id: binding.node_id.clone(),
            run_id: run.id().0.clone(),
            member_id: member.0.clone(),
            pane_id: binding.pane_id.clone(),
            session_id: binding.session_id.clone(),
        })
    }

    fn revision<'a>(&self, observations: &'a ObservationProjection) -> Option<&'a BindingRevision> {
        observations.current_binding_revision(&self.node_id, &self.pane_id, &self.session_id)
    }
}

/// A request to verify an authorized seat at its local Worker.
pub struct PendingMemberCredential {
    binding: MemberBinding,
    revision: BindingRevision,
}

impl PendingMemberCredential {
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
