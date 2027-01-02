use std::{sync::Arc, time::Duration};

use azami_agent_runtime::AgentCatalog;
use azami_client::{
    ClientError, ConnectedWorker, ObservationContinuityLost, ObservationContinuityReason,
    ObservationSnapshot, ObservedPane, ObservedSession, OwnedLaunchObservation,
    OwnedLaunchProvider, WorkerObservationOutcome, WorkerObservationReport,
};
use azami_config::{ResolvedSettings, WorkerTiming};
use azami_plugin::{
    ContinuityLost, HostUnavailable, ObservationChange, PaneObservation, WorkerHost, WorkerProvider,
};

use crate::{activate_provider, connection::next_retry_delay, observations::WorkerObservations};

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
pub struct ObservationReport {
    pub connection_generation: Arc<str>,
    pub sequence: u64,
    pub payload: ObservationPayload,
}

/// The observation data supplied to the server projection.
#[derive(Clone, Debug)]
pub enum ObservationPayload {
    Snapshot(Vec<ObservedPane>),
    PaneUpdated(Box<ObservedPane>),
    PaneRemoved(String),
    NativeWindowClosed(String),
    ContinuityLost(ContinuityLost),
}

/// Produces one sequence of reports for an authenticated connection generation.
pub struct ObservationReports {
    host: Option<Arc<dyn WorkerHost>>,
    observations: Option<WorkerObservations>,
    connection_generation: Arc<str>,
    catalog: Arc<AgentCatalog>,
    sequence: u64,
    snapshot: Option<SnapshotSource>,
    backoff_before_snapshot: bool,
    terminals: Terminals,
}

/// Conversations last seen in each terminal, whichever source reported them.
#[derive(Default)]
struct Terminals {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    records: crate::window_records::WindowRecords,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    occupants: Option<std::collections::HashMap<String, azami_plugin::worker::WindowOccupant>>,
}

impl Terminals {
    /// Load what an earlier Worker saved before this one observes the windows.
    fn recover(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.occupants.is_none() {
            self.occupants = Some(self.records.occupants());
        }
    }

    /// Name the conversations that ended where this pane's foreground agent runs.
    fn observe(
        &mut self,
        pane: &PaneObservation,
        _process: Option<(u32, std::num::NonZeroU64)>,
        _conversation: Option<&str>,
    ) -> Vec<azami_plugin::worker::ReplacedConversation> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(process) = _process
            && let Some(window) = &pane.window_id
            && let Some(session) = &pane.session
            && let Some(uid) = azami_plugin::claude_process::worker_effective_uid()
            && let Some(terminal) = crate::claude::foreground_terminal(process, uid)
        {
            let published = azami_plugin::worker::EndedWindow {
                destination_alias: None,
                pane_id: pane.target.0.clone(),
                session_id: session.id.0.clone(),
                window_id: window.clone(),
            };
            let occupants = self.occupants.get_or_insert_default();
            let ended = azami_plugin::worker::replaced_conversations(
                occupants,
                terminal.clone(),
                process,
                published.clone(),
                (session.window_rebind_verified, same_claude_conversation),
                uid,
            );
            if let Some(occupant) = occupants.get(&terminal) {
                // An agent opened inside another leaves the recorded conversation in place.
                let conversation = _conversation
                    .filter(|_| occupant.process == process && occupant.conversation == published);
                self.records.save(&terminal, occupant, conversation);
            }
            return ended;
        }
        Vec::new()
    }
}

/// Whether two bindings are addresses of one Claude Code conversation.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn same_claude_conversation(left: &str, right: &str) -> bool {
    use azami_formation::PlainClaudeSession;
    let conversation = |binding: &str| {
        PlainClaudeSession::parse(binding).map_or_else(
            || {
                let [_, agent, conversation] = serde_json::from_str::<[String; 3]>(binding).ok()?;
                (agent == PlainClaudeSession::ADAPTER_AGENT).then_some(conversation)
            },
            |native| Some(native.conversation.to_owned()),
        )
    };
    conversation(left).is_some_and(|left| conversation(right) == Some(left))
}

#[derive(Clone, Copy)]
enum SnapshotSource {
    CurrentView,
    FreshSubscription,
}

impl ActiveHost {
    /// Split the host for delivery and observation reporting.
    /// Create one producer per generation and retain it across fresh snapshots.
    pub fn into_observation_reports(
        self,
        connection_generation: Arc<str>,
        catalog: Arc<AgentCatalog>,
    ) -> (Arc<dyn WorkerHost>, ObservationReports) {
        let host: Arc<dyn WorkerHost> = self.host.into();
        let reports = ObservationReports {
            host: Some(Arc::clone(&host)),
            observations: Some(self.observations),
            connection_generation,
            catalog,
            sequence: 0,
            snapshot: Some(SnapshotSource::CurrentView),
            backoff_before_snapshot: false,
            terminals: Terminals::default(),
        };
        (host, reports)
    }
}

impl ObservationReports {
    pub(crate) fn direct_input(&self) -> Option<(Arc<dyn WorkerHost>, Arc<AgentCatalog>)> {
        Some((self.host.as_ref()?.clone(), self.catalog.clone()))
    }

    /// Keep the last conversation of each terminal under the Worker's data directory.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn with_data_directory(mut self, directory: Option<&std::path::Path>) -> Self {
        if let Some(directory) = directory {
            self.terminals.records =
                crate::window_records::WindowRecords::new(directory.join("window-records"));
        }
        self
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn recover_windows(&self, worker: &ConnectedWorker) {
        let Some(host) = &self.host else {
            return;
        };
        let seats = worker
            .terminal_placements()
            .iter()
            .map(|binding| azami_plugin::worker::RecordedWindow {
                process: azami_plugin::worker::RecordedProcess::Unknown,
                conversation: None,
                window: azami_plugin::worker::EndedWindow {
                    destination_alias: None,
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    window_id: binding.window_id.clone(),
                },
            })
            .collect();
        host.seed_recorded_windows(self.terminals.records.identify(seats));
    }

    pub(crate) fn supports_owned_observations(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| host.supports_owned_observations())
    }

    pub(crate) fn for_host(
        host: Box<dyn WorkerHost>,
        connection_generation: Arc<str>,
        catalog: Arc<AgentCatalog>,
    ) -> Self {
        Self {
            host: Some(host.into()),
            observations: None,
            connection_generation,
            catalog,
            sequence: 0,
            snapshot: Some(SnapshotSource::FreshSubscription),
            backoff_before_snapshot: false,
            terminals: Terminals::default(),
        }
    }

    async fn next_report_with_retry(
        &mut self,
        timing: WorkerTiming,
        mut wait: impl AsyncFnMut(Duration),
    ) -> Result<ObservationReport, ContinuityLost> {
        let mut delay = timing.reconnect_initial_delay;
        if std::mem::take(&mut self.backoff_before_snapshot) {
            wait(delay).await;
            delay = next_retry_delay(delay, timing.reconnect_max_delay);
        }
        loop {
            match self.next_report().await {
                Ok(report) => {
                    if let ObservationPayload::ContinuityLost(reason) = &report.payload {
                        crate::diagnostics::emit(
                            crate::diagnostics::Priority::Important,
                            format_args!(
                                "Worker observation continuity lost ({reason:?}); resubscribing"
                            ),
                        );
                        self.backoff_before_snapshot = true;
                    }
                    return Ok(report);
                }
                // Keep renewing the lease while the local subscription is unavailable.
                // Each successful report ends this retry sequence.
                Err(ContinuityLost::Disconnected) => {
                    wait(delay).await;
                    delay = next_retry_delay(delay, timing.reconnect_max_delay);
                }
                result => return result,
            }
        }
    }

    pub(crate) async fn initialize(&mut self, worker: &ConnectedWorker) -> Result<(), ClientError> {
        let report = self
            .next_report()
            .await
            .map_err(|_| ClientError::Unavailable)?;
        let ObservationPayload::Snapshot(panes) = report.payload else {
            return Err(ClientError::Unavailable);
        };
        match worker
            .report_observations(
                report.sequence,
                WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                    panes,
                    ..Default::default()
                })),
            )
            .await?
        {
            WorkerObservationOutcome::Accepted => Ok(()),
            WorkerObservationOutcome::SnapshotRequired => Err(ClientError::Unavailable),
        }
    }

    pub(crate) async fn send_until_disconnected(
        &mut self,
        worker: &ConnectedWorker,
        timing: WorkerTiming,
        mut on_report: impl FnMut(&ObservationPayload),
        mut on_first_snapshot: impl FnMut(),
    ) -> ClientError {
        let mut accepted_snapshot = false;
        loop {
            let report = match self
                .next_report_with_retry(timing, tokio::time::sleep)
                .await
            {
                Ok(report) => report,
                Err(_) => return ClientError::Unavailable,
            };
            on_report(&report.payload);
            let snapshot = matches!(&report.payload, ObservationPayload::Snapshot(_));
            let native_window_closed =
                matches!(&report.payload, ObservationPayload::NativeWindowClosed(_));
            let payload = match report.payload {
                ObservationPayload::Snapshot(panes) => {
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes,
                        ..Default::default()
                    }))
                }
                ObservationPayload::PaneUpdated(pane) => WorkerObservationReport::PaneUpdated(pane),
                ObservationPayload::PaneRemoved(id)
                | ObservationPayload::NativeWindowClosed(id) => {
                    WorkerObservationReport::PaneRemovedId(id)
                }
                ObservationPayload::ContinuityLost(reason) => {
                    let reason = match reason {
                        ContinuityLost::Disconnected => ObservationContinuityReason::Disconnected,
                        _ => ObservationContinuityReason::Gap,
                    };
                    WorkerObservationReport::ContinuityLost(Box::new(ObservationContinuityLost {
                        reason: reason.into(),
                        ..Default::default()
                    }))
                }
            };
            match worker
                .report_terminal_observation(report.sequence, payload, native_window_closed)
                .await
            {
                Ok(WorkerObservationOutcome::Accepted) => {
                    if snapshot && !accepted_snapshot {
                        accepted_snapshot = true;
                        on_first_snapshot();
                    }
                }
                Ok(WorkerObservationOutcome::SnapshotRequired) => self.require_snapshot(),
                Err(error) => return error,
            }
        }
    }

    /// Use a fresh host snapshot and restart numbering for a new generation.
    pub fn restart(&mut self, connection_generation: Arc<str>) {
        if connection_generation != self.connection_generation {
            self.connection_generation = connection_generation;
            self.sequence = 0;
            self.snapshot = Some(SnapshotSource::FreshSubscription);
            self.backoff_before_snapshot = false;
        }
    }

    /// Send the current view in response to a snapshot request from the server.
    pub fn require_snapshot(&mut self) {
        self.snapshot.get_or_insert(SnapshotSource::CurrentView);
    }

    /// Start at one with a snapshot and emit consecutive reports. A lost
    /// subscription emits a loss report, then needs a fresh snapshot.
    /// The server projection checks report order and handles identical retries.
    pub async fn next_report(&mut self) -> Result<ObservationReport, ContinuityLost> {
        let sequence = self.sequence.checked_add(1).ok_or(ContinuityLost::Gap)?;
        let payload = if let Some(source) = self.snapshot {
            let observations = &mut self.observations;
            self.terminals.recover();
            if matches!(source, SnapshotSource::FreshSubscription)
                || observations
                    .as_ref()
                    .and_then(WorkerObservations::current_panes)
                    .is_none()
            {
                *observations = Some(
                    WorkerObservations::subscribe(
                        self.host.as_deref().ok_or(ContinuityLost::Disconnected)?,
                    )
                    .await
                    .map_err(|_| ContinuityLost::Disconnected)?,
                );
            }
            let observations = observations.as_ref().ok_or(ContinuityLost::Gap)?;
            let mut panes: Vec<_> = observations
                .current_panes()
                .ok_or(ContinuityLost::Gap)?
                .map(|pane| {
                    let process = observations.conversation_process(&pane.target);
                    let conversation = observations.claude_conversation(&pane.target);
                    observed_pane(
                        pane,
                        self.terminals.observe(pane, process, conversation),
                        &self.catalog,
                        observations.continuity_only(&pane.target),
                        observations.qualified_foreground_process(&pane.target),
                        observations.owned_launch(&pane.target),
                        &self.connection_generation,
                    )
                })
                .collect();
            panes.sort_unstable_by(|a, b| a.pane_id.cmp(&b.pane_id));
            self.snapshot = None;
            ObservationPayload::Snapshot(panes)
        } else {
            let observations = self.observations.as_mut().ok_or(ContinuityLost::Gap)?;
            match observations.next_change().await {
                Ok(ObservationChange::PaneUpdated(pane)) => {
                    let process = observations.conversation_process(&pane.target);
                    let conversation = observations.claude_conversation(&pane.target);
                    ObservationPayload::PaneUpdated(Box::new(observed_pane(
                        &pane,
                        self.terminals.observe(&pane, process, conversation),
                        &self.catalog,
                        observations.continuity_only(&pane.target),
                        observations.qualified_foreground_process(&pane.target),
                        observations.owned_launch(&pane.target),
                        &self.connection_generation,
                    )))
                }
                Ok(ObservationChange::PaneRemoved(target)) => {
                    ObservationPayload::PaneRemoved(target.0)
                }
                Ok(ObservationChange::NativeWindowClosed(target)) => {
                    ObservationPayload::NativeWindowClosed(target.0)
                }
                Err(reason) => {
                    self.snapshot = Some(SnapshotSource::FreshSubscription);
                    ObservationPayload::ContinuityLost(reason)
                }
                Ok(_) => {
                    self.snapshot = Some(SnapshotSource::FreshSubscription);
                    ObservationPayload::ContinuityLost(ContinuityLost::Gap)
                }
            }
        };
        if matches!(
            &payload,
            ObservationPayload::PaneUpdated(_) | ObservationPayload::PaneRemoved(_)
        ) && self
            .observations
            .as_ref()
            .is_some_and(WorkerObservations::window_layout_changed)
        {
            self.snapshot = Some(SnapshotSource::CurrentView);
        }
        self.sequence = sequence;
        Ok(ObservationReport {
            connection_generation: Arc::clone(&self.connection_generation),
            sequence,
            payload,
        })
    }
}

pub(crate) fn foreground_launch((pid, start): (u32, std::num::NonZeroU64)) -> Option<String> {
    use sha2::{Digest as _, Sha256};

    let mut digest = Sha256::new();
    // Linux start times are relative to boot, unlike the macOS process timestamp.
    #[cfg(target_os = "linux")]
    {
        static BOOT_ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let boot_id = BOOT_ID
            .get_or_init(|| {
                std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
            .as_ref()?;
        digest.update(boot_id.trim().as_bytes());
    }
    digest.update(pid.to_be_bytes());
    digest.update(start.get().to_be_bytes());
    Some(hex::encode(digest.finalize()))
}

fn continuation_binding(
    window: &azami_plugin::worker::EndedWindow,
) -> azami_client::ContinuationBinding {
    azami_client::ContinuationBinding {
        pane_id: window.pane_id.clone(),
        session_id: window.session_id.clone(),
        window_id: window.window_id.clone(),
        destination_alias: window.destination_alias.clone(),
        ..Default::default()
    }
}

fn observed_pane(
    pane: &PaneObservation,
    replaced: Vec<azami_plugin::worker::ReplacedConversation>,
    catalog: &AgentCatalog,
    continuity_only: bool,
    launch: Option<(u32, std::num::NonZeroU64)>,
    owned: Option<azami_plugin::worker::OwnedLaunch>,
    connection_generation: &str,
) -> ObservedPane {
    let mut result = ObservedPane {
        window_seatable: matches!(
            pane.kind,
            azami_plugin::worker::TargetKind::AdapterWithWindowSeating
                | azami_plugin::worker::TargetKind::AttachedSharedTerminal
        ),
        target_kind: match pane.kind {
            azami_plugin::worker::TargetKind::Adapter
            | azami_plugin::worker::TargetKind::AdapterWithWindowSeating => {
                azami_client::ObservedTargetKind::Adapter
            }
            azami_plugin::worker::TargetKind::NativeTerminal
            | azami_plugin::worker::TargetKind::AttachedSharedTerminal => {
                azami_client::ObservedTargetKind::NativeTerminal
            }
            azami_plugin::worker::TargetKind::DisconnectedSharedTerminal => {
                azami_client::ObservedTargetKind::DisconnectedSharedTerminal
            }
            azami_plugin::worker::TargetKind::IndependentLaunch => {
                azami_client::ObservedTargetKind::IndependentLaunch
            }
        }
        .into(),
        pane_id: pane.target.0.clone(),
        alternate_target_id: pane.alternate_target_id.clone(),
        window_id: pane
            .window_id
            .as_ref()
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .cloned(),
        workspace_id: pane
            .workspace_id
            .as_ref()
            .filter(|id| !id.is_empty() && id.len() <= 256)
            .cloned(),
        label: pane.label.clone(),
        ..ObservedPane::default()
    };
    if let Some(owned) = owned {
        // The old relay can still be unwinding when a new subscription takes its snapshot.
        if owned.connection_generation.as_ref() != connection_generation {
            return result;
        }
        let (provider, runtime) = match owned.provider {
            azami_plugin::worker::OwnedLaunchProvider::Codex => {
                (OwnedLaunchProvider::Codex, "codex")
            }
        };
        let launch_id = hex::encode(owned.id);
        result.session = ObservedSession {
            session_id: azami_client::OwnedSessionProvider::Codex.session_id(&launch_id),
            agent_runtime_id: Some(runtime.into()),
            owned_launch: OwnedLaunchObservation {
                launch_id,
                provider: provider.into(),
                task_delivery_supported: owned.task_delivery_supported,
                message_delivery_supported: owned.message_delivery_supported,
                ended_launch_id: owned.ended_launch_id.map(hex::encode),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into();
        return result;
    }
    result.session = pane
        .session
        .as_ref()
        .map(|session| ObservedSession {
            window_rebind_verified: session.window_rebind_verified || !replaced.is_empty(),
            replaced_conversations: replaced
                .iter()
                .map(|old| azami_client::ReplacedConversation {
                    window: continuation_binding(&old.window).into(),
                    launch_ended: old.launch_ended,
                    ..Default::default()
                })
                .collect(),
            session_id: session.id.0.clone(),
            agent_runtime_id: session
                .agent_label
                .as_deref()
                .and_then(|id| catalog.resolve(id))
                .map(|definition| definition.id.as_str().to_owned()),
            activity: session.activity.clone(),
            continuity_only,
            foreground_launch: launch.and_then(foreground_launch),
            ended_predecessor: session
                .ended_predecessor
                .as_deref()
                .map(continuation_binding)
                .into(),
            ..ObservedSession::default()
        })
        .into();
    result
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
            alternate_target_id: None,
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId(id.into()),
            window_id: None,
            workspace_id: None,
            label: Some("window".into()),
            session: Some(SessionObservation {
                ended_predecessor: None,
                window_rebind_verified: false,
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
    async fn terminal_only_source_rejects_reserved_ids_and_keeps_legacy_cli_ids() {
        let legacy = "cli:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a";
        let reserved = "native-launch:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a";
        let original = pane(legacy, "shell");
        let updated = PaneObservation {
            label: Some("updated".into()),
            ..original.clone()
        };
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([subscription(
            vec![original, pane(reserved, "shell")],
            [
                Ok(ObservationChange::PaneUpdated(pane(reserved, "shell"))),
                Ok(ObservationChange::PaneUpdated(updated)),
                Ok(ObservationChange::PaneRemoved(TargetId(reserved.into()))),
                Ok(ObservationChange::PaneRemoved(TargetId(legacy.into()))),
            ],
        )]))));
        let mut reports = ObservationReports::for_host(
            host,
            "fixture-generation".into(),
            Arc::new(AgentCatalog::bundled().unwrap()),
        );

        let (logged, mut diagnostics) = tokio::sync::mpsc::unbounded_channel();
        crate::diagnostics::with_sink(move |_, message| logged.send(message).unwrap(), async {
            let snapshot = reports.next_report().await.unwrap();
            assert_eq!(snapshot.sequence, 1);
            assert!(
                matches!(snapshot.payload, ObservationPayload::Snapshot(panes)
                    if panes.len() == 1 && panes[0].pane_id == legacy)
            );

            let update = reports.next_report().await.unwrap();
            assert_eq!(update.sequence, 2);
            assert!(
                matches!(update.payload, ObservationPayload::PaneUpdated(pane)
                    if pane.pane_id == legacy && pane.label.as_deref() == Some("updated"))
            );

            let removal = reports.next_report().await.unwrap();
            assert_eq!(removal.sequence, 3);
            assert!(
                matches!(removal.payload, ObservationPayload::PaneRemoved(id)
                    if id == legacy)
            );
        })
        .await;
        for _ in 0..3 {
            assert!(
                diagnostics
                    .try_recv()
                    .unwrap()
                    .contains("reserved target ID prefix \"native-launch:\"")
            );
        }
        assert!(diagnostics.try_recv().is_err());
    }

    #[tokio::test]
    async fn owned_observation_uses_only_the_verified_pane_and_withdraws_on_loss() {
        use azami_plugin::worker::{OwnedLaunch, OwnedLaunchProvider};

        struct VerifiedOwner(bool);
        impl ObservationUpdates for VerifiedOwner {
            fn owned_launch(&self, target: &TargetId) -> Option<OwnedLaunch> {
                (self.0 && target.0 == "verified").then_some(OwnedLaunch {
                    provider: OwnedLaunchProvider::Codex,
                    id: [0x1a; 16],
                    connection_generation: "fixture-generation".into(),
                    task_delivery_supported: false,
                    message_delivery_supported: false,
                    ended_launch_id: None,
                })
            }

            fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
                self.0 = false;
                Box::pin(ready(Ok(ObservationChange::PaneUpdated(PaneObservation {
                    session: None,
                    ..pane("verified", "codex")
                }))))
            }
        }

        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            ObservationSubscription {
                initial: ObservationSnapshot {
                    panes: vec![pane("verified", "codex"), pane("adjacent", "codex")],
                },
                updates: Box::new(VerifiedOwner(true)),
            },
        ]))));
        let mut reports = ObservationReports::for_host(
            host,
            "fixture-generation".into(),
            Arc::new(AgentCatalog::bundled().unwrap()),
        );
        let ObservationPayload::Snapshot(panes) = reports.next_report().await.unwrap().payload
        else {
            panic!("expected a snapshot");
        };
        assert_eq!(panes[0].pane_id, "adjacent");
        assert!(panes[0].session.owned_launch.as_option().is_none());
        assert_eq!(panes[0].session.session_id, "session-adjacent");
        assert_eq!(panes[1].pane_id, "verified");
        assert_eq!(
            panes[1].session.session_id,
            format!("owned:codex:{}", "1a".repeat(16)),
        );
        assert!(panes[1].session.owned_launch.as_option().is_some());
        let update = reports.next_report().await.unwrap();
        assert_eq!(update.sequence, 2);
        assert!(matches!(
            update.payload, ObservationPayload::PaneUpdated(pane)
            if pane.pane_id == "verified" && pane.session.as_option().is_none()
        ));
    }

    #[tokio::test]
    async fn reconnect_does_not_publish_a_launch_while_the_old_relay_is_still_registered() {
        use azami_plugin::worker::{OwnedLaunch, OwnedLaunchProvider};

        struct Launches {
            registered: Arc<Mutex<OwnedLaunch>>,
            changed: VecDeque<()>,
        }

        impl ObservationUpdates for Launches {
            fn owned_launch(&self, target: &TargetId) -> Option<OwnedLaunch> {
                (target.0 == "owned").then(|| self.registered.lock().unwrap().clone())
            }

            fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
                self.changed.pop_front().expect("fixture pane update");
                Box::pin(ready(Ok(ObservationChange::PaneUpdated(pane(
                    "owned", "codex",
                )))))
            }
        }

        let registered = Arc::new(Mutex::new(OwnedLaunch {
            provider: OwnedLaunchProvider::Codex,
            id: [1; 16],
            connection_generation: "old".into(),
            task_delivery_supported: false,
            message_delivery_supported: false,
            ended_launch_id: None,
        }));
        let subscribe = || ObservationSubscription {
            initial: ObservationSnapshot {
                panes: vec![pane("owned", "codex"), pane("adjacent", "codex")],
            },
            updates: Box::new(Launches {
                registered: Arc::clone(&registered),
                changed: VecDeque::from([(), ()]),
            }),
        };
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            subscribe(),
            subscribe(),
        ]))));
        let mut reports = ObservationReports::for_host(
            host,
            "old".into(),
            Arc::new(AgentCatalog::bundled().unwrap()),
        );
        let old = reports.next_report().await.unwrap();
        let ObservationPayload::Snapshot(panes) = old.payload else {
            panic!("expected snapshot")
        };
        assert_eq!(panes[1].session.owned_launch.launch_id, "01".repeat(16));

        // Reconnect without allowing the first relay to clear its entry.
        reports.restart("new".into());
        let new = reports.next_report().await.unwrap();
        assert_eq!(new.connection_generation.as_ref(), "new");
        assert_eq!(new.sequence, 1);
        let ObservationPayload::Snapshot(panes) = new.payload else {
            panic!("expected snapshot")
        };
        assert_eq!(
            registered.lock().unwrap().connection_generation.as_ref(),
            "old"
        );
        assert_eq!(panes[0].session.session_id, "session-adjacent");
        assert!(panes[1].session.as_option().is_none());
        assert!(matches!(reports.next_report().await.unwrap().payload,
            ObservationPayload::PaneUpdated(pane) if pane.session.as_option().is_none()));

        *registered.lock().unwrap() = OwnedLaunch {
            provider: OwnedLaunchProvider::Codex,
            id: [2; 16],
            connection_generation: "new".into(),
            task_delivery_supported: false,
            message_delivery_supported: false,
            ended_launch_id: None,
        };
        assert!(matches!(reports.next_report().await.unwrap().payload,
            ObservationPayload::PaneUpdated(pane) if pane.session.owned_launch.launch_id == "02".repeat(16)));
    }

    #[tokio::test]
    async fn sends_a_snapshot_after_both_deltas_of_a_window_move() {
        struct Layout(VecDeque<ObservationChange>);

        impl ObservationUpdates for Layout {
            fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
                Box::pin(ready(Ok(self
                    .0
                    .pop_front()
                    .expect("unexpected update read"))))
            }

            fn window_layout_changed(&self) -> bool {
                self.0.is_empty()
            }
        }

        let mut original = pane("original", "codex");
        original.window_id = Some("same-window".into());
        let moved = PaneObservation {
            kind: azami_plugin::worker::TargetKind::Adapter,
            target: TargetId("moved".into()),
            ..original.clone()
        };
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            ObservationSubscription {
                initial: ObservationSnapshot {
                    panes: vec![original],
                },
                updates: Box::new(Layout(VecDeque::from([
                    ObservationChange::PaneUpdated(moved),
                    ObservationChange::PaneRemoved(TargetId("original".into())),
                ]))),
            },
        ]))));
        let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
        let active = ActiveHost { host, observations };
        let (_, mut reports) = active.into_observation_reports(
            "generation".into(),
            Arc::new(AgentCatalog::bundled().unwrap()),
        );
        assert!(matches!(
            reports.next_report().await.unwrap().payload,
            ObservationPayload::Snapshot(_)
        ));
        assert!(matches!(
            reports.next_report().await.unwrap().payload,
            ObservationPayload::PaneUpdated(_)
        ));
        assert!(matches!(
            reports.next_report().await.unwrap().payload,
            ObservationPayload::PaneRemoved(_)
        ));
        let ObservationPayload::Snapshot(panes) = reports.next_report().await.unwrap().payload
        else {
            panic!("the completed layout must follow the deltas");
        };
        assert_eq!(panes.len(), 1);
        assert_eq!(panes[0].pane_id, "moved");
        assert_eq!(panes[0].window_id.as_deref(), Some("same-window"));
    }

    #[tokio::test]
    async fn reports_snapshot_updates_and_refresh_in_connection_order() {
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            subscription(
                vec![
                    pane("z", "unknown"),
                    pane("a", "claude-code"),
                    pane("native-launch:reserved", "unknown"),
                ],
                [
                    Ok(ObservationChange::PaneUpdated(pane(
                        "native-launch:reserved",
                        "unknown",
                    ))),
                    Ok(ObservationChange::PaneRemoved(TargetId(
                        "native-launch:reserved".into(),
                    ))),
                    Ok(ObservationChange::PaneUpdated(pane("a", "codex"))),
                    Ok(ObservationChange::PaneRemoved(TargetId("z".into()))),
                    Err(ContinuityLost::Gap),
                ],
            ),
            subscription(Vec::new(), []),
        ]))));
        let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
        let active = ActiveHost { host, observations };
        let catalog = Arc::new(AgentCatalog::bundled().unwrap());
        let (host, mut reports) = active.into_observation_reports("generation-1".into(), catalog);

        let (snapshot, update, removal, lost, refreshed) = tokio::spawn(async move {
            (
                reports.next_report().await.unwrap(),
                reports.next_report().await.unwrap(),
                reports.next_report().await.unwrap(),
                reports.next_report().await.unwrap(),
                reports.next_report().await.unwrap(),
            )
        })
        .await
        .unwrap();
        drop(host);
        assert_eq!(&*snapshot.connection_generation, "generation-1");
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
        assert!(
            panes[0].session.as_option().is_none(),
            "the raw Claude session must not become a seating candidate"
        );
        assert_eq!(panes[0].label.as_deref(), Some("window"));
        assert_eq!(panes[1].session.as_option().unwrap().agent_runtime_id, None);

        assert_eq!(update.sequence, 2);
        let ObservationPayload::PaneUpdated(pane) = update.payload else {
            panic!("expected an update");
        };
        assert_eq!(
            pane.session
                .as_option()
                .unwrap()
                .agent_runtime_id
                .as_deref(),
            Some("codex")
        );

        assert_eq!(removal.sequence, 3);
        assert!(matches!(removal.payload, ObservationPayload::PaneRemoved(id) if id == "z"));
        assert_eq!(lost.sequence, 4);
        assert!(matches!(
            lost.payload,
            ObservationPayload::ContinuityLost(ContinuityLost::Gap)
        ));
        assert_eq!(refreshed.sequence, 5);
        assert!(
            matches!(refreshed.payload, ObservationPayload::Snapshot(panes) if panes.is_empty())
        );
    }

    #[tokio::test]
    async fn reconnect_starts_at_one_with_a_fresh_snapshot() {
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            subscription(vec![pane("old", "claude-code")], []),
            subscription(vec![pane("fresh", "codex")], []),
        ]))));
        let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
        let active = ActiveHost { host, observations };
        let catalog = Arc::new(AgentCatalog::bundled().unwrap());
        let (_, mut reports) = active.into_observation_reports("generation-1".into(), catalog);
        assert_eq!(reports.next_report().await.unwrap().sequence, 1);

        reports.restart("generation-2".into());
        reports.require_snapshot();
        let snapshot = reports.next_report().await.unwrap();
        assert_eq!(&*snapshot.connection_generation, "generation-2");
        assert_eq!(snapshot.sequence, 1);
        assert!(matches!(
            snapshot.payload,
            ObservationPayload::Snapshot(panes) if panes[0].pane_id == "fresh",
        ));
    }

    #[tokio::test]
    async fn requested_snapshot_keeps_the_current_generation_and_sequence() {
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([subscription(
            vec![pane("pane", "claude-code")],
            [Ok(ObservationChange::PaneUpdated(pane("pane", "codex")))],
        )]))));
        let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
        let active = ActiveHost { host, observations };
        let catalog = Arc::new(AgentCatalog::bundled().unwrap());
        let (_, mut reports) = active.into_observation_reports("generation-1".into(), catalog);
        reports.next_report().await.unwrap();
        assert_eq!(reports.next_report().await.unwrap().sequence, 2);

        reports.restart("generation-1".into());
        reports.require_snapshot();
        let snapshot = reports.next_report().await.unwrap();
        assert_eq!(&*snapshot.connection_generation, "generation-1");
        assert_eq!(snapshot.sequence, 3);
        assert!(matches!(
            snapshot.payload,
            ObservationPayload::Snapshot(panes)
                if panes[0].session.agent_runtime_id.as_deref() == Some("codex"),
        ));
    }

    #[tokio::test]
    async fn same_worker_waits_over_ten_minutes_then_observes_a_late_adapter() {
        struct LateHost(Arc<Mutex<Option<ObservationSubscription>>>);
        impl WorkerHost for LateHost {
            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                Box::pin(ready(self.0.lock().unwrap().take().ok_or(HostUnavailable)))
            }
            fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                panic!("observation must not submit input")
            }
        }
        let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
        let available = Arc::new(Mutex::new(None));
        let mut reports = ObservationReports::for_host(
            Box::new(LateHost(Arc::clone(&available))),
            "same-generation".into(),
            Arc::new(AgentCatalog::bundled().unwrap()),
        );
        let pid = std::process::id();
        let mut elapsed = Duration::ZERO;
        // Inject the clock at the production loop's sleep boundary: no wall-clock
        // ten-minute wait and no reconstructed Worker or connection generation.
        let report = reports
            .next_report_with_retry(timing, async |delay| {
                elapsed += delay;
                assert_eq!(std::process::id(), pid);
                if elapsed > Duration::from_secs(600) {
                    *available.lock().unwrap() =
                        Some(subscription(vec![pane("late", "codex")], []));
                }
            })
            .await
            .unwrap();
        assert!(elapsed > Duration::from_secs(600));
        assert_eq!(report.sequence, 1);
        assert!(
            matches!(report.payload, ObservationPayload::Snapshot(panes) if panes[0].pane_id == "late")
        );
    }

    #[tokio::test]
    async fn subscription_retry_caps_its_delay_and_resets_after_recovery() {
        struct LateHost(Arc<Mutex<Option<ObservationSubscription>>>);

        impl WorkerHost for LateHost {
            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                Box::pin(ready(self.0.lock().unwrap().take().ok_or(HostUnavailable)))
            }

            fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                panic!("observation reporting must never send input")
            }
        }

        let timing = WorkerTiming {
            reconnect_initial_delay: Duration::from_millis(100),
            reconnect_max_delay: Duration::from_millis(250),
            ..azami_config::WorkerDeployment::default().resolve().unwrap()
        };
        let available = Arc::new(Mutex::new(None));
        let host = Box::new(LateHost(Arc::clone(&available)));
        let catalog = Arc::new(AgentCatalog::bundled().unwrap());
        let mut reports = ObservationReports::for_host(host, "generation-1".into(), catalog);

        // Advance a test clock whenever the production loop would wait.
        let mut elapsed = Duration::ZERO;
        let mut attempts = Vec::new();
        let mut advance = async |delay| {
            elapsed += delay;
            attempts.push(elapsed.as_millis());
            match attempts.len() {
                1..=3 => {}
                4 => {
                    *available.lock().unwrap() = Some(subscription(
                        vec![pane("late", "codex")],
                        [Err(ContinuityLost::Disconnected)],
                    ));
                }
                5 => {
                    *available.lock().unwrap() =
                        Some(subscription(vec![pane("restored", "codex")], []));
                }
                _ => panic!("unexpected retry after the host became available"),
            }
        };

        let first = reports
            .next_report_with_retry(timing, &mut advance)
            .await
            .unwrap();
        assert_eq!(first.sequence, 1);
        assert!(matches!(
            first.payload,
            ObservationPayload::Snapshot(panes) if panes[0].pane_id == "late",
        ));
        let lost = reports
            .next_report_with_retry(timing, &mut advance)
            .await
            .unwrap();
        assert_eq!(lost.sequence, 2);
        assert!(matches!(
            lost.payload,
            ObservationPayload::ContinuityLost(ContinuityLost::Disconnected),
        ));
        let restored = reports
            .next_report_with_retry(timing, advance)
            .await
            .unwrap();
        assert_eq!(restored.sequence, 3);
        assert!(matches!(
            restored.payload,
            ObservationPayload::Snapshot(panes) if panes[0].pane_id == "restored",
        ));
        assert_eq!(attempts, [100, 300, 550, 800, 900]);
    }

    #[tokio::test]
    async fn continuity_gap_backs_off_before_subscribing_again() {
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([
            subscription(vec![pane("first", "codex")], [Err(ContinuityLost::Gap)]),
            subscription(vec![pane("fresh", "codex")], []),
        ]))));
        let catalog = Arc::new(AgentCatalog::bundled().unwrap());
        let mut reports = ObservationReports::for_host(host, "generation-1".into(), catalog);
        let timing = azami_config::WorkerDeployment::default().resolve().unwrap();
        let mut delays = Vec::new();
        let mut record_wait = async |delay| delays.push(delay);

        assert_eq!(
            reports
                .next_report_with_retry(timing, &mut record_wait)
                .await
                .unwrap()
                .sequence,
            1
        );
        let loss = reports
            .next_report_with_retry(timing, &mut record_wait)
            .await
            .unwrap();
        assert_eq!(loss.sequence, 2);
        assert!(matches!(
            loss.payload,
            ObservationPayload::ContinuityLost(ContinuityLost::Gap)
        ));
        let restored = reports
            .next_report_with_retry(timing, record_wait)
            .await
            .unwrap();
        assert_eq!(restored.sequence, 3);
        assert!(
            matches!(restored.payload, ObservationPayload::Snapshot(panes) if panes[0].pane_id == "fresh")
        );
        assert_eq!(delays, [timing.reconnect_initial_delay]);
    }

    #[tokio::test]
    async fn failed_refresh_does_not_consume_an_observation_sequence() {
        let host = Box::new(FixtureHost(Mutex::new(VecDeque::from([subscription(
            Vec::new(),
            [Err(ContinuityLost::Disconnected)],
        )]))));
        let observations = WorkerObservations::subscribe(host.as_ref()).await.unwrap();
        let active = ActiveHost { host, observations };
        let catalog = Arc::new(AgentCatalog::bundled().unwrap());
        let (_, mut reports) = active.into_observation_reports("generation-1".into(), catalog);
        assert_eq!(reports.next_report().await.unwrap().sequence, 1);
        let lost = reports.next_report().await.unwrap();
        assert_eq!(lost.sequence, 2);
        assert!(matches!(
            lost.payload,
            ObservationPayload::ContinuityLost(ContinuityLost::Disconnected),
        ));
        assert!(matches!(
            reports.next_report().await,
            Err(ContinuityLost::Disconnected),
        ));
        assert_eq!(reports.sequence, 2);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn both_addresses_of_one_claude_conversation_match() {
        let native = "claude:tty:42:100:same";
        let adapter = r#"["host:claude","claude","same"]"#;
        assert!(super::same_claude_conversation(native, adapter));
        assert!(super::same_claude_conversation(adapter, native));
        for other in [
            "claude:tty:42:100:other",
            r#"["host:codex","codex","same"]"#,
            "same",
        ] {
            assert!(!super::same_claude_conversation(native, other), "{other}");
        }
    }
}
