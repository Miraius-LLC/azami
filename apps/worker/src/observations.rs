use std::collections::HashMap;

use azami_client::{MemberBindingFailure, NATIVE_LAUNCH_TARGET_PREFIX};
use azami_plugin::{
    ContinuityLost, HostUnavailable, ObservationChange, ObservationSubscription,
    ObservationUpdates, PaneObservation, SessionId, TargetId, WorkerHost, worker::OwnedLaunch,
};

fn terminal_target_allowed(id: &str) -> bool {
    if !id.starts_with(NATIVE_LAUNCH_TARGET_PREFIX) {
        return true;
    }
    crate::diagnostics::emit(
        crate::diagnostics::Priority::Important,
        format_args!(
            "Worker rejected a terminal observation using the reserved target ID prefix \
             {NATIVE_LAUNCH_TARGET_PREFIX:?}"
        ),
    );
    false
}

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
            .filter(|pane| terminal_target_allowed(&pane.target.0))
            .map(|mut pane| {
                require_native_qualification(&mut pane, updates.as_ref());
                (pane.target.clone(), pane)
            })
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

    pub(crate) fn window_layout_changed(&self) -> bool {
        self.updates
            .as_ref()
            .is_ok_and(|updates| updates.window_layout_changed())
    }

    pub(crate) fn qualified_foreground_process(
        &self,
        target: &TargetId,
    ) -> Option<(u32, std::num::NonZeroU64)> {
        let updates = self.updates.as_ref().ok()?;
        if updates.continuity_only(target) {
            return None;
        }
        updates.qualified_foreground_process(target)
    }

    pub(crate) fn foreground_claude_conversation(&self, target: &TargetId) -> Option<&str> {
        self.updates
            .as_ref()
            .ok()?
            .foreground_claude_conversation(target)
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
        let mut result = loop {
            match updates.next().await {
                Ok(ObservationChange::PaneUpdated(pane))
                    if !terminal_target_allowed(&pane.target.0) => {}
                Ok(
                    ObservationChange::PaneRemoved(target)
                    | ObservationChange::NativeWindowClosed(target),
                ) if !terminal_target_allowed(&target.0) => {}
                result => break result,
            }
        };
        match result.as_mut() {
            Ok(ObservationChange::PaneUpdated(pane)) => {
                require_native_qualification(pane, updates.as_ref());
                self.panes.insert(pane.target.clone(), pane.clone());
            }
            Ok(
                ObservationChange::PaneRemoved(target)
                | ObservationChange::NativeWindowClosed(target),
            ) => {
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

fn require_native_qualification(pane: &mut PaneObservation, updates: &dyn ObservationUpdates) {
    if pane.session.as_ref().is_some_and(|session| {
        matches!(
            session.agent_label.as_deref(),
            Some("claude" | "claude-code")
        ) || crate::claude_binding::parse(&session.id).is_some()
    }) && updates.qualified_foreground_process(&pane.target).is_none()
    {
        pane.session = None;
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
    match check_local_member_binding(host, target, expected_session).await {
        Ok(()) => Ok(true),
        Err(MemberBindingFailure::ObservationUnavailable(_)) => Err(HostUnavailable),
        Err(_) => Ok(false),
    }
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

/// Verify a fresh local binding and distinguish an absent observation from a replaced session.
pub async fn check_local_member_binding(
    host: &dyn WorkerHost,
    target: &TargetId,
    expected: &SessionId,
) -> Result<(), MemberBindingFailure> {
    if target.0.is_empty() || expected.0.is_empty() {
        return Err(MemberBindingFailure::ObservationMissing);
    }
    let session = host
        .member_binding_at(target, Some(expected))
        .await
        .map_err(|_| MemberBindingFailure::ObservationUnavailable(None))?;
    match session.as_ref() {
        Some(session) if session == expected => Ok(()),
        Some(_) => Err(MemberBindingFailure::BindingChanged),
        None => Err(MemberBindingFailure::ObservationMissing),
    }
}
