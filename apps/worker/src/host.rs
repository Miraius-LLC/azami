use std::cmp::Ordering;

use azami_agent_runtime::AgentCatalog;
use azami_client::{ObservedPane, ObservedSession};
use azami_config::ResolvedSettings;
use azami_plugin::{
    ContinuityLost, HostUnavailable, ObservationChange, PaneObservation, WorkerHost, WorkerProvider,
};

use crate::{activate_provider, observations::WorkerObservations};

/// An active provider and its initial local observation subscription.
pub struct ActiveHost {
    pub host: Box<dyn WorkerHost>,
    pub observations: WorkerObservations,
}

/// Start a configured provider and establish its initial observation view.
///
/// A disabled provider has no host or subscription. If activation or
/// observation fails, report the failure without returning a partial host.
pub async fn start_host(
    provider: Option<&dyn WorkerProvider>,
    settings: &ResolvedSettings<'_>,
) -> Result<Option<ActiveHost>, HostUnavailable> {
    let Some(host) = activate_provider(provider, settings)? else {
        return Ok(None);
    };
    let observations = WorkerObservations::subscribe(host.as_ref()).await?;
    Ok(Some(ActiveHost { host, observations }))
}

/// An observation report ready for conversion to the Worker wire request.
#[derive(Clone, Debug)]
pub struct ObservationReport<'a> {
    pub connection_generation: &'a str,
    pub sequence: u64,
    pub payload: ObservationPayload,
}

/// The observation data supplied to the server projection.
#[derive(Clone, Debug)]
pub enum ObservationPayload {
    Snapshot(Vec<ObservedPane>),
    PaneUpdated(ObservedPane),
    PaneRemoved(String),
    ContinuityLost(ContinuityLost),
}

/// Position relative to the last report accepted in the same generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationOrder {
    Next,
    Duplicate,
    OutOfOrder,
    Gap,
}

impl ObservationReport<'_> {
    /// Classify sequence order before sending. A retry keeps its original payload.
    pub fn order_after(&self, last_sequence: u64) -> ObservationOrder {
        match self.sequence.cmp(&last_sequence) {
            Ordering::Less => ObservationOrder::OutOfOrder,
            Ordering::Equal => ObservationOrder::Duplicate,
            Ordering::Greater if self.sequence - last_sequence == 1 => ObservationOrder::Next,
            Ordering::Greater => ObservationOrder::Gap,
        }
    }
}

/// Produces one sequence of reports for an authenticated connection generation.
pub struct ObservationReports<'a> {
    active: &'a mut ActiveHost,
    connection_generation: &'a str,
    catalog: &'a AgentCatalog,
    sequence: u64,
    needs_snapshot: bool,
}

impl ActiveHost {
    /// Begin reporting for a new connection, using the host's current view.
    /// Create one producer per generation and retain it across fresh snapshots.
    pub fn observation_reports<'a>(
        &'a mut self,
        connection_generation: &'a str,
        catalog: &'a AgentCatalog,
    ) -> ObservationReports<'a> {
        ObservationReports {
            active: self,
            connection_generation,
            catalog,
            sequence: 0,
            needs_snapshot: true,
        }
    }
}

impl<'a> ObservationReports<'a> {
    /// Start at one with a snapshot. A lost subscription emits a loss report,
    /// followed by a fresh snapshot on the next read.
    pub async fn next_report(&mut self) -> Result<ObservationReport<'a>, ContinuityLost> {
        let sequence = self.sequence.checked_add(1).ok_or(ContinuityLost::Gap)?;
        let payload = if self.needs_snapshot {
            let observations = &mut self.active.observations;
            if observations.current_panes().is_none() {
                *observations = WorkerObservations::subscribe(self.active.host.as_ref())
                    .await
                    .map_err(|_| ContinuityLost::Disconnected)?;
            }
            let mut panes: Vec<_> = observations
                .current_panes()
                .ok_or(ContinuityLost::Gap)?
                .map(|pane| observed_pane(pane, self.catalog))
                .collect();
            panes.sort_unstable_by(|a, b| a.pane_id.cmp(&b.pane_id));
            self.needs_snapshot = false;
            ObservationPayload::Snapshot(panes)
        } else {
            match self.active.observations.next_change().await {
                Ok(ObservationChange::PaneUpdated(pane)) => {
                    ObservationPayload::PaneUpdated(observed_pane(&pane, self.catalog))
                }
                Ok(ObservationChange::PaneRemoved(target)) => {
                    ObservationPayload::PaneRemoved(target.0)
                }
                Err(reason) => {
                    self.needs_snapshot = true;
                    ObservationPayload::ContinuityLost(reason)
                }
                Ok(_) => return Err(ContinuityLost::Gap),
            }
        };
        self.sequence = sequence;
        Ok(ObservationReport {
            connection_generation: self.connection_generation,
            sequence,
            payload,
        })
    }
}

fn observed_pane(pane: &PaneObservation, catalog: &AgentCatalog) -> ObservedPane {
    let session = pane.session.as_ref().map(|session| ObservedSession {
        session_id: session.id.0.clone(),
        agent_runtime_id: session
            .agent_label
            .as_deref()
            .and_then(|alias| catalog.resolve_herdr_alias(alias))
            .map(|definition| definition.id.as_str().to_owned()),
        activity: session.activity.clone(),
        ..ObservedSession::default()
    });
    ObservedPane {
        pane_id: pane.target.0.clone(),
        label: pane.label.clone(),
        session: session.into(),
        ..ObservedPane::default()
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, future::ready, sync::Mutex};

    use azami_plugin::{
        HostFuture, ObservationSnapshot, ObservationSubscription, ObservationUpdates, SessionId,
        SessionObservation, Submission, SubmissionOutcome, TargetId,
    };

    use super::*;

    struct FixtureHost(Mutex<VecDeque<ObservationSubscription>>);

    impl WorkerHost for FixtureHost {
        fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            Box::pin(ready(
                self.0.lock().unwrap().pop_front().ok_or(HostUnavailable),
            ))
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("observation reporting must never send input")
        }
    }

    struct Updates(VecDeque<Result<ObservationChange, ContinuityLost>>);

    impl ObservationUpdates for Updates {
        fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
            Box::pin(ready(self.0.pop_front().expect("unexpected update read")))
        }
    }

    fn pane(id: &str, agent: &str) -> PaneObservation {
        PaneObservation {
            target: TargetId(id.into()),
            label: Some("window".into()),
            session: Some(SessionObservation {
                id: SessionId(format!("session-{id}")),
                agent_label: Some(agent.into()),
                activity: Some("idle".into()),
            }),
        }
    }

    fn subscription(
        panes: Vec<PaneObservation>,
        changes: impl IntoIterator<Item = Result<ObservationChange, ContinuityLost>>,
    ) -> ObservationSubscription {
        ObservationSubscription {
            initial: ObservationSnapshot { panes },
            updates: Box::new(Updates(changes.into_iter().collect())),
        }
    }

    #[tokio::test]
    async fn reports_snapshot_updates_and_refresh_in_connection_order() {
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            subscription(
                vec![pane("z", "unknown"), pane("a", "claude")],
                [
                    Ok(ObservationChange::PaneUpdated(pane("a", "codex"))),
                    Ok(ObservationChange::PaneRemoved(TargetId("z".into()))),
                    Err(ContinuityLost::Gap),
                ],
            ),
            subscription(Vec::new(), []),
        ]))));
        let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
        let mut active = ActiveHost { host, observations };
        let catalog = AgentCatalog::bundled().unwrap();
        let mut reports = active.observation_reports("generation-1", &catalog);

        let snapshot = reports.next_report().await.unwrap();
        assert_eq!(snapshot.connection_generation, "generation-1");
        assert_eq!(snapshot.sequence, 1);
        let ObservationPayload::Snapshot(panes) = snapshot.payload else {
            panic!("expected an initial snapshot");
        };
        assert_eq!(
            panes
                .iter()
                .map(|pane| pane.pane_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "z"]
        );
        let session = panes[0].session.as_ref().unwrap();
        assert_eq!(session.session_id, "session-a");
        assert_eq!(session.agent_runtime_id.as_deref(), Some("claude-code"));
        assert_eq!(session.activity.as_deref(), Some("idle"));
        assert_eq!(panes[0].label.as_deref(), Some("window"));
        assert_eq!(panes[1].session.as_ref().unwrap().agent_runtime_id, None);

        let update = reports.next_report().await.unwrap();
        assert_eq!(update.sequence, 2);
        let ObservationPayload::PaneUpdated(pane) = update.payload else {
            panic!("expected an update");
        };
        assert_eq!(
            pane.session.as_ref().unwrap().agent_runtime_id.as_deref(),
            Some("codex")
        );

        let removal = reports.next_report().await.unwrap();
        assert_eq!(removal.sequence, 3);
        assert!(matches!(removal.payload, ObservationPayload::PaneRemoved(id) if id == "z"));
        let lost = reports.next_report().await.unwrap();
        assert_eq!(lost.sequence, 4);
        assert!(matches!(
            lost.payload,
            ObservationPayload::ContinuityLost(ContinuityLost::Gap)
        ));
        let refreshed = reports.next_report().await.unwrap();
        assert_eq!(refreshed.sequence, 5);
        assert!(
            matches!(refreshed.payload, ObservationPayload::Snapshot(panes) if panes.is_empty())
        );
    }

    #[test]
    fn classifies_report_order_before_sending() {
        let report = ObservationReport {
            connection_generation: "generation-1",
            sequence: 3,
            payload: ObservationPayload::Snapshot(Vec::new()),
        };
        assert_eq!(report.order_after(2), ObservationOrder::Next);
        assert_eq!(report.order_after(3), ObservationOrder::Duplicate);
        assert_eq!(report.order_after(4), ObservationOrder::OutOfOrder);
        assert_eq!(report.order_after(1), ObservationOrder::Gap);
    }
}
