//! Shared Formation use cases for authenticated server entry points.

mod authorization;
mod member_status;
mod team_directory;
pub use team_directory::{
    TeamDirectory, TeamDirectoryEntry, authorize_team_directory, member_team_directory_owner,
};
mod run_commands;
mod run_reads;
pub use member_status::{
    MemberOverview, MemberStatus, OpenTaskStatus, StatusCancellation, StatusReport,
};

pub use authorization::{RunAuthorizationError, RunIntent, RunPrincipal, StartAuthority};
pub use run_commands::{
    DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence, RunCommand, RunCommandError,
};
pub use run_reads::{
    DeliveryAbandonmentNotice, DeliveryAbandonmentSource, DeliveryDeferralNotice,
    DeliveryPendingNotice, DeliveryReadReceipt, InboxEntry, InboxKind, InboxPage, ReadRunError,
    RunStatus, TaskCancellation, TaskReportEntry, TaskReportPage, WaitReportItemError,
};

use std::sync::Arc;

use azami_formation::{
    ReplayError, Run, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
};
use azami_storage::{
    LedgerCommandResult, LedgerError, SeatingAdmission, SeatingCommitCheck, Storage,
};
use thiserror::Error;

/// Failure to reconstruct the committed state of a Run.
#[derive(Debug, Error)]
pub enum LoadRunError {
    #[error(transparent)]
    Authorization(#[from] RunAuthorizationError),
    #[error(transparent)]
    Ledger(#[from] LedgerError),
    #[error("Could not replay the Run history: {0}")]
    InvalidHistory(#[from] ReplayError),
}

/// Run lifecycle operations backed by the deployment's ledger.
pub struct RunLifecycle {
    storage: Arc<Storage>,
    formation_notice: Option<Arc<azami_storage::FormationNotice>>,
}

pub use azami_storage::SeatingCommand;

/// A current Worker observation and its opaque binding revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionObservation {
    pub binding: SeatBinding,
    pub revision: String,
}

/// Reads a usable session binding for one authorized Node and pane.
///
/// The adapter supplies only observations that are current in its Worker
/// projection. The result can be compared to a confirmed observation when
/// the seating command rechecks the binding.
pub fn observe_session(
    node_id: &str,
    pane_id: &str,
    current_observation: impl FnOnce(&str, &str) -> Option<SessionObservation>,
) -> Option<SessionObservation> {
    current_observation(node_id, pane_id).filter(|observation| {
        observation.binding.node_id == node_id
            && observation.binding.pane_id == pane_id
            && !observation.binding.session_id.is_empty()
            && !observation.revision.is_empty()
    })
}

/// Start facts and the initial seats to commit with the new Run.
#[derive(Clone)]
pub struct InitialSeating {
    pub start: RunStart,
    pub operator_id: String,
    pub communication_tag: Option<String>,
    pub source_run: Option<RunId>,
    pub seats: Vec<SeatingChange>,
}

impl RunLifecycle {
    #[must_use]
    pub fn new(storage: Arc<Storage>) -> Self {
        Self {
            storage,
            formation_notice: None,
        }
    }

    /// Configure a renderer for this request's committed seating snapshot.
    #[must_use]
    pub fn with_formation_notice(&self, render: Arc<azami_storage::FormationNotice>) -> Self {
        Self {
            storage: Arc::clone(&self.storage),
            formation_notice: Some(render),
        }
    }

    /// Read the coordinator's notice for an already authorized seating result.
    pub async fn coordinator_formation_notice_status(
        &self,
        command: &str,
        committed: &Run,
    ) -> String {
        let Some(member) = committed.occupant(&committed.start_facts().definition.coordinator)
        else {
            return "not_registered".into();
        };
        self.storage.formation_notice_status(command, member).await
    }

    /// Commit the named initial seating from an enrolled Worker.
    ///
    /// Confirmation returns the observation guard and whether the current
    /// coordinator's Worker can accept the requested guide.
    ///
    /// # Errors
    /// Returns a ledger error for invalid authority, stale seats, or an unsuccessful commit.
    pub async fn start_enrolled<G: Send + 'static>(
        &self,
        command: &SeatingCommand<'_>,
        initial: InitialSeating,
        name: azami_formation::TeamName,
        credential: (&str, &[u8; 32]),
        confirm: impl Future<
            Output = Result<(G, bool, Option<azami_storage::ObservedCreateSource>), LedgerError>,
        > + Send,
        confirm_commit: Option<SeatingCommitCheck<'_>>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        let header = RunTransition::StartWithSeating {
            name: Some(name),
            start: Box::new(initial.start),
            operator_id: initial.operator_id,
            communication_tag: initial.communication_tag,
            source_run: initial.source_run,
            seats: initial.seats.len(),
        };
        let entries = azami_storage::seating_entries(
            command,
            header,
            initial.seats.into_iter().map(RunTransition::ChangeSeat),
        );
        self.storage
            .append_enrolled_create(
                &entries,
                command.actor,
                credential.0,
                credential.1,
                confirm,
                (self.formation_notice.as_deref(), confirm_commit),
            )
            .await
    }

    /// Return an active durable enrollment bound to the current origin.
    ///
    /// # Errors
    /// Returns a registry read error.
    pub async fn enrolled_node(
        &self,
        origin: &str,
        digest: &[u8; 32],
    ) -> Result<Option<String>, azami_storage::WorkerRegistryError> {
        self.storage.authenticate_worker(origin, digest).await
    }

    /// Filter observed targets by durable enrollment and active Team occupancy.
    ///
    /// # Errors
    /// Returns a credential or ledger error.
    pub async fn enrolled_vacancies(
        &self,
        node: &str,
        credential: (&str, &[u8; 32]),
        candidates: &[(String, String)],
        observation: Option<&azami_storage::ObservedCreateSource>,
    ) -> Result<std::collections::HashSet<(String, String)>, LedgerError> {
        self.storage
            .enrolled_vacancies(node, credential.0, credential.1, candidates, observation)
            .await
    }

    /// Return the committed projection for an exact, authorized create.
    ///
    /// # Errors
    /// Returns a ledger error when the scope, intent, or read fails.
    pub async fn read_enrolled_create(
        &self,
        run: &RunId,
        command: &str,
        source: &azami_formation::EnrolledCreate,
        credential: (&str, &[u8; 32]),
    ) -> Result<Option<Run>, LedgerError> {
        self.storage
            .read_enrolled_create(run, command, source, credential)
            .await
    }

    /// Creates a Run and its initial seats as one command.
    ///
    /// The server supplies authenticated identity and verifies affected Worker
    /// bindings against their expected observations using the callback. A matching replay skips live observations.
    ///
    /// # Errors
    ///
    /// Returns the ledger error if the command cannot be committed.
    pub async fn start_with_seating(
        &self,
        command: &SeatingCommand<'_>,
        initial: InitialSeating,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.start_with_optional_name(
            command,
            initial,
            None,
            None,
            SeatingAdmission::new(binding_is_current),
        )
        .await
    }

    /// Creates a named Team and its initial seats in one ledger command.
    ///
    /// # Errors
    /// Returns an error when the command, seats, or name reservation cannot commit.
    pub async fn start_named_with_seating(
        &self,
        command: &SeatingCommand<'_>,
        initial: InitialSeating,
        name: azami_formation::TeamName,
        placement_event: Option<&str>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.start_named_with_admission(
            command,
            initial,
            name,
            placement_event,
            SeatingAdmission::new(binding_is_current),
        )
        .await
    }

    /// Starts a named Team with final commit authorization for owned targets.
    ///
    /// # Errors
    /// Rejects incompatible, stale or unauthorized initial seating.
    pub async fn start_named_with_admission(
        &self,
        command: &SeatingCommand<'_>,
        initial: InitialSeating,
        name: azami_formation::TeamName,
        placement_event: Option<&str>,
        admission: SeatingAdmission<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.start_with_optional_name(command, initial, Some(name), placement_event, admission)
            .await
    }

    async fn start_with_optional_name(
        &self,
        command: &SeatingCommand<'_>,
        initial: InitialSeating,
        name: Option<azami_formation::TeamName>,
        placement_event: Option<&str>,
        admission: SeatingAdmission<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        let header = RunTransition::StartWithSeating {
            name,
            start: Box::new(initial.start),
            operator_id: initial.operator_id,
            communication_tag: initial.communication_tag,
            source_run: initial.source_run,
            seats: initial.seats.len(),
        };
        self.commit_seating(
            command,
            header,
            initial
                .seats
                .into_iter()
                .map(RunTransition::ChangeSeat)
                .collect(),
            (None, None, placement_event),
            admission,
        )
        .await
    }

    /// Load the active Team addressed by the owning Operator.
    ///
    /// # Errors
    /// Rejects access to names outside the authenticated Operator's scope.
    pub async fn load_operator_named_team(
        &self,
        principal: &RunPrincipal,
        name: &azami_formation::TeamName,
    ) -> Result<Option<(Run, Vec<azami_storage::LedgerEvent>)>, LoadRunError> {
        let RunPrincipal::Operator { operator_id } = principal else {
            return Err(RunAuthorizationError::Denied.into());
        };
        let events = self
            .storage
            .read_operator_team_by_name(operator_id, name)
            .await?;
        if events.is_empty() {
            return Ok(None);
        }
        let history: Vec<_> = events.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&history)?;
        Ok((!run.is_ended()
            && run.operator_id() == Some(operator_id.as_str())
            && run.name() == Some(name))
        .then_some((run, events)))
    }

    /// Resolve a short Task selector in an already authorized Team.
    ///
    /// # Errors
    /// Returns a reference ambiguity or Ledger read failure.
    pub async fn resolve_task_reference(
        &self,
        run: &RunId,
        task: String,
    ) -> Result<String, LedgerError> {
        self.storage.resolve_task_reference(run, task).await
    }

    /// Rename using the original authenticated Team and placement.
    ///
    /// # Errors
    /// Rejects authority changes, invalid intent, and occupied names.
    pub async fn rename_team(
        &self,
        principal: &RunPrincipal,
        run: &RunId,
        command_id: &str,
        occurred_at: i64,
        name: &azami_formation::TeamName,
        confirm_live: impl Fn() -> Result<(), LedgerError> + Send,
    ) -> Result<azami_formation::TeamName, LedgerError> {
        self.rename_team_with_entry(
            principal,
            &RunCommand {
                run,
                command_id,
                occurred_at,
            },
            name,
            confirm_live,
            None,
        )
        .await
    }

    /// Rename with an optional prepared placement and its writer admission.
    ///
    /// # Errors
    /// Rejects stale seats, invalid intent, and occupied names.
    pub async fn rename_team_with_entry(
        &self,
        principal: &RunPrincipal,
        command: &RunCommand<'_>,
        name: &azami_formation::TeamName,
        confirm_live: impl Fn() -> Result<(), LedgerError> + Send,
        prepared: Option<(&str, azami_storage::MemberWriteAdmission<'_>)>,
    ) -> Result<azami_formation::TeamName, LedgerError> {
        let RunCommand {
            run,
            command_id,
            occurred_at,
        } = *command;
        principal
            .check_run_scope(run)
            .map_err(|_| LedgerError::RunActorRequired)?;
        let (actor, binding) = match principal {
            RunPrincipal::Operator { operator_id } => (
                SeatingActor::Operator {
                    operator_id: operator_id.clone(),
                },
                None,
            ),
            RunPrincipal::Member {
                member,
                role,
                binding,
                ..
            } => (
                SeatingActor::Member {
                    member: member.clone(),
                    role: role.clone(),
                    session_id: binding.session_id.clone(),
                },
                Some(binding),
            ),
            RunPrincipal::Worker => return Err(LedgerError::RunActorRequired),
        };
        let (prepared_event, admission) = prepared.unzip();
        let event_id = if let Some(prepared_event) = prepared_event {
            Some(prepared_event.to_owned())
        } else if let Some(placement) = principal.placement_event() {
            Some(placement.to_owned())
        } else if let Some(binding) = binding {
            confirm_live()?;
            Some(
                self.storage
                    .team_rename_placement(run, &actor, binding)
                    .await?,
            )
        } else {
            None
        };
        self.storage
            .rename_team_with_admission(
                azami_storage::TeamRename {
                    run,
                    command_id,
                    occurred_at,
                    name,
                    actor: &actor,
                    member: binding.zip(event_id.as_deref()),
                },
                confirm_live,
                admission,
            )
            .await
    }

    /// Applies a confirmed seating plan against its Run revision.
    ///
    /// # Errors
    ///
    /// Returns the ledger error if the command cannot be committed, including
    /// a stale revision or an ineligible observed binding.
    pub async fn apply_seating_plan(
        &self,
        command: &SeatingCommand<'_>,
        expected_revision: &[usize],
        changes: &[SeatingChange],
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.apply_seating_plan_with_intent(
            command,
            expected_revision,
            changes,
            (None, None),
            SeatingAdmission::new(binding_is_current),
        )
        .await
    }

    async fn apply_seating_plan_with_intent(
        &self,
        command: &SeatingCommand<'_>,
        expected_revision: &[usize],
        changes: &[SeatingChange],
        (intent_digest, placement_event): (Option<[u8; 32]>, Option<&str>),
        admission: SeatingAdmission<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        let mut transitions = Vec::new();
        for mut change in changes.iter().cloned() {
            let handovers = match &mut change {
                SeatingChange::Transfer {
                    successor, tasks, ..
                } => {
                    let mut tasks = std::mem::take(tasks);
                    tasks.sort_by(|left, right| left.0.cmp(&right.0));
                    let by = match command.actor {
                        SeatingActor::Operator { .. } | SeatingActor::EnrolledWorker { .. } => None,
                        SeatingActor::Member { member, .. } => Some(member.clone()),
                    };
                    tasks
                        .into_iter()
                        .map(|task| RunTransition::SeatingHandover {
                            task,
                            successor: successor.clone(),
                            by: by.clone(),
                        })
                        .collect()
                }
                _ => Vec::new(),
            };
            transitions.push(RunTransition::ChangeSeat(change));
            transitions.extend(handovers);
        }

        let header = RunTransition::SeatingPlanApplied {
            entries: transitions.len(),
        };
        self.commit_seating(
            command,
            header,
            transitions,
            (Some(expected_revision), intent_digest, placement_event),
            admission,
        )
        .await
    }

    async fn commit_seating(
        &self,
        command: &SeatingCommand<'_>,
        header: RunTransition,
        changes: Vec<RunTransition>,
        (expected_revision, intent_digest, placement_event): (
            Option<&[usize]>,
            Option<[u8; 32]>,
            Option<&str>,
        ),
        admission: SeatingAdmission<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        let mut entries = azami_storage::seating_entries(command, header, changes);
        entries[0].actor.expected_placement_event = placement_event.map(str::to_owned);
        self.storage
            .append_seating_with_notice(
                &entries,
                command.actor,
                expected_revision,
                intent_digest,
                admission,
                self.formation_notice.as_deref(),
            )
            .await
    }

    /// Loads a Run only for a caller allowed to perform the requested operation.
    ///
    /// Command handlers still commit through the lifecycle, which revalidates
    /// seating against the pre-command ledger state.
    ///
    /// # Errors
    /// Returns an authorization or ledger read error.
    pub async fn load_authorized_run(
        &self,
        principal: &RunPrincipal,
        run: &RunId,
        intent: RunIntent<'_>,
    ) -> Result<Option<Run>, LoadRunError> {
        principal.check_run_scope(run)?;
        let current = self.load_run(run).await?;
        if let Some(current) = &current {
            principal.authorize(current, intent)?;
        }
        Ok(current)
    }

    /// Read the current seating projection using the committed history snapshot.
    ///
    /// # Errors
    /// Returns a ledger error or a seating authorization failure.
    pub async fn read_picker_seating<T: Send>(
        &self,
        principal: &RunPrincipal,
        run: &RunId,
        view: impl FnOnce(&Run) -> T + Send,
    ) -> Result<Option<T>, LoadRunError> {
        principal.check_run_scope(run)?;
        self.storage
            .with_run_history(run, |current, _| {
                principal.authorize(current, RunIntent::Seat)?;
                Ok(view(current))
            })
            .await?
            .transpose()
    }

    /// Reconstructs a Run from its committed Events.
    ///
    /// Server entry points use [Self::load_authorized_run] for caller access.
    /// An absent history returns `None`.
    ///
    /// # Errors
    ///
    /// Returns an error if the ledger cannot be read or its history cannot
    /// be replayed.
    pub async fn load_run(&self, run: &RunId) -> Result<Option<Run>, LoadRunError> {
        Ok(self.load_run_snapshot(run).await?.map(|(run, _)| run))
    }

    /// Replays a Run and captures the final sequence of that exact history.
    /// Use the sequence only for an equality check at the storage boundary.
    ///
    /// # Errors
    /// Returns an error if the events cannot be loaded or replayed.
    pub async fn load_run_snapshot(&self, run: &RunId) -> Result<Option<(Run, i64)>, LoadRunError> {
        let history = self.storage.read_run_events(run).await?;
        let Some(sequence) = history.last().map(|event| event.sequence) else {
            return Ok(None);
        };
        let events: Vec<_> = history
            .into_iter()
            .map(|stored| stored.entry.event)
            .collect();
        Ok(Some((Run::replay(&events)?, sequence)))
    }
}

impl RunLifecycle {
    /// Discover active occupants for an authenticated Worker binding.
    /// The server confirms its observation inside the consistent storage read.
    ///
    /// # Errors
    /// Returns a storage, credential or binding failure without partial results.
    pub async fn discover_member_seats(
        &self,
        binding: &SeatBinding,
        origin: &str,
        worker_digest: &[u8; 32],
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Vec<azami_storage::ActiveMemberSeat>, LedgerError> {
        self.storage
            .discover_member_seats(binding, origin, worker_digest, confirm)
            .await
    }
}
