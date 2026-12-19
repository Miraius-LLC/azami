use std::collections::HashMap;

use azami_client::{ClientError, MemberBindingFailure};
use azami_plugin::{
    ContinuityLost, HostUnavailable, ObservationChange, ObservationSubscription,
    ObservationUpdates, PaneObservation, SessionId, TargetId, WorkerHost, worker::OwnedLaunch,
};

/// The Worker's current pane observations from one provider subscription.
pub struct WorkerObservations {
    panes: HashMap<TargetId, PaneObservation>,
    updates: Result<Box<dyn ObservationUpdates>, ContinuityLost>,
}

impl WorkerObservations {
    /// Start a subscription and build the initial view from its snapshot.
    pub async fn subscribe(host: &dyn WorkerHost) -> Result<Self, HostUnavailable> {
        let ObservationSubscription { initial, updates } = host.observe().await?;
        let panes = initial
            .panes
            .into_iter()
            .map(|pane| (pane.target.clone(), pane))
            .collect();
        Ok(Self {
            panes,
            updates: Ok(updates),
        })
    }

    /// Current panes in unspecified order. An empty view is distinct from lost continuity.
    pub fn current_panes(&self) -> Option<impl Iterator<Item = &PaneObservation>> {
        self.updates.as_ref().ok().map(|_| self.panes.values())
    }

    /// Look up a pane while this subscription has continuity.
    pub fn current_pane(&self, target: &TargetId) -> Option<&PaneObservation> {
        self.updates.as_ref().ok()?;
        self.panes.get(target)
    }

    pub(crate) fn continuity_only(&self, target: &TargetId) -> bool {
        self.updates
            .as_ref()
            .is_ok_and(|updates| updates.continuity_only(target))
    }

    pub(crate) fn foreground_claude_launch(
        &self,
        target: &TargetId,
    ) -> Option<(u32, std::num::NonZeroU64)> {
        self.updates.as_ref().ok()?.foreground_claude_launch(target)
    }

    pub(crate) fn owned_launch(&self, target: &TargetId) -> Option<OwnedLaunch> {
        self.updates.as_ref().ok()?.owned_launch(target)
    }

    /// Apply and return the next ordered change. After continuity is lost,
    /// start a new subscription to obtain another snapshot.
    pub async fn next_change(&mut self) -> Result<ObservationChange, ContinuityLost> {
        // A cancelled read may already have consumed a provider change.
        let mut updates = match std::mem::replace(&mut self.updates, Err(ContinuityLost::Gap)) {
            Ok(updates) => updates,
            Err(reason) => return self.invalidate(reason),
        };
        let result = updates.next().await;
        match result.as_ref() {
            Ok(ObservationChange::PaneUpdated(pane)) => {
                self.panes.insert(pane.target.clone(), pane.clone());
            }
            Ok(ObservationChange::PaneRemoved(target)) => {
                self.panes.remove(target);
            }
            Ok(_) => return self.invalidate(ContinuityLost::Gap),
            Err(reason) => return self.invalidate(*reason),
        }
        self.updates = Ok(updates);
        result
    }

    fn invalidate(&mut self, reason: ContinuityLost) -> Result<ObservationChange, ContinuityLost> {
        self.updates = Err(reason);
        self.panes.clear();
        Err(reason)
    }
}

/// Check the expected binding against a fresh snapshot from the local provider.
///
/// The result is point-in-time evidence for credential issuance. Use an
/// authorized expected binding, and validate the current binding again when
/// the credential is presented.
pub async fn verify_local_binding(
    host: &dyn WorkerHost,
    target: &TargetId,
    expected_session: &SessionId,
) -> Result<bool, HostUnavailable> {
    if target.0.is_empty() || expected_session.0.is_empty() {
        return Ok(false);
    }
    Ok(host
        .member_binding_at(target, Some(expected_session))
        .await?
        .as_ref()
        == Some(expected_session))
}

/// Select a unique usable session from the local provider snapshot.
pub fn observed_member_session<'a>(
    panes: &'a [PaneObservation],
    target: &TargetId,
) -> Option<&'a SessionId> {
    let mut matches = panes.iter().filter(|pane| &pane.target == target);
    let session = &matches.next()?.session.as_ref()?.id;
    (!session.0.is_empty() && matches.next().is_none()).then_some(session)
}

pub(crate) async fn check_local_member_binding(
    host: &dyn WorkerHost,
    target: &TargetId,
    expected: &SessionId,
) -> Result<(), ClientError> {
    let session = host
        .member_binding_at(target, Some(expected))
        .await
        .map_err(|_| {
            ClientError::MemberBinding(MemberBindingFailure::ObservationUnavailable(None))
        })?;
    match session.as_ref() {
        Some(session) if session == expected => Ok(()),
        Some(_) => Err(ClientError::MemberBinding(
            MemberBindingFailure::BindingChanged,
        )),
        None => Err(ClientError::MemberBinding(
            MemberBindingFailure::ObservationMissing,
        )),
    }
}
