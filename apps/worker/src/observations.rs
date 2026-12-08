use std::collections::HashMap;

use azami_plugin::{
    ContinuityLost, HostUnavailable, ObservationChange, ObservationSubscription,
    ObservationUpdates, PaneObservation, TargetId, WorkerHost,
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
