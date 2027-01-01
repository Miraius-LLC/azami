use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, hash_map::Entry},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use azami_formation::{
    DeliveryBindEvidence, DeliveryDeferralReason, DeliveryId, DeliveryInputAdmission,
    DeliveryInputBinding, DeliveryNonSubmissionReport, DeliveryRoute, MemberId, ReplayError,
    RoleId, Run, RunEvent, RunId, RunTransition, SeatBinding, SeatingActor, SeatingChange,
    SeatingPlanError, Task, TaskId, TeamName, TransitionError,
};
use sqlx::{
    FromRow, PgConnection, Postgres, Row, Sqlite, SqliteConnection, SqliteExecutor, Transaction,
};
use sqlx::{postgres::PgRow, sqlite::SqliteRow};

use crate::writer_diagnostics::WriterHold;
use crate::{Backend, Pool, Storage};

macro_rules! ledger_write {
    ($storage:expr) => {
        $storage.begin_named_ledger_write($crate::writer_diagnostics::writer_entry!())
    };
    ($storage:expr, $map_error:expr) => {
        $storage.begin_ledger_write_with($crate::writer_diagnostics::writer_entry!(), $map_error)
    };
}
pub(crate) use ledger_write;

pub(super) mod event_registry;
pub mod managed_restart;
pub(super) mod member_entry;
mod message_notices;
pub(crate) use message_notices::NoticeHistory;
pub mod messages;
mod task_references;
use member_entry::{MemberWriteAdmission, MemberWriteOutcome, admit_member_write_in_transaction};
mod cancellation;
mod command_delivery;
// Frozen persistence codecs own the serialized vocabulary independently of domain names.
mod event_encoding;
pub use cancellation::CancellationOffer;
pub mod continuation;
mod enrolled_seats;
pub use enrolled_seats::ObservedSeat;
pub(super) mod rebind;
pub mod reconnect;
use enrolled_seats::occupied_panes;
pub use message_notices::MessageNoticeOffer;
mod input_expiry;
mod recovery;
pub use input_expiry::{DeliveryInputExpiry, InputExpiryOutcome};
mod report_content;
pub use recovery::DeliveryRecoveryCandidate;
pub(crate) mod seating;
pub(super) mod team_names;
mod v1;
pub(crate) mod write_secrets;
pub(crate) mod writer_history;
use writer_history::HistoryEvents;

use command_delivery::task_delivery;
use event_encoding::{
    ADMIN_RECOVERY_REBIND_VERSION, CODEX_THREAD_DEFERRAL_VERSION, CONTINUATION_REBIND_VERSION,
    CROSS_PANE_NOTICE_VERSION, DETAILED_DEFERRAL_VERSION, ENROLLED_CREATE_VERSION,
    FENCED_OFFER_VERSION, NATIVE_BIND_VERSION, NOTICE_EXPIRY_VERSION, OWNED_BIND_VERSION,
    OWNED_DELIVERY_VERSION, PAYLOAD_SIZE_DEFERRAL_VERSION, SCHEMA_VERSION,
    SERVER_INPUT_ABANDONMENT_VERSION, UNADMITTED_REBIND_VERSION, event_envelope_version,
    transition_fields, transition_schema_version,
};
use event_registry::{GatedEventKind, is_gated};
use report_content::ReportContent;
use seating::{
    SeatingAdmission, SeatingCommitCheck, SeatingPreconditions, in_formation_order,
    is_seating_event, same_seating_actor, validate_seating, validate_seating_envelopes,
};

/// A current occupant of an active Run, without credential or session material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveMemberSeat {
    pub run: RunId,
    pub team_name: Option<azami_formation::TeamName>,
    pub member: MemberId,
    pub role: RoleId,
}

/// A connection borrowed from a ledger transaction. Helpers must execute on
/// this connection without borrowing a pool or opening another transaction.
pub(crate) enum LedgerConnection<'a> {
    Sqlite(&'a mut SqliteConnection),
    Postgres(&'a mut PgConnection),
}

enum DatabaseTransaction {
    Sqlite(Transaction<'static, Sqlite>),
    Postgres(Transaction<'static, Postgres>),
}

struct LedgerTransaction {
    database: DatabaseTransaction,
    writer: Option<WriterHold>,
    writer_history: Option<writer_history::WriterHistory>,
    committed_histories: writer_history::WriterHistories,
    replay_slot: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
    postgres_writer: Option<tokio::sync::OwnedMutexGuard<()>>,
}

impl LedgerTransaction {
    fn connection(&mut self) -> LedgerConnection<'_> {
        match &mut self.database {
            DatabaseTransaction::Sqlite(transaction) => LedgerConnection::Sqlite(transaction),
            DatabaseTransaction::Postgres(transaction) => LedgerConnection::Postgres(transaction),
        }
    }

    async fn complete(self, commit: bool) -> Result<(), LedgerError> {
        self.complete_with_database_error(commit)
            .await
            .map_err(|_| LedgerError::Write)
    }

    async fn complete_with_database_error(self, commit: bool) -> Result<(), sqlx::Error> {
        let Self {
            database,
            writer,
            writer_history,
            committed_histories: _,
            replay_slot: _replay_slot,
            postgres_writer: _postgres_writer,
        } = self;
        let finish = async move {
            match (database, commit) {
                (DatabaseTransaction::Sqlite(transaction), true) => transaction.commit().await,
                (DatabaseTransaction::Sqlite(transaction), false) => transaction.rollback().await,
                (DatabaseTransaction::Postgres(transaction), true) => transaction.commit().await,
                (DatabaseTransaction::Postgres(transaction), false) => transaction.rollback().await,
            }
        };
        match writer {
            Some(writer) => writer.complete(commit, finish).await,
            None => finish.await,
        }?;
        if commit && let Some(history) = writer_history {
            history.publish();
        }
        Ok(())
    }

    async fn finish<T>(self, outcome: Result<T, LedgerError>) -> Result<T, LedgerError> {
        self.complete(outcome.is_ok()).await?;
        outcome
    }
}

/// A read snapshot that does not acquire the ledger writer lock.
pub(crate) struct LedgerReadTx(LedgerTransaction);

impl LedgerReadTx {
    pub(crate) async fn database_time_ms(&mut self) -> Result<i64, LedgerError> {
        transaction_time_ms(&mut self.0).await
    }

    pub(crate) fn connection(&mut self) -> LedgerConnection<'_> {
        self.0.connection()
    }

    pub(crate) async fn finish<T>(self, outcome: Result<T, LedgerError>) -> Result<T, LedgerError> {
        self.0.finish(outcome).await
    }
}

/// An open transaction that owns the ledger writer lock.
pub(crate) struct LedgerWriteTx(LedgerTransaction);

#[derive(Clone, Copy)]
enum WriterAcquisitionFailure {
    RollingBack,
    Finished,
}

impl LedgerWriteTx {
    pub(crate) fn connection(&mut self) -> LedgerConnection<'_> {
        self.0.connection()
    }

    /// Report a success only after commit, or wait for rollback on rejection.
    pub(crate) async fn finish<T>(self, outcome: Result<T, LedgerError>) -> Result<T, LedgerError> {
        self.0.finish(outcome).await
    }

    pub(crate) async fn commit_confirmed(self) -> Result<(), LedgerError> {
        self.0
            .complete(true)
            .await
            .map_err(|_| LedgerError::CommitUnknown)
    }
}

impl Storage {
    pub(crate) async fn begin_ledger_read(&self) -> Result<LedgerReadTx, LedgerError> {
        self.begin_ledger_read_with_slot(None).await
    }

    async fn begin_ledger_history_read(&self) -> Result<LedgerReadTx, LedgerError> {
        // A snapshot can need replay even when a committed prefix is cached.
        // Reserve its slot before borrowing a connection from the shared pool.
        let slot = self.writer_histories.acquire_replay_slot().await?;
        self.begin_ledger_read_with_slot(Some(slot)).await
    }

    async fn begin_ledger_read_with_slot(
        &self,
        replay_slot: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
    ) -> Result<LedgerReadTx, LedgerError> {
        #[cfg(feature = "test-fixtures")]
        self.ledger_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let database = match &self.pool {
            Pool::Sqlite(pool) => {
                DatabaseTransaction::Sqlite(pool.begin().await.map_err(|_| LedgerError::Read)?)
            }
            Pool::Postgres(pool) => DatabaseTransaction::Postgres(
                pool.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
                    .await
                    .map_err(|_| LedgerError::Read)?,
            ),
        };
        Ok(LedgerReadTx(LedgerTransaction {
            database,
            writer: None,
            writer_history: None,
            committed_histories: self.writer_histories.clone(),
            replay_slot,
            postgres_writer: None,
        }))
    }

    #[cfg(test)]
    pub(crate) async fn begin_ledger_write(&self) -> Result<LedgerWriteTx, LedgerError> {
        self.begin_named_ledger_write("test_fixture").await
    }

    pub(crate) async fn begin_named_ledger_write(
        &self,
        entry: &'static str,
    ) -> Result<LedgerWriteTx, LedgerError> {
        self.begin_ledger_write_with(entry, |_, _| LedgerError::Write)
            .await
    }

    async fn begin_ledger_write_with(
        &self,
        entry: &'static str,
        mut acquire_error: impl FnMut(&sqlx::Error, WriterAcquisitionFailure) -> LedgerError + Send,
    ) -> Result<LedgerWriteTx, LedgerError> {
        let (database, writer, postgres_writer) = match &self.pool {
            Pool::Sqlite(pool) => {
                // As with Pool::begin_with, the transaction owns the checked-out connection.
                // Check it out before timing BEGIN IMMEDIATE so pool wait is excluded.
                let connection = pool
                    .acquire()
                    .await
                    .map_err(|error| acquire_error(&error, WriterAcquisitionFailure::Finished))?;
                let (transaction, writer) = self
                    .writer_diagnostics
                    .acquire(
                        entry,
                        Transaction::begin(
                            connection,
                            Some(sqlx::SqlStr::from_static("BEGIN IMMEDIATE")),
                        ),
                    )
                    .await
                    .map_err(|error| acquire_error(&error, WriterAcquisitionFailure::Finished))?;
                (DatabaseTransaction::Sqlite(transaction), writer, None)
            }
            Pool::Postgres(pool) => {
                let acquire = self.writer_diagnostics.acquire(entry, async {
                    // Queue before checkout and include that wait in diagnostics.
                    // The database lock also coordinates separate Storage instances.
                    let postgres_writer = Arc::clone(&self.postgres_writer_gate).lock_owned().await;
                    let mut transaction = pool
                        .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                        .await
                        .map_err(|error| (error, None))?;
                    match crate::postgres::lock_ledger_writer(&mut transaction).await {
                        Ok(()) => Ok((transaction, postgres_writer)),
                        Err(error) => Err((error, Some((transaction, postgres_writer)))),
                    }
                });
                // Keep PostgreSQL acquisition state off callers' stacks for both backends.
                let ((transaction, postgres_writer), writer) = match Box::pin(acquire).await {
                    Ok(acquired) => acquired,
                    Err((error, failed)) => {
                        if let Some((transaction, _postgres_writer)) = failed {
                            acquire_error(&error, WriterAcquisitionFailure::RollingBack);
                            transaction
                                .rollback()
                                .await
                                .map_err(|_| LedgerError::Write)?;
                        }
                        return Err(acquire_error(&error, WriterAcquisitionFailure::Finished));
                    }
                };
                (
                    DatabaseTransaction::Postgres(transaction),
                    writer,
                    Some(postgres_writer),
                )
            }
        };
        Ok(LedgerWriteTx(LedgerTransaction {
            database,
            writer: Some(writer),
            committed_histories: self.writer_histories.clone(),
            replay_slot: None,
            postgres_writer,
            writer_history: Some(writer_history::WriterHistory::new(
                self.writer_histories.clone(),
            )),
        }))
    }
}

/// Read the database wall clock after obtaining the writer lock.
pub(crate) async fn database_time_ms(tx: &mut LedgerWriteTx) -> Result<i64, LedgerError> {
    transaction_time_ms(&mut tx.0).await
}

pub(super) const SQLITE_DATABASE_TIME: &str = "SELECT CAST(unixepoch('subsec') * 1000 AS INTEGER)";
pub(super) const POSTGRES_DATABASE_TIME: &str =
    "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint";

async fn transaction_time_ms(tx: &mut LedgerTransaction) -> Result<i64, LedgerError> {
    match &mut tx.database {
        DatabaseTransaction::Sqlite(transaction) => {
            event_registry::database_time(transaction).await
        }
        DatabaseTransaction::Postgres(transaction) => sqlx::query_scalar(POSTGRES_DATABASE_TIME)
            .fetch_one(&mut **transaction)
            .await
            .map_err(|_| LedgerError::Read),
    }
}

/// Reject a codec version that the reader registry has not activated.
pub(crate) async fn require_active(
    tx: &mut LedgerWriteTx,
    kind: &str,
    version: i64,
) -> Result<(), LedgerError> {
    if let DatabaseTransaction::Sqlite(transaction) = &mut tx.0.database {
        return event_registry::require_active(transaction, kind, version).await;
    }
    if !ledger_event_is_active(tx.connection(), kind, version).await? {
        return Err(LedgerError::EventKindUnavailable);
    }
    Ok(())
}

async fn ledger_event_is_active(
    connection: LedgerConnection<'_>,
    kind: &str,
    version: i64,
) -> Result<bool, LedgerError> {
    const ACTIVE: &str = "SELECT EXISTS (
        SELECT 1 FROM azami_ledger_active_events WHERE event_type = $1 AND schema_version = $2
    )";
    match connection {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query_scalar(ACTIVE)
                .bind(kind)
                .bind(version)
                .fetch_one(connection)
                .await
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query_scalar(ACTIVE)
                .bind(kind)
                .bind(version)
                .fetch_one(connection)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

impl Storage {
    /// Check whether all owned Delivery outcomes can be written in this Ledger.
    ///
    /// # Errors
    /// Returns an error if the Event Registry cannot be read.
    pub async fn owned_delivery_events_active(&self) -> Result<bool, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let available = async {
            for (kind, version) in event_registry::owned_delivery_event_versions() {
                if !ledger_event_is_active(tx.connection(), kind, version).await? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        .await;
        tx.finish(available).await
    }
}

/// Actor identity captured independently of the transition facts.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LedgerActor {
    /// Legacy bearer write precondition. This field is never persisted as Event provenance.
    pub expected_placement_event: Option<String>,
    pub member: Option<MemberId>,
    pub role: Option<RoleId>,
    pub session_id: Option<String>,
}

/// Lifecycle event and its provenance. Both clocks use Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLedgerEvent {
    pub event_id: String,
    pub occurred_at: i64,
    pub source_at: Option<i64>,
    pub actor: LedgerActor,
    pub node_id: Option<String>,
    pub command_id: Option<String>,
    pub causation_id: Option<String>,
    pub event: RunEvent,
}

/// A stored event with the sequence assigned by the ledger.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(test), derive(Clone))]
pub struct LedgerEvent {
    pub sequence: i64,
    pub schema_version: i64,
    pub entry: NewLedgerEvent,
    /// Tagged provenance of a lifecycle Event.
    pub seating_actor: Option<SeatingActor>,
    report_body_digest: Option<String>,
    seating_intent_digest: Option<[u8; 32]>,
}

/// Renders at most one Message per Member from the confirmed seating result.
pub type FormationNotice =
    dyn Fn(&Run, &[NewLedgerEvent]) -> HashMap<MemberId, String> + Send + Sync;

#[cfg(test)]
impl Clone for LedgerEvent {
    fn clone(&self) -> Self {
        let _ = writer_history::TEST_EVENT_COPIES.try_with(|sample| {
            let (copies, events) = sample.get();
            sample.set((copies, events + 1));
        });
        Self {
            sequence: self.sequence,
            schema_version: self.schema_version,
            entry: self.entry.clone(),
            seating_actor: self.seating_actor.clone(),
            report_body_digest: self.report_body_digest.clone(),
            seating_intent_digest: self.seating_intent_digest,
        }
    }
}

/// The notice rendered for the placements closed by an End command.
pub struct ClosingNotice<'a> {
    pub confirmed_seating_revision: Option<u64>,
    pub render: &'a (dyn Fn(&Run) -> Option<String> + Sync),
    pub details: &'a std::sync::Mutex<Option<ClosingNoticeDetails>>,
}

/// Immediate registration results for a fresh Team close.
#[derive(Default)]
pub struct ClosingNoticeDetails {
    pub pending: Vec<String>,
    pub no_window: Vec<String>,
    pub capacity: Vec<String>,
}

/// Event sequences and Run state at the end of a committed command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerCommandResult {
    pub sequences: Vec<i64>,
    pub projection: Run,
    /// A separate reservation attempt after reconciling a recorded Task could not be confirmed.
    pub delivery_reoffer_error: Option<LedgerError>,
}

enum CommandAppend {
    Recorded {
        result: LedgerCommandResult,
        replayed: bool,
        report_notification_waiting: Option<bool>,
    },
    TaskReplay {
        recorded: LedgerCommandResult,
        reoffer: Result<bool, LedgerError>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError {
    UnsupportedBackend(Backend),
    UnsupportedSchemaVersion(i64),
    EventKindUnavailable,
    ReaderIncompatible,
    ReaderLeaseExpired,
    InvalidEvent,
    InvalidCommand,
    ReservedMemberId,
    TaskFullIdRequired,
    DeliveryReferenceConflict,
    CommandConflict,
    TeamNameConflict,
    TeamNameUnchanged,
    CommitUnknown,
    DeliveryCommitUnknown(Box<Run>),
    SeatingPlanStale { current_revision: Vec<usize> },
    InvalidSeatingPlan(SeatingPlanError),
    SeatingWindowOccupied { member: String, team: RunId },
    RunActorRequired,
    SeatBindingChanged,
    FormationPreparationRejected,
    MemberObservationUnavailable,
    DeliveryObservationUnavailable,
    DeliveryWorkerMaintenance,
    WorkerCredentialRejected,
    WorkerDeliveryConnectionExpired,
    ManagedRestartPending,
    ManagedChildRunning,
    ManagedParentUnavailable,
    ManagedRestartWorkUnresolved,
    RunEnded,
    DeliveryTransition(TransitionError),
    TaskClosure(TransitionError),
    RunHasOpenTasks,
    ClosureSeatsChanged,
    TargetSessionIneligible,
    ContainsSecret,
    ReportBodyTooLarge,
    Read,
    Write,
}

impl LedgerError {
    /// Returns a stable machine-readable identifier.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedBackend(_) => "ledger_unsupported_backend",
            Self::UnsupportedSchemaVersion(_) => "ledger_unsupported_schema_version",
            Self::EventKindUnavailable => "ledger_event_kind_unavailable",
            Self::ReaderIncompatible => "ledger_reader_incompatible",
            Self::ReaderLeaseExpired => "ledger_reader_lease_expired",
            Self::InvalidEvent => "ledger_invalid_event",
            Self::InvalidCommand => "ledger_invalid_command",
            Self::ReservedMemberId => "reserved_member_id",
            Self::TaskFullIdRequired => "task_full_id_required",
            Self::DeliveryReferenceConflict => "delivery_reference_conflict",
            Self::CommandConflict => "ledger_command_conflict",
            Self::TeamNameConflict => "team_name_conflict",
            Self::TeamNameUnchanged => "invalid_arguments",
            Self::CommitUnknown | Self::DeliveryCommitUnknown(_) => "formation_outcome_unknown",
            Self::SeatingPlanStale { .. } => "seating_plan_stale",
            Self::InvalidSeatingPlan(error) => error.reason.code(),
            Self::SeatingWindowOccupied { .. } => "seating_window_occupied",
            Self::RunActorRequired => "run_actor_required",
            Self::SeatBindingChanged => "seat_binding_changed",
            Self::FormationPreparationRejected => "formation_preparation_rejected",
            Self::MemberObservationUnavailable => "member_observation_unavailable",
            Self::DeliveryObservationUnavailable => "delivery_observation_unavailable",
            Self::DeliveryWorkerMaintenance => "delivery_worker_maintenance",
            Self::WorkerCredentialRejected => "worker_credential_rejected",
            Self::WorkerDeliveryConnectionExpired => "worker_delivery_connection_expired",
            Self::ManagedRestartPending => "managed_restart_pending",
            Self::ManagedChildRunning => "managed_child_running",
            Self::ManagedParentUnavailable => "managed_parent_unavailable",
            Self::ManagedRestartWorkUnresolved => "managed_restart_work_unresolved",
            Self::RunEnded => "run_ended",
            Self::DeliveryTransition(TransitionError::DeliveryInputUnresolved { .. }) => {
                "delivery_input_unresolved"
            }
            Self::DeliveryTransition(TransitionError::DeliveryInputAlreadyAdmitted) => {
                "delivery_input_already_admitted"
            }
            Self::DeliveryTransition(TransitionError::DeliveryInputLeaseActive { .. }) => {
                "delivery_input_lease_active"
            }
            Self::DeliveryTransition(TransitionError::RunEnded) => "run_ended",
            Self::DeliveryTransition(TransitionError::TaskClosed) => "assignment_already_closed",
            Self::DeliveryTransition(TransitionError::DeliveryOutcomeRecorded) => {
                "delivery_outcome_recorded"
            }
            Self::DeliveryTransition(TransitionError::DuplicateReceipt) => {
                "delivery_outcome_recorded"
            }
            Self::DeliveryTransition(_) => "delivery_invalid_transition",
            Self::TaskClosure(error) => match error {
                TransitionError::UnknownTask => "assignment_not_found",
                TransitionError::TaskClosed => "assignment_already_closed",
                TransitionError::ResultRequired => "assignment_result_required",
                _ => "ledger_invalid_event",
            },
            Self::RunHasOpenTasks => "run_has_open_assignments",
            Self::ClosureSeatsChanged => "closure_seats_changed",
            Self::TargetSessionIneligible => "target_session_ineligible",
            Self::ContainsSecret => "ledger_contains_secret",
            Self::ReportBodyTooLarge => "report_body_too_large",
            Self::Read => "ledger_read",
            Self::Write => "ledger_write",
        }
    }
}

impl std::fmt::Display for LedgerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedBackend(backend) => {
                write!(f, "Run ledger is unavailable for {backend:?}.")
            }
            Self::UnsupportedSchemaVersion(version) => {
                write!(f, "Unsupported ledger event schema version: {version}.")
            }
            Self::EventKindUnavailable => {
                f.write_str("Wait for compatible readers before writing this Event kind.")
            }
            Self::ReaderIncompatible => {
                f.write_str("Use a server that can read the activated ledger Events.")
            }
            Self::ReaderLeaseExpired => f.write_str("The server's ledger reader lease expired."),
            Self::InvalidEvent => f.write_str("Invalid lifecycle event in the ledger."),
            Self::InvalidCommand => f.write_str("Invalid lifecycle command."),
            Self::TeamNameConflict => f.write_str("Choose a name available on your active Teams."),
            Self::TeamNameUnchanged => {
                f.write_str("Choose a name different from the Team's current name.")
            }
            Self::CommitUnknown | Self::DeliveryCommitUnknown(_) => {
                f.write_str("The ledger could not confirm COMMIT.")
            }
            Self::TaskFullIdRequired => f.write_str("Select the Task by its full ID."),
            Self::DeliveryReferenceConflict => f.write_str("The Delivery reference is already registered."),
            Self::ReservedMemberId => {
                f.write_str("Choose a Member ID other than self or coordinator.")
            }
            Self::CommandConflict => {
                f.write_str("The command ID already identifies different or ambiguous work.")
            }
            Self::SeatingPlanStale { .. } => {
                f.write_str("Refresh the Run and confirm the seating plan again.")
            }
            Self::InvalidSeatingPlan(error) => error.fmt(f),
            Self::SeatingWindowOccupied { member, .. } => write!(f, "Member {member} already holds a seat in this window."),
            Self::RunActorRequired => {
                f.write_str("Use the owning Operator or current coordinator.")
            }
            Self::SeatBindingChanged => {
                f.write_str("The Member's current seating binding changed.")
            }
            Self::FormationPreparationRejected => {
                f.write_str("The Formation preparation is no longer current.")
            }
            Self::MemberObservationUnavailable => {
                f.write_str("The current Member observation is temporarily unavailable.")
            }
            Self::DeliveryObservationUnavailable => f.write_str(
                "The current Delivery destination observation is temporarily unavailable.",
            ),
            Self::DeliveryWorkerMaintenance => {
                f.write_str("The Worker is preparing for retirement.")
            }
            Self::WorkerCredentialRejected => f.write_str("Worker credential rejected."),
            Self::WorkerDeliveryConnectionExpired => {
                f.write_str("The Worker delivery subscription is no longer current.")
            }
            Self::ManagedRestartPending => {
                f.write_str("Inspect the pending managed restart before assigning or delivering new work to this seat.")
            }
            Self::ManagedChildRunning => f.write_str("Exit Claude Code in the managed terminal before requesting another conversation."),
            Self::ManagedParentUnavailable => f.write_str("The managed terminal could not prove the previous child's exit."),
            Self::ManagedRestartWorkUnresolved => f.write_str("Resolve open work and unsettled Delivery input before restarting this seat."),
            Self::RunEnded => f.write_str("The Run has ended."),
            Self::DeliveryTransition(error) | Self::TaskClosure(error) => error.fmt(f),
            Self::RunHasOpenTasks => f.write_str("The Run has open Assignments."),
            Self::ClosureSeatsChanged => f.write_str("The Team seats changed. Review the closure again."),
            Self::TargetSessionIneligible => {
                f.write_str("Refresh the Worker observation and select an eligible session.")
            }
            Self::ContainsSecret => {
                f.write_str("Remove the credential from the ledger input and retry.")
            }
            Self::ReportBodyTooLarge => write!(
                f,
                "Shorten the report body to {} KiB or less.",
                azami_formation::REPORT_BODY_LIMIT / 1024,
            ),
            Self::Read => f.write_str("Could not read lifecycle events from the ledger."),
            Self::Write => f.write_str("Could not append the lifecycle event to the ledger."),
        }
    }
}

impl std::error::Error for LedgerError {}

/// The verified creating window, with the complete current set of windows on its Node.
pub struct ObservedCreateSource {
    pub binding: SeatBinding,
    pub current_windows: std::collections::HashSet<String>,
}

impl Storage {
    /// Appends a lifecycle event and returns its global sequence.
    ///
    /// Events with a command ID use the single-event command path. The caller
    /// validates events without a command ID. Seat replacement, Assignment
    /// closure, and handover are also checked in the write transaction for
    /// Runs with an input permit.
    ///
    /// # Errors
    ///
    /// Returns an error if the backend does not support the ledger, or if the
    /// event cannot be written, including input containing a recognized
    /// credential. Matching command retries return the original sequence.
    pub async fn append_run_event(&self, entry: &NewLedgerEvent) -> Result<i64, LedgerError> {
        if entry.command_id.is_some() {
            let result = self.append_run_command(std::slice::from_ref(entry)).await?;
            return Ok(result.sequences[0]);
        }
        let transition = &entry.event.transition;
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            if matches!(
                transition,
                RunTransition::SeatMember { .. }
                    | RunTransition::CloseTask { .. }
                    | RunTransition::HandoverTask { .. }
            ) {
                validate_unkeyed_legacy_transition(&mut transaction, entry).await?;
            } else if is_gated(transition_fields(transition).0, SCHEMA_VERSION) {
                return Err(LedgerError::InvalidCommand);
            }
            append(transaction.connection(), entry, None, None, None).await
        }
        .await;
        transaction.finish(result).await
    }

    /// Commits the ordered events of one command or returns its original result.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported backend, an empty or inconsistent
    /// batch, conflicting intent, recognized credentials in a new event,
    /// invalid replay, or a storage failure.
    pub async fn append_run_command(
        &self,
        entries: &[NewLedgerEvent],
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.write_command(entries, CommandWrite::Regular).await
    }

    /// Records Worker evidence while its connection generation remains current.
    ///
    /// # Errors
    /// Returns a connection or ledger failure before committing evidence.
    pub async fn append_worker_delivery_evidence(
        &self,
        entry: &NewLedgerEvent,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_worker_delivery_evidence_for_offer(entry, None, confirm_connection)
            .await
    }

    /// Records Worker evidence for the current fenced offer generation.
    ///
    /// # Errors
    /// Returns a generation, connection, or ledger failure before committing evidence.
    pub async fn append_worker_delivery_evidence_for_offer(
        &self,
        entry: &NewLedgerEvent,
        generation: Option<&str>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_worker_delivery_evidence_with_credential(
            entry,
            generation,
            None,
            confirm_connection,
        )
        .await
    }

    /// Records Worker evidence and revalidates the supplied credential inside the write.
    ///
    /// # Errors
    /// Returns an error if authentication, validation, or the ledger write fails.
    pub async fn append_worker_delivery_evidence_with_credential(
        &self,
        entry: &NewLedgerEvent,
        generation: Option<&str>,
        credential: Option<WorkerCredential<'_>>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_worker_delivery_evidence_checked(
            entry,
            generation,
            credential,
            false,
            confirm_connection,
        )
        .await
    }

    /// Record evidence, optionally requiring the original admission for a new hook receipt.
    ///
    /// # Errors
    /// Returns an error for invalid evidence, credentials, or a failed ledger write.
    pub async fn append_worker_delivery_evidence_checked(
        &self,
        entry: &NewLedgerEvent,
        generation: Option<&str>,
        credential: Option<WorkerCredential<'_>>,
        require_input_admission: bool,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_worker_delivery_evidence_with_reference(
            entry,
            generation,
            credential,
            require_input_admission,
            (false, None, None),
            confirm_connection,
        )
        .await
    }

    /// Appends evidence and registers a compact hook reference in the same transaction.
    ///
    /// # Errors
    /// Returns a typed collision or the normal evidence write failure.
    pub async fn append_worker_delivery_evidence_with_reference(
        &self,
        entry: &NewLedgerEvent,
        generation: Option<&str>,
        credential: Option<WorkerCredential<'_>>,
        require_input_admission: bool,
        (register_reference, check_route, socket_process): (
            bool,
            Option<DeliveryRouteCheck<'_>>,
            Option<&str>,
        ),
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !matches!(
            entry.event.transition,
            RunTransition::BindDeliverySession { .. } | RunTransition::RecordDeliveryReceipt { .. }
        ) {
            return Err(LedgerError::InvalidCommand);
        }
        append_command(
            self,
            std::slice::from_ref(entry),
            CommandWrite::WorkerEvidence {
                generation,
                credential,
                require_input_admission,
                register_reference,
                check_route,
                socket_process,
            },
            confirm_connection,
        )
        .await
    }

    /// Writes an Assignment, report, or result acceptance from a Member.
    ///
    /// An original write requires the same binding in the transaction's Run
    /// projection. Closure retries also require a current binding. A matching
    /// committed retry returns its recorded result.
    ///
    /// # Errors
    ///
    /// Returns a typed error if the binding changed or the Run ended, or a
    /// ledger error if the command is invalid or cannot be committed.
    pub async fn append_bound_member_command(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !matches!(
            entry.event.transition,
            RunTransition::IssueTask { .. }
                | RunTransition::RecordReport { .. }
                | RunTransition::CloseTask { .. }
        ) {
            return Err(LedgerError::InvalidCommand);
        }
        self.write_command(
            std::slice::from_ref(entry),
            CommandWrite::BoundMember {
                expected,
                content: None,
                reserve_delivery: None,
                close_lease: None,
            },
        )
        .await
    }

    /// Issues an Assignment and registers its Delivery in one ledger command.
    ///
    /// # Errors
    /// Returns a typed error if either binding is invalid or the write fails.
    pub async fn append_task_delivery(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        mut reserve: impl FnMut(&SeatBinding) -> Result<String, DeliveryDeferralReason> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_task_fenced_delivery(entry, expected, |destination, previous| {
            if previous.is_some() {
                return Err(DeliveryDeferralReason::WorkerUnavailable);
            }
            reserve(destination).map(|generation| (generation, false))
        })
        .await
    }

    /// Issues a Delivery and allows a matching retry to replace an unadmitted offer.
    ///
    /// # Errors
    /// Returns a typed error if the original command conflicts or cannot be recorded.
    /// A matching replay retains the recorded Task even if its reoffer fails.
    pub async fn append_task_fenced_delivery(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_task_fenced_delivery_ordered(
            entry,
            expected,
            TaskOfferChecks::default(),
            reserve,
        )
        .await
    }

    /// Issue a fenced Task using the Worker's current publication order.
    pub async fn append_task_fenced_delivery_ordered(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        checks: TaskOfferChecks<'_>,
        mut reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !matches!(entry.event.transition, RunTransition::IssueTask { .. }) {
            return Err(LedgerError::InvalidCommand);
        }
        self.write_command(
            std::slice::from_ref(entry),
            CommandWrite::BoundMember {
                expected,
                content: None,
                reserve_delivery: Some(DeliveryReservation {
                    reserve: &mut reserve,
                    checks,
                }),
                close_lease: None,
            },
        )
        .await
    }

    /// Records a Member report and its separately retained text in one command.
    ///
    /// # Errors
    /// Returns an error if the body is too long or contains a recognized
    /// credential, a new body contains NUL, the actor's binding changed, or
    /// the command cannot commit.
    pub async fn append_bound_member_report(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        body: &str,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_member_report_with_notification(entry, expected, body, None)
            .await
            .map(|(result, _)| result)
    }

    /// Record a Report and return whether this commit registered a notification.
    /// The notification value is absent on replay.
    ///
    /// # Errors
    /// Returns an invalid Report, admission, or Ledger failure.
    pub async fn append_member_report_with_notification(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        body: &str,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<(LedgerCommandResult, Option<bool>), LedgerError> {
        if !matches!(entry.event.transition, RunTransition::RecordReport { .. }) {
            return Err(LedgerError::InvalidCommand);
        }
        let content = ReportContent::new(entry, body)?;
        append_command_with_notification(
            self,
            std::slice::from_ref(entry),
            CommandWrite::BoundMember {
                expected,
                content: Some(content),
                reserve_delivery: None,
                close_lease: None,
            },
            || Ok(()),
            admission,
            None,
        )
        .await
    }

    /// Closes a Task, recording expired input as unknown under the same writer lock.
    ///
    /// # Errors
    /// Rejects stale seats, missing Results, active leases, and failed writes.
    pub async fn append_task_close(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_task_close_with_admission(entry, expected, confirm_lease, None)
            .await
    }

    /// Close a Task through the same writer fence as the prepared Member proof.
    /// # Errors
    /// Rejects invalid proof, stale seats, unresolved input, and ledger failures.
    pub async fn append_task_close_with_admission(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !matches!(entry.event.transition, RunTransition::CloseTask { .. }) {
            return Err(LedgerError::InvalidCommand);
        }
        append_command_with_admission(
            self,
            std::slice::from_ref(entry),
            CommandWrite::BoundMember {
                expected,
                content: None,
                reserve_delivery: None,
                close_lease: Some(&confirm_lease),
            },
            || Ok(()),
            admission,
            None,
        )
        .await
    }

    /// Records a Run termination by its Operator or current coordinator.
    ///
    /// The transaction checks the actor's authority, the coordinator's verified
    /// seat binding, and that the Run has no open Assignments. A matching retry
    /// returns the original result.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid command, an unauthorized actor, a changed
    /// Member binding, an ended Run, open Assignments, or a failed ledger write.
    pub async fn append_run_end(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: Option<&SeatBinding>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_run_end_with_admission(entry, actor, expected, None, None)
            .await
    }

    /// End a Team under the writer fence with a prepared Member admission.
    ///
    /// # Errors
    /// Rejects invalid authority, unresolved input, or a failed write.
    pub async fn append_run_end_with_admission(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: Option<&SeatBinding>,
        admission: Option<MemberWriteAdmission<'_>>,

        notice: Option<ClosingNotice<'_>>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if entry.event.transition != RunTransition::End
            || !matches!(
                (actor, expected),
                (SeatingActor::Member { .. }, Some(_)) | (SeatingActor::Operator { .. }, None)
            )
        {
            return Err(LedgerError::InvalidCommand);
        }
        if matches!(actor, SeatingActor::Operator { operator_id } if operator_id.trim().is_empty())
        {
            return Err(LedgerError::InvalidEvent);
        }
        append_command_with_admission(
            self,
            std::slice::from_ref(entry),
            CommandWrite::End {
                actor,
                expected,
                confirm_lease: None,

                notice,
            },
            || Ok(()),
            admission,
            None,
        )
        .await
    }

    /// Records a reasoned cancellation through the Run management transaction.
    ///
    /// # Errors
    /// Rejects unauthorized actors, unresolved admissions, closed Assignments,
    /// and writes unsupported by live ledger readers.
    pub async fn append_task_cancellation(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: Option<&SeatBinding>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_task_cancellation_with_admission(entry, actor, expected, None)
            .await
    }

    /// Cancel a Task through the same writer fence as the prepared Member proof.
    /// # Errors
    /// Rejects invalid proof, unauthorized actors, and ledger failures.
    pub async fn append_task_cancellation_with_admission(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: Option<&SeatBinding>,
        admission: Option<MemberWriteAdmission<'_>>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !matches!(&entry.event.transition, RunTransition::CancelTask { .. })
            || !matches!(
                (actor, expected),
                (SeatingActor::Member { .. }, Some(_)) | (SeatingActor::Operator { .. }, None)
            )
        {
            return Err(LedgerError::InvalidCommand);
        }
        append_command_with_admission(
            self,
            std::slice::from_ref(entry),
            CommandWrite::End {
                actor,
                expected,
                confirm_lease: None,

                notice: None,
            },
            || Ok(()),
            admission,
            None,
        )
        .await
    }

    /// Read the saved admission and database clock for an authorized rejection.
    ///
    /// # Errors
    /// Returns a typed read error for an unavailable or invalid admission.
    pub async fn delivery_input_lease_times(
        &self,
        delivery: &DeliveryId,
    ) -> Result<Option<(i64, i64, i64)>, LedgerError> {
        let mut tx = self.begin_ledger_read().await?;
        let result = async {
            const SQL: &str = "SELECT occurred_at, transition, schema_version
                FROM azami_ledger_events WHERE event_id = $1 AND event_type = 'delivery_input_admitted'";
            let event_id = format!("delivery-input:{}", delivery.0);
            let row: Option<(i64, String, i64)> = match tx.connection() {
                LedgerConnection::Sqlite(conn) => sqlx::query_as(SQL).bind(&event_id).fetch_optional(conn).await,
                LedgerConnection::Postgres(conn) => sqlx::query_as(SQL).bind(&event_id).fetch_optional(conn).await,
            }.map_err(|_| LedgerError::Read)?;
            let Some((occurred_at, payload, version)) = row else { return Ok(None) };
            let RunTransition::AdmitDeliveryInput { admission, .. } =
                v1::decode_event(&payload, &event_id, occurred_at, None, version).map_err(|_| LedgerError::InvalidEvent)?
            else {
                return Err(LedgerError::InvalidEvent);
            };
            let now = transaction_time_ms(&mut tx.0).await?;
            Ok(Some((occurred_at, admission.abandon_after_ms, now)))
        }
        .await;
        tx.finish(result).await
    }

    /// Records an unknown input outcome after the input lease and grace period.
    ///
    /// # Errors
    /// Returns a typed error if the caller is unauthorized or the Delivery
    /// has no expired, unresolved admission.
    pub async fn append_delivery_input_abandonment(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: Option<&SeatBinding>,
        confirm_lease: impl Fn(i64, i64, i64) -> Result<(), LedgerError> + Sync,
    ) -> Result<LedgerCommandResult, LedgerError> {
        let valid_actor = match (actor, expected) {
            (SeatingActor::Operator { operator_id }, None) => !operator_id.trim().is_empty(),
            (SeatingActor::Member { .. }, Some(_)) => true,
            _ => false,
        };
        if !valid_actor
            || !matches!(
                entry.event.transition,
                RunTransition::AbandonDeliveryInput { .. }
            )
        {
            return Err(LedgerError::InvalidCommand);
        }
        self.write_command(
            std::slice::from_ref(entry),
            CommandWrite::End {
                actor,
                expected,
                confirm_lease: Some(&confirm_lease),

                notice: None,
            },
        )
        .await
    }

    /// Commits a seating command using its verified actor and observation preconditions.
    ///
    /// The callback checks each proposed seat only for a new command, under the write transaction.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid command, stale plan, ineligible binding,
    /// unauthorized actor, or failed ledger write.
    pub async fn append_seating_command(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        expected_revision: Option<&[usize]>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_seating_command_with_intent(
            entries,
            actor,
            expected_revision,
            None,
            binding_is_current,
        )
        .await
    }

    /// Commits a seating plan with the digest of the original selection.
    /// # Errors
    /// Returns a ledger error if the plan or its replay fails validation.
    pub async fn append_seating_command_with_intent(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        expected_revision: Option<&[usize]>,
        intent_digest: Option<[u8; 32]>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_seating_with_notice(
            entries,
            actor,
            expected_revision,
            intent_digest,
            SeatingAdmission::new(binding_is_current),
            None,
        )
        .await
    }

    /// Commit seating and register any Messages rendered for its occupied seats.
    ///
    /// # Errors
    /// Rejects an invalid or stale seating command.
    pub async fn append_seating_with_notice(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        expected_revision: Option<&[usize]>,
        intent_digest: Option<[u8; 32]>,
        admission: SeatingAdmission<'_>,
        notice: Option<&FormationNotice>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        if entries
            .first()
            .is_some_and(|entry| matches!(entry.event.transition, RunTransition::RolesAdded { .. }))
        {
            return Err(LedgerError::InvalidCommand);
        }
        self.write_seating_command(
            entries,
            actor,
            expected_revision,
            intent_digest,
            admission,
            (|| Ok(()), notice),
        )
        .await
    }

    /// Commits or replays a Role addition and rechecks the caller before releasing the write fence.
    ///
    /// # Errors
    /// Rejects invalid Role additions or a failed final authority check.
    pub async fn append_role_add_command(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        revision: &[usize],
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
        confirm_actor: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_role_add_with_notice(
            entries,
            actor,
            revision,
            SeatingAdmission::new(binding_is_current),
            (confirm_actor, None),
        )
        .await
    }

    /// Commit Role additions and register any Messages rendered for their seats.
    ///
    /// # Errors
    /// Rejects an invalid or stale addition or a failed authority check.
    pub async fn append_role_add_with_notice(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        revision: &[usize],
        admission: SeatingAdmission<'_>,
        confirmation: (
            impl FnOnce() -> Result<(), LedgerError> + Send,
            Option<&FormationNotice>,
        ),
    ) -> Result<LedgerCommandResult, LedgerError> {
        if !entries
            .first()
            .is_some_and(|entry| matches!(entry.event.transition, RunTransition::RolesAdded { .. }))
        {
            return Err(LedgerError::InvalidCommand);
        }
        self.write_seating_command(
            entries,
            actor,
            Some(revision),
            None,
            admission,
            confirmation,
        )
        .await
    }

    async fn write_seating_command(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        expected_revision: Option<&[usize]>,
        intent_digest: Option<[u8; 32]>,
        admission: SeatingAdmission<'_>,
        (confirm_actor, notice): (
            impl FnOnce() -> Result<(), LedgerError> + Send,
            Option<&FormationNotice>,
        ),
    ) -> Result<LedgerCommandResult, LedgerError> {
        if matches!(actor, SeatingActor::EnrolledWorker { .. }) {
            return Err(LedgerError::RunActorRequired);
        }
        if intent_digest.is_some()
            && !entries.first().is_some_and(|entry| {
                matches!(
                    entry.event.transition,
                    RunTransition::SeatingPlanApplied { .. }
                )
            })
        {
            return Err(LedgerError::InvalidCommand);
        }
        let preconditions = SeatingPreconditions {
            actor,
            intent_digest,
            expected_revision,
            binding_window: admission.binding_window,
            notice,
            derived_team_credential: admission.derived_team_credential,
        };
        append_command_with_admission(
            self,
            entries,
            CommandWrite::Seating(preconditions),
            confirm_actor,
            admission.member,
            admission.confirm_commit,
        )
        .await
    }

    /// Commit a fresh Team under its durable Worker enrollment and the common writer fence.
    ///
    /// # Errors
    /// Rejects invalid credentials, unavailable seats, stale observations, and conflicting commands.
    pub async fn append_enrolled_create<G: Send + 'static>(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        origin: &str,
        digest: &[u8; 32],
        confirm_observations: impl Future<
            Output = Result<(G, bool, Option<ObservedCreateSource>), LedgerError>,
        > + Send,
        (notice, confirm_commit): (Option<&FormationNotice>, Option<SeatingCommitCheck<'_>>),
    ) -> Result<LedgerCommandResult, LedgerError> {
        let SeatingActor::EnrolledWorker { node_id } = actor else {
            return Err(LedgerError::RunActorRequired);
        };
        let [first, seats @ ..] = entries else {
            return Err(LedgerError::InvalidCommand);
        };
        let command = first
            .command_id
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .ok_or(LedgerError::InvalidCommand)?;
        let RunTransition::StartWithSeating {
            name: Some(_),
            start,
            source_run: None,
            ..
        } = &first.event.transition
        else {
            return Err(LedgerError::InvalidCommand);
        };
        let Some(source) = start
            .enrolled_create
            .as_ref()
            .filter(|source| &source.node_id == node_id)
        else {
            return Err(LedgerError::InvalidCommand);
        };
        if entries.iter().any(|entry| {
            entry.event.run != first.event.run
                || entry.command_id.as_deref() != Some(command)
                || entry.node_id.as_ref() != Some(node_id)
        }) {
            return Err(LedgerError::InvalidCommand);
        }
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            crate::workers::require_worker(&mut transaction, node_id, origin, digest).await?;
            let replay = recorded_range(transaction.connection(), command)
                .await?
                .is_some();
            let mut targets = std::collections::HashSet::new();
            let mut prior_source_seats = Vec::new();
            if !replay {
                for entry in seats {
                    let RunTransition::ChangeSeat(SeatingChange::Add { binding, .. }) =
                        &entry.event.transition
                    else {
                        return Err(LedgerError::InvalidCommand);
                    };
                    if binding.node_id != source.node_id {
                        return Err(LedgerError::RunActorRequired);
                    }
                    if !targets.insert((binding.node_id.clone(), binding.pane_id.clone()))
                        || !crate::workers::active_enrolled_node(
                            transaction.connection(),
                            Some(origin),
                            &binding.node_id,
                        )
                        .await?
                    {
                        return Err(LedgerError::TargetSessionIneligible);
                    }
                }
                let occupied = occupied_panes(transaction.connection(), &targets).await?;
                for (node, pane) in occupied {
                    if node != source.node_id || pane != source.pane_id {
                        return Err(LedgerError::TargetSessionIneligible);
                    }
                    prior_source_seats =
                        enrolled_seats::current_pane_seats(&mut transaction.0, &node, &pane)
                            .await?;
                    if prior_source_seats.is_empty() {
                        return Err(LedgerError::TargetSessionIneligible);
                    }
                }
            }
            let appended = append_in_transaction(
                &mut transaction,
                entries,
                first,
                command,
                CommandWrite::Seating(SeatingPreconditions {
                    actor,
                    expected_revision: None,
                    intent_digest: None,
                    binding_window: Box::new(|_| Ok(None)),
                    notice: None,
                    derived_team_credential: None,
                }),
                None,
            )
            .await?;
            let (guard, coordinator_guide) = if replay {
                (None, false)
            } else {
                let (guard, coordinator_guide, observation) = confirm_observations.await?;
                if !prior_source_seats.is_empty()
                    && !observation.as_ref().is_some_and(|observed| {
                        enrolled_seats::only_replaced_source_seats(&prior_source_seats, observed)
                    })
                {
                    return Err(LedgerError::TargetSessionIneligible);
                }
                (Some(guard), coordinator_guide)
            };
            match appended {
                CommandAppend::Recorded {
                    result, replayed, ..
                } => {
                    if !replayed && let Some(render) = notice {
                        messages::try_formation_notices(
                            &mut transaction,
                            command,
                            &result.projection,
                            render(&result.projection, entries),
                        )
                        .await?;
                    } else if coordinator_guide {
                        message_notices::try_register_coordinator_guide(
                            &mut transaction,
                            command,
                            &result.projection,
                        )
                        .await?;
                    }
                    let gates = match confirm_commit {
                        Some(check) if !replay => Some(check.await?),
                        _ => None,
                    };
                    Ok((result, guard, gates))
                }
                CommandAppend::TaskReplay { .. } => Err(LedgerError::InvalidCommand),
            }
        }
        .await;
        match result {
            Ok((result, guard, Some(gates))) => {
                self.complete_with_guard(transaction, (guard, gates), true)
                    .await
                    .map_err(|_| LedgerError::CommitUnknown)?;
                Ok(result)
            }
            other => transaction
                .finish(other)
                .await
                .map(|(result, _guard, _gates)| result),
        }
    }

    /// Return only requested live enrollment targets that are still vacant.
    ///
    /// # Errors
    /// Returns a ledger read error or a rejected source credential.
    pub async fn enrolled_vacancies(
        &self,
        source_node: &str,
        origin: &str,
        digest: &[u8; 32],
        candidates: &[(String, String)],
        observation: Option<&ObservedCreateSource>,
    ) -> Result<std::collections::HashSet<(String, String)>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = async {
            crate::workers::require_worker_on_connection(
                transaction.connection(),
                source_node,
                origin,
                digest,
            )
            .await?;
            let mut eligible = std::collections::HashSet::new();
            let mut enrolled = std::collections::HashMap::new();
            for (node, pane) in candidates {
                let active = if let Some(active) = enrolled.get(node) {
                    *active
                } else {
                    let active = crate::workers::active_enrolled_node(
                        transaction.connection(),
                        Some(origin),
                        node,
                    )
                    .await?;
                    enrolled.insert(node, active);
                    active
                };
                if active {
                    eligible.insert((node.clone(), pane.clone()));
                }
            }
            let occupied = occupied_panes(transaction.connection(), &eligible).await?;
            eligible.retain(|target| !occupied.contains(target));
            if let Some(observed) =
                observation.filter(|observed| observed.binding.node_id == source_node)
            {
                let target = (source_node.to_owned(), observed.binding.pane_id.clone());
                if occupied.contains(&target)
                    && enrolled_seats::only_replaced_source_seats(
                        &enrolled_seats::current_pane_seats(
                            &mut transaction.0,
                            &target.0,
                            &target.1,
                        )
                        .await?,
                        observed,
                    )
                {
                    eligible.insert(target);
                }
            }
            Ok(eligible)
        }
        .await;
        transaction.finish(result).await
    }

    /// Recover only the original result of this enrolled creator and intent.
    ///
    /// # Errors
    /// Returns a credential, scope, conflict or ledger error.
    pub async fn read_enrolled_create(
        &self,
        run: &RunId,
        command: &str,
        source: &azami_formation::EnrolledCreate,
        credential: (&str, &[u8; 32]),
    ) -> Result<Option<Run>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = async {
            crate::workers::require_worker_on_connection(
                transaction.connection(),
                &source.node_id,
                credential.0,
                credential.1,
            )
            .await?;
            let Some(range) = recorded_range(transaction.connection(), command).await? else {
                return Ok(None);
            };
            if range.run_id != run.0 {
                return Ok(None);
            }
            const SOURCE: &str = "SELECT transition FROM azami_ledger_events
                WHERE run_id = $1 AND sequence = $2 AND command_id = $3
                    AND node_id = $4 AND actor_kind = 'enrolled_worker_create'";
            let payload = match transaction.connection() {
                LedgerConnection::Sqlite(connection) => {
                    sqlx::query_scalar::<_, String>(SOURCE)
                        .bind(&run.0)
                        .bind(range.first_sequence)
                        .bind(command)
                        .bind(&source.node_id)
                        .fetch_optional(connection)
                        .await
                }
                LedgerConnection::Postgres(connection) => {
                    sqlx::query_scalar::<_, String>(SOURCE)
                        .bind(&run.0)
                        .bind(range.first_sequence)
                        .bind(command)
                        .bind(&source.node_id)
                        .fetch_optional(connection)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            let Some(payload) = payload else {
                return Ok(None);
            };
            let RunTransition::StartWithSeating { start, .. } =
                v1::decode(&payload).map_err(|_| LedgerError::InvalidEvent)?
            else {
                return Err(LedgerError::InvalidEvent);
            };
            if start.enrolled_create.as_ref() != Some(source) {
                return Err(LedgerError::CommandConflict);
            }
            let events =
                read_run_events_through(transaction.connection(), run, range.last_sequence).await?;
            Run::replay(
                &events
                    .into_iter()
                    .map(|row| row.entry.event)
                    .collect::<Vec<_>>(),
            )
            .map(Some)
            .map_err(|_| LedgerError::InvalidEvent)
        }
        .await;
        transaction.finish(result).await
    }

    /// Looks up a committed seating intent for an already authorized caller.
    /// # Errors
    /// Returns a conflict for a different command or intent, or a ledger read error.
    pub async fn read_seating_intent(
        &self,
        run: &RunId,
        command: &str,
        actor: &SeatingActor,
        digest: [u8; 32],
    ) -> Result<Option<Run>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = async {
            let Some(range) = recorded_range(transaction.connection(), command).await? else {
                return Ok(None);
            };
            if range.run_id != run.0 {
                return Err(LedgerError::CommandConflict);
            }
            let history =
                read_run_events_through(transaction.connection(), run, range.last_sequence).await?;
            let header = history
                .iter()
                .find(|row| row.sequence == range.first_sequence)
                .ok_or(LedgerError::InvalidEvent)?;
            if header.entry.command_id.as_deref() != Some(command) {
                return Err(LedgerError::InvalidEvent);
            }
            if !matches_seating_intent(header, Some(actor), digest)? {
                return Ok(None);
            }
            let events = history
                .into_iter()
                .map(|row| row.entry.event)
                .collect::<Vec<_>>();
            Run::replay(&events)
                .map(Some)
                .map_err(|_| LedgerError::InvalidEvent)
        }
        .await;
        transaction.finish(result).await
    }

    /// Read an authorized Stage B retry under the ledger write fence.
    ///
    /// # Errors
    /// Rejects changed authority, binding, command intent or invalid history.
    pub async fn read_role_add_intent(
        &self,
        run: &RunId,
        command: &str,
        actor: &SeatingActor,
        binding: Option<&SeatBinding>,
        digest: [u8; 32],
        confirm_actor: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<Run>, LedgerError> {
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            require_current_role_actor(&mut transaction, run, actor, binding).await?;
            let Some(range) = recorded_range(transaction.connection(), command).await? else {
                return Ok(None);
            };
            let result = role_add_retry(
                &mut transaction,
                run,
                command,
                actor,
                binding,
                digest,
                range,
            )
            .await?;
            confirm_actor()?;
            Ok(Some(result.projection))
        }
        .await;
        transaction.finish(result).await
    }

    async fn write_command(
        &self,
        entries: &[NewLedgerEvent],
        write: CommandWrite<'_>,
    ) -> Result<LedgerCommandResult, LedgerError> {
        append_command(self, entries, write, || Ok(())).await
    }

    /// Replay active Teams from one read-only ledger snapshot for directory authorization.
    /// No names, credentials, or indexes are created by this read.
    ///
    /// # Errors
    /// Returns a read or replay failure without a partial snapshot.
    pub async fn read_team_directory_snapshot(&self) -> Result<Vec<Run>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = Self::read_directory_teams(&mut transaction.0).await;
        transaction.finish(result).await
    }

    /// Read active Teams created by the authenticated Node in one snapshot.
    ///
    /// # Errors
    /// Returns a credential, observation or replay failure.
    pub async fn read_enrolled_team_directory(
        &self,
        node: &str,
        credential: (&str, &[u8; 32]),
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Vec<Run>, LedgerError> {
        self.read_enrolled_teams(node, credential, None, confirm)
            .await
    }

    /// Read one active Team created by the authenticated Node.
    ///
    /// # Errors
    /// Returns a credential, observation or replay failure.
    pub async fn read_enrolled_team_summary(
        &self,
        node: &str,
        credential: (&str, &[u8; 32]),
        team: Result<&RunId, &TeamName>,
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<Run>, LedgerError> {
        let teams = self
            .read_enrolled_teams(node, credential, Some(team), confirm)
            .await?;
        Ok(teams.into_iter().next())
    }

    async fn read_enrolled_teams(
        &self,
        node: &str,
        credential: (&str, &[u8; 32]),
        team: Option<Result<&RunId, &TeamName>>,
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Vec<Run>, LedgerError> {
        // A Node directory may replay every Team it created. Leave the
        // foreground replay slots available for reads of a single Team.
        let mut transaction = if team.is_some() {
            self.begin_ledger_history_read().await?
        } else {
            self.begin_ledger_read().await?
        };
        let result = async {
            crate::workers::require_worker_on_connection(
                transaction.connection(),
                node,
                credential.0,
                credential.1,
            )
            .await?;
            #[cfg(test)]
            if team.is_none() {
                delivery_scan_tests::pause_candidate_page().await;
            }
            let exact_id = team.and_then(Result::ok).map(|id| id.0.as_str());
            let mut candidates =
                enrolled_team_heads(transaction.connection(), node, exact_id).await?;
            if let Some(Err(selector)) = team {
                candidates.retain(|(id, name, _)| {
                    let name = TeamName::parse(name).ok();
                    selector.matches_selector(&RunId(id.clone()), name.as_ref())
                });
            }
            // An ambiguous address must not pick either Team. Check the current
            // observation even for an ambiguous or missing Team.
            if team.is_some() && candidates.len() != 1 {
                confirm()?;
                return Ok(Vec::new());
            }
            let cache = transaction.0.committed_histories.clone();
            let mut teams = Vec::with_capacity(candidates.len());
            for (id, _, through) in candidates {
                let history = cache
                    .snapshot_with_optional_replay_slot(
                        &mut transaction.0,
                        &RunId(id),
                        Some(through),
                    )
                    .await?
                    .ok_or(LedgerError::InvalidEvent)?;
                let run = history.projection()?;
                let created_here = run
                    .start_facts()
                    .enrolled_create
                    .as_ref()
                    .is_some_and(|source| source.node_id == node);
                if created_here && !run.is_ended() {
                    teams.push(run.clone());
                }
            }
            confirm()?;
            Ok(teams)
        }
        .await;
        transaction.finish(result).await
    }

    /// Verify all prepared seats and read the Team directory in one snapshot.
    ///
    /// # Errors
    /// Returns a registration, placement, or ledger failure.
    pub async fn read_member_directory_snapshot(
        &self,
        binding: &SeatBinding,
        credential: (&str, &[u8; 32]),
        confirm: impl FnOnce(Vec<crate::MemberPlacement>) -> Result<(), LedgerError> + Send,
    ) -> Result<Vec<Run>, LedgerError> {
        let mut transaction = self.begin_ledger_history_read().await?;
        let result = async {
            let mut teams = Vec::new();
            let placements = member_entry::read_directory_placements(
                &mut transaction.0,
                binding,
                credential,
                &mut teams,
            )
            .await?;
            confirm(placements)?;
            teams.sort_by(|left, right| left.id().0.cmp(&right.id().0));
            Ok(teams)
        }
        .await;
        transaction.finish(result).await
    }

    async fn read_directory_teams(
        transaction: &mut LedgerTransaction,
    ) -> Result<Vec<Run>, LedgerError> {
        let mut teams = Vec::new();
        visit_active_directory_histories(transaction.connection(), |rows| {
            let history: Vec<_> = rows.drain(..).map(|event| event.entry.event).collect();
            teams.push(Run::replay(&history).map_err(|_| LedgerError::InvalidEvent)?);
            Ok(())
        })
        .await?;
        teams.sort_by(|left, right| left.id().0.cmp(&right.id().0));
        Ok(teams)
    }

    /// Read the complete active seat set in one read-only snapshot.
    /// The seat projection and its placement Events identify candidates.
    /// Later Member credential and status reads validate the selected Team's history.
    /// Authentication is rechecked in the same transaction. The synchronous
    /// callback rechecks the server observation before the snapshot is released.
    /// No events, indexes or credentials are written.
    ///
    /// # Errors
    /// Returns a ledger, Worker credential or changed binding failure.
    pub async fn discover_member_seats(
        &self,
        binding: &SeatBinding,
        origin: &str,
        worker_digest: &[u8; 32],
        confirm: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Vec<ActiveMemberSeat>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let outcome = async {
            crate::workers::require_worker_on_connection(
                transaction.connection(),
                &binding.node_id,
                origin,
                worker_digest,
            )
            .await?;
            let mut seats = Vec::new();
            for seat in enrolled_seats::current_seats_at(&mut transaction.0, binding).await? {
                if &seat.binding() == binding {
                    seats.push(seat.into_member_placement(&mut transaction.0).await?.seat);
                }
            }
            confirm()?;
            seats.sort_by(|left, right| {
                (&left.run.0, &left.member.0).cmp(&(&right.run.0, &right.member.0))
            });
            Ok(seats)
        }
        .await;
        transaction.finish(outcome).await
    }

    /// Whether this deployment can verify a Member credential at issuance.
    #[must_use]
    pub const fn supports_member_credentials(&self) -> bool {
        true
    }

    /// Whether this deployment has a ledger that can persist Delivery receipts.
    #[must_use]
    pub const fn supports_delivery_receipts(&self) -> bool {
        true
    }

    /// Runs a bounded Member credential operation under the ledger writer lock.
    /// Supply the Run, sequence and Member placement from the same committed read.
    /// If the Run has advanced, confirm the placement Event and use the seat
    /// predicate to check that the Member still holds the eligible seat.
    /// Both callbacks must finish synchronously and must never access storage.
    ///
    /// # Errors
    /// Returns a changed seat, rejected Worker credential, or ledger failure.
    pub async fn with_member_credential_snapshot<T>(
        &self,
        (mut snapshot, sequence, (member, placement)): (Run, i64, (&MemberId, &str)),
        node: &str,
        origin: &str,
        worker_digest: &[u8; 32],
        seat_matches: impl FnOnce(&Run) -> bool + Send,
        issue: impl FnOnce() -> T + Send,
    ) -> Result<T, LedgerError> {
        let run = snapshot.id().clone();
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let outcome = async {
            crate::workers::require_worker(&mut transaction, node, origin, worker_digest).await?;
            let current = latest_run_sequence(transaction.connection(), &run).await?;
            let Some(current) = current.filter(|current| *current >= sequence) else {
                return Err(LedgerError::SeatBindingChanged);
            };
            if current > sequence {
                let seat =
                    enrolled_seats::current_member_seat(&mut transaction.0, &run, member).await?;
                match seat {
                    Some(seat) if seat.placement_event_id != placement => {
                        return Err(LedgerError::SeatBindingChanged);
                    }
                    Some(_) => {}
                    // Ended Teams can still authorize evidence for the last seat.
                    None => {
                        require_placement_event(&mut transaction, &run, member, placement).await?
                    }
                }
                let advanced =
                    advance_credential_snapshot(&mut transaction, &mut snapshot, sequence, current)
                        .await?;
                if !seat_matches(advanced.as_ref().unwrap_or(&snapshot)) {
                    return Err(LedgerError::SeatBindingChanged);
                }
            }
            Ok(issue())
        }
        .await;
        transaction.finish(outcome).await
    }

    /// Records one Worker deferral per Delivery, independent of caller command IDs.
    ///
    /// # Errors
    /// Returns a conflict for different evidence or an error if the ledger write fails.
    /// An unknown Delivery or one registered to another Node returns `None`.
    pub async fn append_worker_delivery_deferral(
        &self,
        delivery: &DeliveryId,
        worker: (&str, &str),
        reason: DeliveryDeferralReason,
        occurred_at: i64,
        non_submission: Option<DeliveryNonSubmissionReport<'_>>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<String>, LedgerError> {
        self.append_worker_deferral_with_credential(
            delivery,
            worker,
            reason,
            occurred_at,
            (non_submission, None, None),
            confirm_connection,
        )
        .await
        .map(|recorded| recorded.map(|(event, _)| event))
    }

    /// Records a deferral after revalidating the supplied Worker credential.
    ///
    /// # Errors
    /// Returns an error if authentication, validation, or the ledger write fails.
    pub async fn append_worker_deferral_with_credential(
        &self,
        delivery: &DeliveryId,
        worker: (&str, &str),
        reason: DeliveryDeferralReason,
        occurred_at: i64,
        (non_submission, credential, check_route): WorkerDeferralEvidence<'_>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<(String, Option<azami_formation::message::MessageEndpoint>)>, LedgerError>
    {
        let (node, generation) = worker;
        let admission_event_id = non_submission.and_then(|report| report.admission_event_id);
        // The caller's closure verifies the reporting connection. The evidence
        // belongs to the generation that admitted the input.
        let generation = non_submission
            .and_then(|report| report.admission_generation)
            .unwrap_or(generation);
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let outcome = async {
            if let Some((origin, digest)) = credential {
                crate::workers::require_worker(&mut transaction, node, origin, digest).await?;
            }
            let Some(run) = delivery_run_for_node(transaction.connection(), delivery, node).await?
            else {
                return Ok(None);
            };
            let event_id = format!("worker-delivery-deferral:{}", delivery.0);
            let reason = compatible_deferral_reason(&mut transaction, reason).await?;
            let details = match non_submission {
                Some(report) => {
                    Some(compatible_non_submission(&mut transaction, report.details).await?)
                }
                None => None,
            };
            let entry = NewLedgerEvent {
                event_id: event_id.clone(),
                occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(node.to_owned()),
                command_id: None,
                causation_id: Some(admission_event_id.unwrap_or(&delivery.0).to_owned()),
                event: RunEvent {
                    run: run.clone(),
                    transition: match non_submission.zip(details) {
                        Some((report, details))
                            if reason == DeliveryDeferralReason::NoEligibleNativeRoute =>
                        {
                            RunTransition::ConfirmDeliveryNoInput {
                                delivery: delivery.clone(),
                                generation: generation.to_owned(),
                                admission_event_id: report.admission_event_id.map(str::to_owned),
                                details,
                            }
                        }
                        Some(_) => return Err(LedgerError::InvalidCommand),
                        None => RunTransition::DeferDelivery {
                            delivery: delivery.clone(),
                            generation: Some(generation.to_owned()),
                            reason,
                        },
                    },
                },
            };
            let history = transaction.0.current_writer_history(&run).await?;
            let events = history.events();
            let confirm_admission = || {
                if let Some(id) = admission_event_id
                    && !exact_delivery_admission(events, delivery, node, generation, id)
                {
                    return Err(LedgerError::DeliveryTransition(
                        TransitionError::InvalidReceiptEvidence,
                    ));
                }
                Ok(())
            };
            let mut notice = None;
            if let Some(prior) = events.iter().find(|row| row.entry.event_id == event_id) {
                if !matching_delivery_retry(&prior.entry, &entry) {
                    if prior.entry.node_id.as_deref() == Some(node)
                        && same_worker_deferral_generation(
                            &prior.entry.event.transition,
                            delivery,
                            generation,
                        )
                        && (is_capacity_deferral(&entry.event.transition)
                            || is_capacity_deferral(&prior.entry.event.transition))
                    {
                        confirm_admission()?;
                        return Err(LedgerError::DeliveryTransition(
                            TransitionError::DeliveryOutcomeRecorded,
                        ));
                    }
                    return Err(LedgerError::CommandConflict);
                }
            } else {
                confirm_admission()?;
                let transition = &entry.event.transition;
                let kind = transition_fields(transition).0;
                require_active(
                    &mut transaction,
                    kind,
                    transition_schema_version(transition),
                )
                .await?;
                let mut projection = history.projection()?.clone();
                if let Some(report) =
                    non_submission.filter(|report| report.admission_event_id.is_none())
                {
                    require_delivery_route(
                        &projection,
                        delivery,
                        report.details.route.delivery_route(),
                        check_route,
                    )?;
                }
                projection
                    .apply(&entry.event)
                    .map_err(LedgerError::DeliveryTransition)?;
                append_worker_event_in_write(&mut transaction, &entry).await?;
                notice = messages::direct::register_task_failure(
                    &mut transaction,
                    &projection,
                    delivery,
                    false,
                )
                .await?;
            }
            confirm_connection()?;
            Ok(Some((event_id, notice)))
        }
        .await;
        transaction.finish(outcome).await
    }

    /// Consumes the sole input admission after verifying the saved Bind Event.
    ///
    /// # Errors
    /// Returns a typed rejection for a closed Assignment, a mismatched offer or
    /// binding, or any later attempt to admit this Delivery again.
    pub async fn append_delivery_input_admission(
        &self,
        delivery: &DeliveryId,
        node: &str,
        binding: DeliveryInputBinding<'_>,
        (lease_ms, grace_ms): (i64, i64),
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<String>, LedgerError> {
        self.append_delivery_input_with_credential(
            delivery,
            node,
            binding,
            (lease_ms, grace_ms),
            None,
            |_| confirm_connection(),
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
    }

    /// Admits fenced input after revalidating the supplied Worker credential.
    ///
    /// # Errors
    /// Returns an error if authentication, validation, or the ledger write fails.
    pub async fn append_delivery_input_with_credential(
        &self,
        delivery: &DeliveryId,
        node: &str,
        binding: DeliveryInputBinding<'_>,
        (lease_ms, grace_ms): (i64, i64),
        credential: Option<WorkerCredential<'_>>,
        confirm_connection: impl FnOnce(Option<&SeatBinding>) -> Result<(), LedgerError> + Send,
    ) -> Result<Option<CommittedDeliveryInput>, LedgerError> {
        self.append_delivery_input_with_guard(
            delivery,
            node,
            binding,
            (lease_ms, grace_ms),
            credential,
            |destination, _| async move {
                confirm_connection(destination.as_ref())?;
                Ok(None::<()>)
            },
        )
        .await
    }

    /// Hold the owned Node gate from the final admission comparison through COMMIT.
    ///
    /// # Errors
    /// Rejects invalid credentials, stale placement, and unavailable input.
    pub async fn append_delivery_input_with_guard<F, G>(
        &self,
        delivery: &DeliveryId,
        node: &str,
        binding: DeliveryInputBinding<'_>,
        (lease_ms, grace_ms): (i64, i64),
        credential: Option<WorkerCredential<'_>>,
        confirm_connection: impl FnOnce(Option<SeatBinding>, Option<[u8; 32]>) -> F + Send,
    ) -> Result<Option<CommittedDeliveryInput>, LedgerError>
    where
        F: Future<Output = Result<Option<G>, LedgerError>> + Send,
        G: Send + 'static,
    {
        let DeliveryInputBinding {
            generation,
            expected_session_id,
            bind_event_id,
        } = binding;
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let outcome = async {
            if let Some((origin, digest)) = credential {
                crate::workers::require_worker(&mut transaction, node, origin, digest).await?;
            }
            let Some(run) = delivery_run_for_node(transaction.connection(), delivery, node).await?
            else {
                return Ok(None);
            };
            if lease_ms <= 0 || grace_ms < 0 {
                return Err(LedgerError::InvalidCommand);
            }
            let history = transaction.0.current_writer_history(&run).await?;
            let holds = managed_restart::read_holds(
                &mut transaction,
                &run,
                managed_restart::HoldSubject::Session(expected_session_id),
            )
            .await?;
            let invalid_bind =
                || LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence);
            let bound = active_delivery_bind(history.events(), delivery)
                .filter(|bind| {
                    bind.event_id == bind_event_id && bind.node_id.as_deref() == Some(node)
                })
                .ok_or_else(invalid_bind)?;
            let RunTransition::BindDeliverySession { evidence, .. } = &bound.event.transition
            else {
                return Err(invalid_bind());
            };
            if evidence.session_id() != expected_session_id {
                return Err(invalid_bind());
            }
            let owned_revision = match evidence {
                DeliveryBindEvidence::NativeHook {
                    native_session_id: Some(_),
                    ..
                } => None,
                DeliveryBindEvidence::Owned {
                    revision_digest, ..
                } => Some(*revision_digest),
                DeliveryBindEvidence::NativeHook {
                    native_session_id: None,
                    ..
                } => return Err(invalid_bind()),
            };
            let owned = owned_revision.is_some();
            // An admission must not open until its definitive outcome is writable.
            require_active(
                &mut transaction,
                GatedEventKind::DeliveryInputNotSent.name(),
                if owned {
                    OWNED_DELIVERY_VERSION
                } else {
                    SCHEMA_VERSION
                },
            )
            .await?;
            let kind = GatedEventKind::DeliveryInputAdmitted.name();
            require_active(&mut transaction, kind, SCHEMA_VERSION).await?;
            let occurred_at = database_time_ms(&mut transaction).await?;
            let abandon_after_ms = occurred_at
                .checked_add(lease_ms)
                .and_then(|expires| expires.checked_add(grace_ms))
                // The database time rounds down to milliseconds. Keep the first whole
                // millisecond strictly past the lease even with zero grace.
                .and_then(|expires| expires.checked_add(1))
                .ok_or(LedgerError::InvalidCommand)?;
            let event_id = format!("delivery-input:{}", delivery.0);
            let entry = NewLedgerEvent {
                event_id: event_id.clone(),
                occurred_at,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(node.to_owned()),
                command_id: None,
                causation_id: Some(bind_event_id.to_owned()),
                event: RunEvent {
                    run,
                    transition: RunTransition::AdmitDeliveryInput {
                        delivery: delivery.clone(),
                        admission: DeliveryInputAdmission {
                            generation: generation.to_owned(),
                            expected_session_id: expected_session_id.to_owned(),
                            bind_event_id: bind_event_id.to_owned(),
                            abandon_after_ms,
                        },
                    },
                },
            };
            let mut projection = history.projection()?.clone();
            if owned && !projection.is_task_work_delivery(delivery) {
                return Err(invalid_bind());
            }
            managed_restart::reject_held_delivery(
                &mut transaction,
                &projection,
                history.events(),
                delivery,
                holds,
            )
            .await?;
            if projection.fenced_delivery_generation(delivery) != Some(generation) {
                return Err(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryOfferGenerationMismatch,
                ));
            }
            projection
                .apply(&entry.event)
                .map_err(LedgerError::DeliveryTransition)?;
            append_worker_event_in_write(&mut transaction, &entry).await?;
            let is_notice = projection.is_message_notice(delivery);
            let mut validity_ms = lease_ms;
            if is_notice {
                let deadline =
                    message_notices::admit(&mut transaction, delivery, occurred_at).await?;
                validity_ms = validity_ms.min(deadline.saturating_sub(occurred_at));
            }
            let validity_ms =
                u64::try_from(validity_ms).map_err(|_| LedgerError::InvalidCommand)?;
            // The writer excludes closure until commit. Decide admission while
            // the connection is still current, after any awaited ledger work.
            let guard = confirm_connection(
                if is_notice {
                    projection.message_notice_destination(delivery)
                } else {
                    projection.delivery_destination(delivery)
                }
                .cloned(),
                owned_revision,
            )
            .await?;
            if owned && guard.is_none() {
                return Err(invalid_bind());
            }
            Ok(Some((
                CommittedDeliveryInput {
                    event_id,
                    validity_ms,
                },
                guard,
            )))
        }
        .await;
        match outcome {
            Ok(Some((admission, Some(guard)))) => {
                self.complete_with_guard(transaction, guard, true)
                    .await
                    .map_err(|_| LedgerError::CommitUnknown)?;
                Ok(Some(admission))
            }
            other => {
                transaction
                    .finish(other.map(|value| value.map(|(admission, _)| admission)))
                    .await
            }
        }
    }

    /// Resolves a registered native Delivery reference digest.
    ///
    /// # Errors
    /// Returns a Ledger read failure.
    pub async fn delivery_for_reference(
        &self,
        digest: &[u8; 32],
    ) -> Result<Option<DeliveryId>, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let result = match read.connection() {
            LedgerConnection::Sqlite(c) => {
                sqlx::query_scalar::<_, String>(
                    "SELECT delivery_id FROM azami_delivery_references WHERE digest = $1",
                )
                .bind(digest.as_slice())
                .fetch_optional(c)
                .await
            }
            LedgerConnection::Postgres(c) => {
                sqlx::query_scalar::<_, String>(
                    "SELECT delivery_id FROM azami_delivery_references WHERE digest = $1",
                )
                .bind(digest.as_slice())
                .fetch_optional(c)
                .await
            }
        }
        .map(|value| value.map(DeliveryId))
        .map_err(|_| LedgerError::Read);
        read.finish(result).await
    }

    /// Find the Team owning a Delivery on the authenticated Node.
    ///
    /// # Errors
    /// Returns a Ledger read failure.
    pub async fn delivery_run_for_node(
        &self,
        delivery: &DeliveryId,
        node_id: &str,
    ) -> Result<Option<RunId>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = delivery_run_for_node(transaction.connection(), delivery, node_id).await;
        transaction.finish(result).await
    }

    /// Reads the last committed sequence for this Run without loading its Events.
    ///
    /// # Errors
    /// Returns an error if the Ledger cannot be read.
    pub async fn read_run_latest_sequence(&self, run: &RunId) -> Result<Option<i64>, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = latest_run_sequence(transaction.connection(), run).await;
        transaction.finish(result).await
    }

    /// Loads the events of one Run in ascending ledger sequence.
    ///
    /// # Errors
    ///
    /// Returns an error if reading is unsupported or fails, or if a stored
    /// event has unsupported or invalid lifecycle data.
    pub async fn read_run_events(&self, run: &RunId) -> Result<Vec<LedgerEvent>, LedgerError> {
        let result = match &self.pool {
            Pool::Sqlite(pool) => read(pool, run, i64::MIN, i64::MAX).await,
            Pool::Postgres(_) => {
                let mut transaction = self.begin_ledger_read().await?;
                let outcome =
                    read_run_events_through(transaction.connection(), run, i64::MAX).await;
                transaction.finish(outcome).await
            }
        };
        #[cfg(any(test, feature = "test-fixtures"))]
        if let Ok(events) = &result {
            crate::test_fixtures::record_run_event_read(events.len());
        }
        result
    }
}

async fn latest_run_sequence(
    connection: LedgerConnection<'_>,
    run: &RunId,
) -> Result<Option<i64>, LedgerError> {
    const SQL: &str = "SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = $1";
    match connection {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query_scalar(SQL)
                .bind(&run.0)
                .fetch_one(connection)
                .await
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query_scalar(SQL)
                .bind(&run.0)
                .fetch_one(connection)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

/// A durable input admission with a lease capped by any notice deadline.
#[derive(Debug, PartialEq, Eq)]
pub struct CommittedDeliveryInput {
    pub event_id: String,
    pub validity_ms: u64,
}

/// A fenced Delivery whose unchanged destination may accept a replacement offer.
#[derive(Debug)]
pub struct DeliveryReoffer {
    pub run: RunId,
    pub delivery: DeliveryId,
    pub destination: SeatBinding,
    previous_generation: String,
}

/// Committed recovery candidates seen in one subscription scan.
#[derive(Debug, Default)]
pub struct DeliveryRecoveryScan {
    pub through: i64,
    pub reoffers: Vec<DeliveryReoffer>,
    pub initial_observation_positions: Vec<i64>,
}

/// Result of rechecking a replacement offer under the Ledger writer.
#[derive(Debug, PartialEq, Eq)]
pub enum DeliveryReofferReservation {
    Reserved(Task),
    WaitingForEarlierTask,
    Obsolete,
}

impl Storage {
    /// Discover reoffers since the given watermark. Reuse the first scan's
    /// Team snapshots to locate Tasks waiting for an observation check.
    ///
    /// # Errors
    /// Returns an error when the ledger snapshot cannot be read.
    pub async fn scan_delivery_recovery(
        &self,
        node: &str,
        generation: &str,
        after: i64,
        skipped: &mut HashSet<RunId>,
    ) -> Result<DeliveryRecoveryScan, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = async {
            // Writers allocate and commit sequences under the same lock.
            // Read the watermark and candidates in one snapshot.
            const WATERMARK: &str = "SELECT COALESCE(MAX(sequence), 0) FROM azami_ledger_events";
            let through = match transaction.connection() {
                LedgerConnection::Sqlite(conn) => {
                    sqlx::query_scalar(WATERMARK).fetch_one(conn).await
                }
                LedgerConnection::Postgres(conn) => {
                    sqlx::query_scalar(WATERMARK).fetch_one(conn).await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            if through <= after {
                return Ok(DeliveryRecoveryScan { through: after, ..Default::default() });
            }
            let mut scan = DeliveryRecoveryScan { through, ..Default::default() };

            const RUNS: &str = "SELECT changed.run_id,
                       (SELECT MAX(latest.sequence) FROM azami_ledger_events AS latest
                        WHERE latest.run_id = changed.run_id)
                FROM (
                    SELECT DISTINCT run_id FROM azami_ledger_events
                    WHERE node_id = $1
                      AND event_type IN ($2, $3, 'delivery_successor_registered', 'delivery_rebound_registered')
                      AND sequence > $4
                ) AS changed
                WHERE NOT EXISTS (
                    SELECT 1 FROM azami_ledger_events AS ended
                    WHERE ended.run_id = changed.run_id AND ended.event_type = $5
                )
                ORDER BY changed.run_id";
            let registered = GatedEventKind::DeliveryRegistered.name();
            let reserved = GatedEventKind::DeliveryFencedOfferReserved.name();
            let ended = GatedEventKind::RunEnded.name();
            let runs = match transaction.connection() {
                LedgerConnection::Sqlite(conn) => {
                    sqlx::query_as::<_, (String, i64)>(RUNS)
                        .bind(node)
                        .bind(registered)
                        .bind(reserved)
                        .bind(after)
                        .bind(ended)
                        .fetch_all(conn)
                        .await
                }
                LedgerConnection::Postgres(conn) => {
                    sqlx::query_as::<_, (String, i64)>(RUNS)
                        .bind(node)
                        .bind(registered)
                        .bind(reserved)
                        .bind(after)
                        .bind(ended)
                        .fetch_all(conn)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            for (run, last_sequence) in runs {
                let run = RunId(run);
                // A Team already cached at this snapshot boundary needs no SQL.
                let history = self.writer_histories
                    .snapshot_with_optional_replay_slot(&mut transaction.0, &run, Some(last_sequence))
                    .await
                    .and_then(|history| history.ok_or(LedgerError::InvalidEvent));
                let Some(history) = delivery_scan_result(history, &run, skipped)? else { continue };
                let projection = history.projection()?;
                let mut seen = std::collections::HashSet::new();
                scan.reoffers.extend(
                    history
                        .events()
                        .after(after)
                        .filter_map(|row| {
                            let delivery = match &row.entry.event.transition {
                                RunTransition::RegisterDelivery { delivery, .. }
                                | RunTransition::RegisterDeliverySuccessor { delivery, .. }
                                | RunTransition::RegisterReboundDelivery { delivery, .. }
                                | RunTransition::ReserveFencedDeliveryOffer { delivery, .. } => delivery,
                                _ => return None,
                            };
                            // Every matching Event uses the same final projection.
                            if !seen.insert(delivery) {
                                return None;
                            }
                            if projection.is_cancellation_delivery(delivery) || projection.is_message_notice(delivery) { return None; }
                            if after == 0
                                && (projection.delivery_recovery_outcome(delivery).is_some()
                                    || (matches!(
                                        projection.delivery_deferral_reason(delivery),
                                        Some(DeliveryDeferralReason::ObservationUnavailable | DeliveryDeferralReason::WorkerQueueFull)
                                    ) && projection.fenced_delivery_generation(delivery).is_none()))
                                && projection.delivery_recovery_target(delivery).is_some_and(|destination| destination.node_id == node)
                            {
                                scan.initial_observation_positions.push(row.sequence.saturating_sub(1));
                            }
                            let (destination, previous) =
                                projection.delivery_reoffer_target_for(delivery, generation)?;
                            if destination.node_id != node {
                                return None;
                            }
                            delivery.0.strip_prefix("delivery:")?;
                            Some(DeliveryReoffer {
                                run: run.clone(),
                                delivery: delivery.clone(),
                                destination: destination.clone(),
                                previous_generation: previous.to_owned(),
                            })
                        }),
                );
            }
            Ok(scan)
        }
        .await;
        transaction.finish(result).await
    }

    /// Audit a paused generation against committed reservations under the
    /// ledger writer fence. Callers must prevent new reservations before
    /// entering and keep that pause through the retirement decision.
    ///
    /// # Errors
    /// Returns an error on an inactive required Event kind, loss of the
    /// caller's pause, or a ledger read/replay failure.
    pub async fn delivery_retirement_ready(
        &self,
        node: &str,
        generation: &str,
        confirm_paused: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<bool, LedgerError> {
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            require_active(
                &mut transaction,
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                FENCED_OFFER_VERSION,
            )
            .await?;
            const RUNS: &str = "SELECT DISTINCT run_id FROM azami_ledger_events
                WHERE node_id = $1 AND event_type IN ($2, $3)";
            let unfenced = GatedEventKind::DeliveryOfferReserved.name();
            let fenced = GatedEventKind::DeliveryFencedOfferReserved.name();
            let runs = match transaction.connection() {
                LedgerConnection::Sqlite(connection) => {
                    sqlx::query_scalar::<_, String>(RUNS)
                        .bind(node)
                        .bind(unfenced)
                        .bind(fenced)
                        .fetch_all(connection)
                        .await
                }
                LedgerConnection::Postgres(connection) => {
                    sqlx::query_scalar::<_, String>(RUNS)
                        .bind(node)
                        .bind(unfenced)
                        .bind(fenced)
                        .fetch_all(connection)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            for id in runs {
                let projection = load_reoffer_run(&mut transaction, &RunId(id)).await?;
                if !projection.delivery_retirement_ready(node, generation) {
                    return Ok(false);
                }
            }
            confirm_paused()?;
            Ok(true)
        }
        .await;
        transaction.finish(result).await
    }

    /// Check the replacement Event gate without taking the ledger writer lock.
    ///
    /// # Errors
    /// Returns an error if the reader cannot check the active Event version.
    pub async fn delivery_reoffer_event_active(&self) -> Result<bool, LedgerError> {
        let mut transaction = self.begin_ledger_read().await?;
        let result = ledger_event_is_active(
            transaction.connection(),
            GatedEventKind::DeliveryFencedOfferReserved.name(),
            FENCED_OFFER_VERSION,
        )
        .await;
        transaction.finish(result).await
    }

    /// Recheck a candidate under the writer lock and replace its input fence.
    /// The original Assignment is returned only after the new reservation commits.
    ///
    /// # Errors
    /// Returns an error when authentication, the observation check, or the
    /// ledger write fails, or the replacement Event version is inactive.
    pub async fn reserve_delivery_reoffer(
        &self,
        candidate: &DeliveryReoffer,
        generation: &str,
        credential: (&str, &[u8; 32]),
        order_probe: Option<azami_formation::WindowTaskProbe<'_>>,
        confirm_binding: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<DeliveryReofferReservation, LedgerError> {
        let mut transaction = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let node = &candidate.destination.node_id;
            crate::workers::require_worker(&mut transaction, node, credential.0, credential.1)
                .await?;
            require_active(
                &mut transaction,
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                FENCED_OFFER_VERSION,
            )
            .await?;
            let mut projection = load_reoffer_run(&mut transaction, &candidate.run).await?;
            let Some((destination, previous)) =
                projection.delivery_reoffer_target_for(&candidate.delivery, generation)
            else {
                return Ok(DeliveryReofferReservation::Obsolete);
            };
            if destination != &candidate.destination || previous != candidate.previous_generation {
                return Ok(DeliveryReofferReservation::Obsolete);
            }
            let order = azami_formation::WindowTaskOrder::Recovery(generation, order_probe);
            if projection.has_earlier_window_task(destination, Some(&candidate.delivery), order)
                || recovery::window_has_earlier_delivery(
                    &mut transaction.0,
                    &candidate.run,
                    destination,
                    projection.delivery_root(&candidate.delivery),
                    false,
                    order,
                    &mut HashMap::new(),
                )
                .await?
            {
                return Ok(DeliveryReofferReservation::WaitingForEarlierTask);
            }
            let previous = previous.to_owned();
            let task = projection
                .delivery_binding(&candidate.delivery)
                .and_then(|(id, _)| projection.task(id))
                .ok_or(LedgerError::InvalidEvent)?
                .task()
                .clone();
            append_replacement_offer(
                &mut transaction,
                &mut projection,
                candidate.delivery.clone(),
                node,
                generation.to_owned(),
                previous,
            )
            .await?;
            confirm_binding()?;
            Ok(DeliveryReofferReservation::Reserved(task))
        }
        .await;
        transaction.finish(result).await
    }
}

fn exact_delivery_admission(
    rows: HistoryEvents<'_>,
    delivery: &DeliveryId,
    node: &str,
    generation: &str,
    id: &str,
) -> bool {
    rows.iter().any(|row| {
        row.entry.event_id == id
            && row.entry.node_id.as_deref() == Some(node)
            && matches!(&row.entry.event.transition,
                RunTransition::AdmitDeliveryInput { delivery: admitted, admission }
                    if admitted == delivery && admission.generation == generation)
    })
}

async fn register_delivery_reference(
    connection: LedgerConnection<'_>,
    digest: &[u8; 32],
    delivery: &DeliveryId,
    command: &str,
) -> Result<(), LedgerError> {
    const SQL: &str = "INSERT INTO azami_delivery_references (digest, delivery_id, bind_command_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (digest) DO UPDATE SET bind_command_id = excluded.bind_command_id
        WHERE azami_delivery_references.delivery_id = excluded.delivery_id
          AND azami_delivery_references.bind_command_id = excluded.bind_command_id
        RETURNING delivery_id";
    let result = match connection {
        LedgerConnection::Sqlite(c) => {
            sqlx::query_scalar::<_, String>(SQL)
                .bind(digest.as_slice())
                .bind(&delivery.0)
                .bind(command)
                .fetch_optional(c)
                .await
        }
        LedgerConnection::Postgres(c) => {
            sqlx::query_scalar::<_, String>(SQL)
                .bind(digest.as_slice())
                .bind(&delivery.0)
                .bind(command)
                .fetch_optional(c)
                .await
        }
    }
    .map_err(|_| LedgerError::Write)?;
    result
        .map(|_| ())
        .ok_or(LedgerError::DeliveryReferenceConflict)
}

fn active_delivery_bind<'a>(
    rows: HistoryEvents<'a>,
    delivery: &DeliveryId,
) -> Option<&'a NewLedgerEvent> {
    rows.iter().rev()
        .take_while(|row| !matches!(&row.entry.event.transition,
            RunTransition::ReserveFencedDeliveryOffer { delivery: reserved, .. } if reserved == delivery))
        .find(|row| matches!(&row.entry.event.transition,
            RunTransition::BindDeliverySession { delivery: bound, .. } if bound == delivery))
        .map(|row| &row.entry)
}

async fn validate_receipt_admission(
    transaction: &mut LedgerWriteTx,
    rows: HistoryEvents<'_>,
    entry: &NewLedgerEvent,
    require_input_admission: bool,
) -> Result<(), LedgerError> {
    let RunTransition::RecordDeliveryReceipt {
        delivery,
        hook_evidence,
        owned_evidence,
        ..
    } = &entry.event.transition
    else {
        return Err(LedgerError::InvalidCommand);
    };
    let invalid_evidence = |reason: &'static str| {
        tracing::warn!(
            event = "delivery_receipt_rejected",
            stage = "input_admission",
            reason,
            delivery_id = %delivery.0,
        );
        LedgerError::DeliveryTransition(TransitionError::InvalidReceiptEvidence)
    };
    if let Some(proof) = owned_evidence {
        let bind = active_delivery_bind(rows, delivery)
            .ok_or_else(|| invalid_evidence("active_bind_missing"))?;
        let RunTransition::BindDeliverySession {
            evidence: DeliveryBindEvidence::Owned { session_id, .. },
            ..
        } = &bind.event.transition
        else {
            return Err(invalid_evidence("bind_kind_mismatch"));
        };
        if hook_evidence.is_some()
            || proof.session_id != *session_id
            || proof.bind_event_id != bind.event_id
            || bind.node_id.is_none()
            || entry.node_id != bind.node_id
            || !rows.iter().any(|row| {
                row.entry.event_id == proof.admission_event_id
                    && row.entry.node_id == bind.node_id
                    && matches!(&row.entry.event.transition,
                        RunTransition::AdmitDeliveryInput { delivery: admitted, admission }
                            if admitted == delivery
                                && admission.bind_event_id == proof.bind_event_id
                                && admission.expected_session_id == proof.session_id
                                && admission.generation == proof.admission_generation)
            })
        {
            return Err(invalid_evidence("admission_evidence_mismatch"));
        }
        return Ok(());
    }
    if require_input_admission && hook_evidence.is_none() {
        return Err(invalid_evidence("hook_evidence_required"));
    }
    let has_hook_evidence = hook_evidence.is_some();
    // Match the active Bind independent of the ID form in the receipt request.
    // A reference for a retired Bind grants no authority over a replacement Bind.
    let Some(bind) = active_delivery_bind(rows, delivery) else {
        return if has_hook_evidence {
            Err(invalid_evidence("active_bind_missing"))
        } else {
            Ok(())
        };
    };
    let RunTransition::BindDeliverySession {
        evidence:
            DeliveryBindEvidence::NativeHook {
                session_id,
                token_digest,
                ..
            },
        ..
    } = &bind.event.transition
    else {
        return Err(invalid_evidence("bind_kind_mismatch"));
    };
    const SQL: &str = "SELECT EXISTS (SELECT 1 FROM azami_delivery_references
        WHERE digest = $1 AND delivery_id = $2 AND bind_command_id = $3)";
    let registered = if !has_hook_evidence && let Some(command) = &bind.command_id {
        match transaction.connection() {
            LedgerConnection::Sqlite(connection) => {
                sqlx::query_scalar::<_, bool>(SQL)
                    .bind(token_digest.as_slice())
                    .bind(&delivery.0)
                    .bind(command)
                    .fetch_one(connection)
                    .await
            }
            LedgerConnection::Postgres(connection) => {
                sqlx::query_scalar::<_, bool>(SQL)
                    .bind(token_digest.as_slice())
                    .bind(&delivery.0)
                    .bind(command)
                    .fetch_one(connection)
                    .await
            }
        }
        .map_err(|_| LedgerError::Read)?
    } else {
        false
    };
    if !(registered || has_hook_evidence) {
        return Ok(());
    }

    // Abandonment resolves the input fence but leaves the original admission
    // available for validating evidence. The domain checks the outcome and
    // matches the hook against the bound native session and token digest.
    if entry.node_id.is_some()
        && entry.node_id == bind.node_id
        && rows.iter().any(|row| {
            row.entry.node_id == bind.node_id
                && matches!(&row.entry.event.transition, RunTransition::AdmitDeliveryInput {
                    delivery: admitted, admission,
                } if admitted == delivery && admission.bind_event_id == bind.event_id
                    && admission.expected_session_id == *session_id)
        })
    {
        Ok(())
    } else {
        Err(invalid_evidence("admission_evidence_mismatch"))
    }
}

async fn delivery_run_for_node(
    connection: LedgerConnection<'_>,
    delivery: &DeliveryId,
    node_id: &str,
) -> Result<Option<RunId>, LedgerError> {
    const DESTINATION_RUN: &str = "SELECT run_id FROM azami_ledger_events
        WHERE event_id = $1 AND (event_type = $2 OR event_type = 'delivery_successor_registered' OR event_type = 'delivery_rebound_registered' OR event_type = 'cancellation_notice_registered' OR event_type IN ('message_notice_registered', 'message_notice_rebound')) AND node_id = $3";
    let kind = GatedEventKind::DeliveryRegistered.name();
    match connection {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query_scalar::<_, String>(DESTINATION_RUN)
                .bind(&delivery.0)
                .bind(kind)
                .bind(node_id)
                .fetch_optional(connection)
                .await
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query_scalar::<_, String>(DESTINATION_RUN)
                .bind(&delivery.0)
                .bind(kind)
                .bind(node_id)
                .fetch_optional(connection)
                .await
        }
    }
    .map(|run| run.map(RunId))
    .map_err(|_| LedgerError::Read)
}

fn requires_lifecycle_actor(transition: &RunTransition) -> bool {
    is_seating_event(transition)
        || matches!(
            transition,
            RunTransition::End
                | RunTransition::TeamRenamed { .. }
                | RunTransition::MemberRebound { .. }
                | RunTransition::AbandonDeliveryInput { .. }
                | RunTransition::CancelTask { .. }
                | RunTransition::RegisterCancellationNotice { .. }
                | RunTransition::RecordOperatorMessage { .. }
        )
}

fn member_attribution_conflicts(transition: &RunTransition, recorded: Option<&str>) -> bool {
    transition
        .acting_member()
        .zip(recorded)
        .is_some_and(|(acting_member, recorded)| acting_member.0 != recorded)
}

fn delivery_envelope_matches(
    transition: &RunTransition,
    event_id: &str,
    node_id: Option<&str>,
    occurred_at: i64,
    source_at: Option<i64>,
) -> bool {
    match transition {
        RunTransition::RegisterDelivery {
            delivery,
            destination,
            ..
        } => event_id == delivery.0 && node_id == Some(destination.node_id.as_str()),
        RunTransition::RegisterCancellationNotice {
            delivery,
            destination,
            ..
        } => delivery.0 == event_id && destination.as_ref().map(|d| d.node_id.as_str()) == node_id,
        RunTransition::RegisterDeliverySuccessor { delivery, .. } => {
            event_id == delivery.0 && node_id.is_some()
        }
        RunTransition::RegisterReboundDelivery {
            delivery,
            destination,
            ..
        }
        | RunTransition::RebindMessageNotice {
            delivery,
            destination,
            ..
        } => event_id == delivery.0 && node_id == Some(destination.node_id.as_str()),
        RunTransition::RecordDeliveryRecovery { .. } => node_id.is_some(),
        RunTransition::RecordDeliveryReceipt { receipt, .. } => {
            receipt.event_id == event_id
                && receipt.occurred_at == occurred_at
                && receipt.source_at == source_at
                && node_id.is_some()
        }
        RunTransition::BindDeliverySession { .. }
        | RunTransition::ReserveDeliveryOffer { .. }
        | RunTransition::ReserveFencedDeliveryOffer { .. }
        | RunTransition::AdmitDeliveryInput { .. }
        | RunTransition::ConfirmDeliveryNoInput { .. }
        | RunTransition::DeferDelivery { .. } => node_id.is_some(),
        _ => true,
    }
}

fn is_capacity_deferral(transition: &RunTransition) -> bool {
    matches!(
        transition,
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::WorkerAtCapacity,
            ..
        }
    )
}

fn same_worker_deferral_generation(
    transition: &RunTransition,
    delivery: &DeliveryId,
    generation: &str,
) -> bool {
    match transition {
        RunTransition::DeferDelivery {
            delivery: recorded_delivery,
            generation: Some(recorded_generation),
            ..
        }
        | RunTransition::ConfirmDeliveryNoInput {
            delivery: recorded_delivery,
            generation: recorded_generation,
            ..
        } => recorded_delivery == delivery && recorded_generation == generation,
        _ => false,
    }
}

fn matching_delivery_retry(recorded: &NewLedgerEvent, retry: &NewLedgerEvent) -> bool {
    match (&recorded.event.transition, &retry.event.transition) {
        (
            RunTransition::RecordDeliveryReceipt {
                delivery,
                receipt,
                hook_evidence,
                owned_evidence,
            },
            RunTransition::RecordDeliveryReceipt {
                delivery: retry_delivery,
                receipt: retry_receipt,
                hook_evidence: retry_evidence,
                owned_evidence: retry_owned_evidence,
            },
        ) => {
            recorded.node_id == retry.node_id
                && delivery == retry_delivery
                && receipt.stage == retry_receipt.stage
                && receipt.source == retry_receipt.source
                && receipt.source_at == retry_receipt.source_at
                && owned_evidence == retry_owned_evidence
                && hook_evidence == retry_evidence
        }
        (
            RunTransition::DeferDelivery {
                delivery,
                generation,
                reason,
            },
            RunTransition::DeferDelivery {
                delivery: retry_delivery,
                generation: retry_generation,
                reason: retry_reason,
            },
        ) => {
            recorded.node_id == retry.node_id
                && delivery == retry_delivery
                && (reason == retry_reason
                    || (reason.has_detail() != retry_reason.has_detail()
                        && reason.without_detail() == retry_reason.without_detail()))
                && if *reason == DeliveryDeferralReason::WorkerAtCapacity {
                    generation == retry_generation
                } else {
                    generation.is_some() == retry_generation.is_some()
                }
        }
        (
            RunTransition::AbandonDeliveryInput {
                delivery, reason, ..
            },
            RunTransition::AbandonDeliveryInput {
                delivery: retry_delivery,
                reason: retry_reason,
                ..
            },
        ) => delivery == retry_delivery && reason == retry_reason,
        (
            RunTransition::BindDeliverySession { .. }
            | RunTransition::RegisterDelivery { .. }
            | RunTransition::ConfirmDeliveryNoInput { .. },
            _,
        ) => recorded.node_id == retry.node_id && recorded.event == retry.event,
        _ => recorded.event == retry.event,
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum PayloadSizeEvent {
    DeliveryDeferred {
        delivery: String,
        generation: Option<String>,
        reason: PayloadSizeReason,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum PayloadSizeReason {
    PayloadTooLarge,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct DetailedDeferralEvent {
    delivery: String,
    generation: Option<String>,
    reason: DeliveryDeferralReason,
}

async fn compatible_deferral_reason(
    transaction: &mut LedgerWriteTx,
    reason: DeliveryDeferralReason,
) -> Result<DeliveryDeferralReason, LedgerError> {
    let (kind, version, fallback) = if reason.has_detail() {
        (
            GatedEventKind::DeliveryDeferred,
            if reason == DeliveryDeferralReason::CodexThreadMissing {
                CODEX_THREAD_DEFERRAL_VERSION
            } else {
                DETAILED_DEFERRAL_VERSION
            },
            reason.without_detail(),
        )
    } else {
        return Ok(reason);
    };
    match require_active(transaction, kind.name(), version).await {
        Ok(()) => Ok(reason),
        Err(LedgerError::EventKindUnavailable) => Ok(fallback),
        Err(error) => Err(error),
    }
}

/// Keep the base reason until every reader supports the specific one.
async fn compatible_non_submission(
    transaction: &mut LedgerWriteTx,
    details: azami_formation::DeliveryNonSubmission,
) -> Result<azami_formation::DeliveryNonSubmission, LedgerError> {
    use azami_formation::{DeliveryNonSubmission, DeliveryNonSubmissionReason as Reason};
    if details.reason != Reason::NoticeExpired {
        return Ok(details);
    }
    let kind = GatedEventKind::DeliveryInputNotSent.name();
    match require_active(transaction, kind, NOTICE_EXPIRY_VERSION).await {
        Ok(()) => Ok(details),
        Err(LedgerError::EventKindUnavailable) => Ok(DeliveryNonSubmission {
            reason: Reason::DeadlineExpired,
            ..details
        }),
        Err(error) => Err(error),
    }
}

async fn append(
    connection: LedgerConnection<'_>,
    entry: &NewLedgerEvent,
    actor: Option<&SeatingActor>,
    content: Option<&ReportContent<'_>>,
    seating_intent: Option<&[u8; 32]>,
) -> Result<i64, LedgerError> {
    let transition = &entry.event.transition;
    let server_input_expiry =
        actor.is_none() && matches!(transition, RunTransition::AbandonDeliveryInput { .. });
    if server_input_expiry {
        input_expiry::validate_envelope(entry)?;
    } else if requires_lifecycle_actor(transition) != actor.is_some() {
        return Err(LedgerError::InvalidEvent);
    }
    if let RunTransition::MemberRebound {
        destination,
        administrator_recovery: true,
        ..
    } = transition
        && !matches!(actor, Some(SeatingActor::EnrolledWorker { node_id }) if node_id == &destination.node_id)
    {
        return Err(LedgerError::InvalidEvent);
    }
    if let RunTransition::RecordOperatorMessage { operator_id } = transition
        && actor
            != Some(&SeatingActor::Operator {
                operator_id: operator_id.clone(),
            })
    {
        return Err(LedgerError::InvalidEvent);
    }
    if !delivery_envelope_matches(
        transition,
        &entry.event_id,
        entry.node_id.as_deref(),
        entry.occurred_at,
        entry.source_at,
    ) {
        return Err(LedgerError::InvalidEvent);
    }
    let (kind, task) = transition_fields(transition);
    let (actor_kind, operator_id, member, role, session_id) = match actor {
        Some(SeatingActor::EnrolledWorker { node_id })
            if entry.node_id.as_ref() == Some(node_id)
                && matches!(transition, RunTransition::MemberRebound { .. }) =>
        {
            (Some("enrolled_worker_continuation"), None, None, None, None)
        }
        Some(SeatingActor::EnrolledWorker { node_id })
            if entry.node_id.as_ref() == Some(node_id) =>
        {
            (Some("enrolled_worker_create"), None, None, None, None)
        }
        Some(SeatingActor::EnrolledWorker { .. }) => return Err(LedgerError::InvalidEvent),
        Some(SeatingActor::Operator { operator_id }) => (
            Some("operator"),
            Some(operator_id.as_str()),
            None,
            None,
            None,
        ),
        Some(SeatingActor::Member {
            member,
            role,
            session_id,
        }) => (
            Some("member"),
            None,
            Some(member.0.as_str()),
            Some(role.0.as_str()),
            Some(session_id.as_str()),
        ),
        None => (
            None,
            None,
            entry.actor.member.as_ref().map(|id| id.0.as_str()),
            entry.actor.role.as_ref().map(|id| id.0.as_str()),
            entry.actor.session_id.as_deref(),
        ),
    };
    let facts = match transition {
        RunTransition::DeferDelivery {
            delivery,
            generation,
            reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
        } => cancellation::encode_unsupported(delivery, generation),
        RunTransition::RegisterCancellationNotice { .. } => cancellation::encode(transition),
        RunTransition::RegisterMessageNotice { .. } => message_notices::encode(transition),
        RunTransition::RecordOperatorMessage { .. } => Ok("{}".to_owned()),
        RunTransition::RetryMessageNotice { .. } => message_notices::encode_retry(transition),
        RunTransition::RegisterDeliverySuccessor { .. }
        | RunTransition::RegisterReboundDelivery { .. }
        | RunTransition::RebindMessageNotice { .. }
        | RunTransition::RecordDeliveryRecovery { .. } => recovery::encode(transition),
        RunTransition::DeferDelivery {
            delivery,
            generation,
            reason: DeliveryDeferralReason::PayloadTooLarge,
        } => serde_json::to_string(&PayloadSizeEvent::DeliveryDeferred {
            delivery: delivery.0.clone(),
            generation: generation.clone(),
            reason: PayloadSizeReason::PayloadTooLarge,
        }),
        RunTransition::DeferDelivery {
            delivery,
            generation,
            reason,
        } if reason.has_detail() => serde_json::to_string(&DetailedDeferralEvent {
            delivery: delivery.0.clone(),
            generation: generation.clone(),
            reason: *reason,
        }),
        _ => v1::encode(transition),
    }
    .map_err(|_| LedgerError::Write)?;
    let (version, data) = match (content, seating_intent) {
        (Some(content), None) => (report_content::VERSION, content.encode(&facts)?),
        (None, Some(digest)) => (
            seating::INTENT_VERSION,
            seating::encode_intent(&facts, digest)?,
        ),
        (None, None) => (event_envelope_version(transition, actor_kind), facts),
        (Some(_), Some(_)) => return Err(LedgerError::InvalidEvent),
    };
    write_secrets::validate(entry, [operator_id, member, role, session_id], &data)?;
    const INSERT: &str = "INSERT INTO azami_ledger_events (
            event_id, run_id, assignment_id, event_type, schema_version, occurred_at, source_at,
            actor_member_id, actor_role_id, actor_session_id, node_id, command_id, causation_id, transition,
            actor_kind, actor_operator_id
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
        RETURNING sequence";
    macro_rules! insert {
        ($connection:expr) => {{
            sqlx::query_scalar(INSERT)
                .bind(&entry.event_id)
                .bind(&entry.event.run.0)
                .bind(task.map(|id| id.0.as_str()))
                .bind(kind)
                .bind(version)
                .bind(entry.occurred_at)
                .bind(entry.source_at)
                .bind(member)
                .bind(role)
                .bind(session_id)
                .bind(entry.node_id.as_deref())
                .bind(entry.command_id.as_deref())
                .bind(entry.causation_id.as_deref())
                .bind(&data)
                .bind(actor_kind)
                .bind(operator_id)
                .fetch_one($connection)
                .await
                .map_err(|error| {
                    if error.as_database_error().is_some_and(|error| {
                        error.constraint() == Some("azami_team_name_conflict")
                            || error.message() == "azami_team_name_conflict"
                    }) {
                        LedgerError::TeamNameConflict
                    } else {
                        LedgerError::Write
                    }
                })
        }};
    }

    let mut connection = connection;
    if let RunTransition::ChangeSeat(change) = transition
        && change
            .target_binding()
            .is_some_and(SeatBinding::awaiting_session)
    {
        let kind = GatedEventKind::MemberSessionAttached.name();
        let active = match &mut connection {
            LedgerConnection::Sqlite(conn) => {
                ledger_event_is_active(LedgerConnection::Sqlite(conn), kind, SCHEMA_VERSION).await?
            }
            LedgerConnection::Postgres(conn) => {
                ledger_event_is_active(LedgerConnection::Postgres(conn), kind, SCHEMA_VERSION)
                    .await?
            }
        };
        if !active {
            return Err(LedgerError::EventKindUnavailable);
        }
    }
    let sequence = match &mut connection {
        LedgerConnection::Sqlite(connection) => insert!(&mut **connection),
        LedgerConnection::Postgres(connection) => insert!(&mut **connection),
    }?;
    if let RunTransition::ChangeSeat(change) = transition
        && let Some((_, member, binding)) = change.placement()
        && binding.awaiting_session()
        && let Some(window) = &binding.window_id
    {
        enrolled_seats::record_window(
            connection,
            &entry.event.run,
            member,
            &entry.event_id,
            window,
        )
        .await?;
    }
    Ok(sequence)
}

/// Append a validated Worker event while retaining the caller's writer lock.
/// The caller must check its transition, authorization and event version.
pub(crate) async fn append_worker_event_in_write(
    tx: &mut LedgerWriteTx,
    event: &NewLedgerEvent,
) -> Result<i64, LedgerError> {
    append(tx.connection(), event, None, None, None).await
}

/// Seeds unkeyed history for an existing Team in a disposable Ledger.
///
/// # Errors
/// Returns an error if an Event is keyed or cannot be appended.
#[cfg(any(test, feature = "test-fixtures"))]
pub async fn seed_unkeyed_operator_history(
    storage: &Storage,
    operator: &str,
    entries: &[NewLedgerEvent],
) -> Result<(), LedgerError> {
    if entries.iter().any(|entry| entry.command_id.is_some()) {
        return Err(LedgerError::InvalidCommand);
    }
    let actor = SeatingActor::Operator {
        operator_id: operator.into(),
    };
    let mut tx = ledger_write!(storage).await?;
    let outcome = async {
        for entry in entries {
            let provenance = requires_lifecycle_actor(&entry.event.transition).then_some(&actor);
            append(tx.connection(), entry, provenance, None, None).await?;
        }
        Ok(())
    }
    .await;
    tx.finish(outcome).await
}

#[derive(FromRow)]
struct CommandRange {
    run_id: String,
    first_sequence: i64,
    last_sequence: i64,
}

async fn recorded_range(
    connection: LedgerConnection<'_>,
    command: &str,
) -> Result<Option<CommandRange>, LedgerError> {
    const RECORDED: &str =
        "SELECT run_id, first_sequence, last_sequence FROM azami_ledger_command_results
         WHERE command_id = $1";
    const EXISTS: &str = "SELECT EXISTS (SELECT 1 FROM azami_ledger_events WHERE command_id = $1)";

    macro_rules! lookup {
        ($connection:expr) => {{
            let recorded = sqlx::query_as(RECORDED)
                .bind(command)
                .fetch_optional(&mut *$connection)
                .await
                .map_err(|_| LedgerError::Read)?;
            if recorded.is_none()
                && sqlx::query_scalar(EXISTS)
                    .bind(command)
                    .fetch_one($connection)
                    .await
                    .map_err(|_| LedgerError::Read)?
            {
                return Err(LedgerError::CommandConflict);
            }
            Ok(recorded)
        }};
    }

    match connection {
        LedgerConnection::Sqlite(connection) => lookup!(connection),
        LedgerConnection::Postgres(connection) => lookup!(connection),
    }
}

type WorkerCredential<'a> = (&'a str, &'a [u8; 32]);
type WorkerDeferralEvidence<'a> = (
    Option<DeliveryNonSubmissionReport<'a>>,
    Option<WorkerCredential<'a>>,
    Option<DeliveryRouteCheck<'a>>,
);

type InputLeaseCheck<'a> = &'a (dyn Fn(i64, i64, i64) -> Result<(), LedgerError> + Sync);
type CloseLeaseCheck<'a> =
    &'a (dyn Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync);

type ReserveTaskOffer<'a> = dyn FnMut(&SeatBinding, Option<&str>) -> Result<(String, bool), DeliveryDeferralReason>
    + Send
    + 'a;

/// Server evidence for ordering and tracking a Task's fenced publication.
#[derive(Clone, Copy, Default)]
pub struct TaskOfferChecks<'a> {
    pub order_probe: Option<azami_formation::WindowTaskProbe<'a>>,
    /// Set when a transaction is about to commit a new input fence.
    pub fence_commit: Option<&'a AtomicBool>,
}

struct DeliveryReservation<'a> {
    reserve: &'a mut ReserveTaskOffer<'a>,
    checks: TaskOfferChecks<'a>,
}

/// Classify the transaction's original Delivery destination using Server evidence.
pub type DeliveryRouteCheck<'a> =
    &'a (dyn Fn(&SeatBinding) -> Result<DeliveryRoute, LedgerError> + Sync);

fn require_delivery_route(
    projection: &Run,
    delivery: &DeliveryId,
    expected: DeliveryRoute,
    check: Option<DeliveryRouteCheck<'_>>,
) -> Result<(), LedgerError> {
    let binding =
        projection
            .delivery_destination(delivery)
            .ok_or(LedgerError::DeliveryTransition(
                TransitionError::UnknownDelivery,
            ))?;
    let actual = match check {
        Some(check) => check(binding)?,
        None => DeliveryRoute::Native,
    };
    if actual == expected {
        Ok(())
    } else {
        Err(LedgerError::DeliveryTransition(
            TransitionError::InvalidReceiptEvidence,
        ))
    }
}

enum CommandWrite<'a> {
    Regular,
    WorkerEvidence {
        generation: Option<&'a str>,
        credential: Option<WorkerCredential<'a>>,
        require_input_admission: bool,
        register_reference: bool,
        check_route: Option<DeliveryRouteCheck<'a>>,
        socket_process: Option<&'a str>,
    },
    Seating(SeatingPreconditions<'a>),
    BoundMember {
        expected: &'a SeatBinding,
        content: Option<ReportContent<'a>>,
        reserve_delivery: Option<DeliveryReservation<'a>>,
        close_lease: Option<CloseLeaseCheck<'a>>,
    },
    End {
        actor: &'a SeatingActor,
        expected: Option<&'a SeatBinding>,
        confirm_lease: Option<InputLeaseCheck<'a>>,

        notice: Option<ClosingNotice<'a>>,
    },
}

impl<'a> CommandWrite<'a> {
    fn seating_intent(&self) -> Option<[u8; 32]> {
        match self {
            Self::Seating(preconditions) => preconditions.intent_digest,
            _ => None,
        }
    }

    fn actor(&self) -> Option<&'a SeatingActor> {
        match self {
            Self::Seating(preconditions) => Some(preconditions.actor),
            Self::End { actor, .. } => Some(actor),
            Self::Regular | Self::WorkerEvidence { .. } | Self::BoundMember { .. } => None,
        }
    }

    fn lease_check(&self) -> Option<InputLeaseCheck<'a>> {
        match self {
            Self::End { confirm_lease, .. } => *confirm_lease,
            _ => None,
        }
    }

    fn reserves_delivery(&self) -> bool {
        matches!(
            self,
            Self::BoundMember {
                reserve_delivery: Some(_),
                ..
            }
        )
    }

    fn take_delivery_reservation(&mut self) -> Option<DeliveryReservation<'a>> {
        match self {
            Self::BoundMember {
                reserve_delivery, ..
            } => reserve_delivery.take(),
            _ => None,
        }
    }

    fn take_content(&mut self) -> Option<ReportContent<'a>> {
        match self {
            Self::BoundMember { content, .. } => content.take(),
            _ => None,
        }
    }
}

fn require_member_binding(
    run: &Run,
    member: Option<&MemberId>,
    role: Option<&RoleId>,
    session: Option<&str>,
    expected: &SeatBinding,
) -> Result<(), LedgerError> {
    if run.is_ended() {
        return Err(LedgerError::RunEnded);
    }
    let Some((member, role)) = member.zip(role) else {
        return Err(LedgerError::SeatBindingChanged);
    };
    if expected.session_id.is_empty()
        || run.occupant(role) != Some(member)
        || run.seat_binding(member) != Some(expected)
        || session != Some(expected.session_id.as_str())
    {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}

fn apply_command_event(run: &mut Run, entry: &NewLedgerEvent) -> Result<(), LedgerError> {
    run.apply(&entry.event).map_err(|error| match error {
        TransitionError::RunEnded => LedgerError::RunEnded,
        TransitionError::RunHasOpenTasks => LedgerError::RunHasOpenTasks,
        TransitionError::DeliveryInputNotUnresolved
        | TransitionError::DeliveryInputLeaseActive { .. }
        | TransitionError::DeliveryInputReasonRequired
        | TransitionError::UnknownDelivery
            if matches!(
                &entry.event.transition,
                RunTransition::AbandonDeliveryInput { .. }
            ) =>
        {
            LedgerError::DeliveryTransition(error)
        }
        TransitionError::DeliveryInputUnresolved { .. } => LedgerError::DeliveryTransition(error),
        TransitionError::CoordinatorRequired
            if matches!(
                entry.event.transition,
                RunTransition::IssueTask { .. } | RunTransition::CloseTask { .. }
            ) =>
        {
            LedgerError::RunActorRequired
        }
        TransitionError::AssigneeRequired | TransitionError::UnknownTask
            if matches!(entry.event.transition, RunTransition::RecordReport { .. }) =>
        {
            LedgerError::RunActorRequired
        }
        TransitionError::CancellationReasonRequired => LedgerError::InvalidCommand,
        TransitionError::TaskClosed
            if matches!(entry.event.transition, RunTransition::RecordReport { .. }) =>
        {
            LedgerError::TaskClosure(error)
        }
        TransitionError::UnknownTask
        | TransitionError::TaskClosed
        | TransitionError::ResultRequired
            if matches!(
                entry.event.transition,
                RunTransition::CloseTask { .. } | RunTransition::CancelTask { .. }
            ) =>
        {
            LedgerError::TaskClosure(error)
        }
        _ => LedgerError::InvalidEvent,
    })
}

fn validate_end_actor(
    run: &Run,
    actor: &SeatingActor,
    expected: Option<&SeatBinding>,
) -> Result<(), LedgerError> {
    if run.is_ended() {
        return Err(LedgerError::RunEnded);
    }
    if let (
        SeatingActor::Member {
            member,
            role,
            session_id,
        },
        Some(expected),
    ) = (actor, expected)
    {
        require_member_binding(run, Some(member), Some(role), Some(session_id), expected)?;
    }
    if !run.can_manage_seating(actor) {
        return Err(LedgerError::RunActorRequired);
    }
    Ok(())
}

fn apply_single(mut run: Run, entry: &NewLedgerEvent) -> Result<Run, LedgerError> {
    apply_command_event(&mut run, entry)?;
    Ok(run)
}

async fn validate_unkeyed_legacy_transition(
    transaction: &mut LedgerWriteTx,
    entry: &NewLedgerEvent,
) -> Result<(), LedgerError> {
    // Legacy imports can copy individual facts without a replayable Run.
    // Only Runs with an input admission need the additional check.
    if run_contains_event(
        transaction.connection(),
        &entry.event.run,
        GatedEventKind::DeliveryInputAdmitted,
    )
    .await?
    {
        let events: Vec<_> =
            read_run_events_through(transaction.connection(), &entry.event.run, i64::MAX)
                .await?
                .into_iter()
                .map(|row| row.entry.event)
                .collect();
        let run = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
        if member_attribution_conflicts(
            &entry.event.transition,
            entry.actor.member.as_ref().map(|member| member.0.as_str()),
        ) {
            return Err(LedgerError::InvalidEvent);
        }
        apply_single(run, entry)?;
    }
    Ok(())
}

async fn run_contains_event(
    connection: LedgerConnection<'_>,
    run: &RunId,
    kind: GatedEventKind,
) -> Result<bool, LedgerError> {
    const QUERY: &str =
        "SELECT EXISTS (SELECT 1 FROM azami_ledger_events WHERE run_id = $1 AND event_type = $2)";
    match connection {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query_scalar(QUERY)
                .bind(&run.0)
                .bind(kind.name())
                .fetch_one(connection)
                .await
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query_scalar(QUERY)
                .bind(&run.0)
                .bind(kind.name())
                .fetch_one(connection)
                .await
        }
    }
    .map_err(|_| LedgerError::Read)
}

async fn append_command(
    storage: &Storage,
    entries: &[NewLedgerEvent],
    write: CommandWrite<'_>,
    confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
) -> Result<LedgerCommandResult, LedgerError> {
    append_command_with_admission(storage, entries, write, confirm_connection, None, None).await
}

async fn append_command_with_admission(
    storage: &Storage,
    entries: &[NewLedgerEvent],
    write: CommandWrite<'_>,
    confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    admission: Option<MemberWriteAdmission<'_>>,
    confirm_seating_commit: Option<SeatingCommitCheck<'_>>,
) -> Result<LedgerCommandResult, LedgerError> {
    append_command_with_notification(
        storage,
        entries,
        write,
        confirm_connection,
        admission,
        confirm_seating_commit,
    )
    .await
    .map(|(result, _)| result)
}

async fn append_command_with_notification(
    storage: &Storage,
    entries: &[NewLedgerEvent],
    write: CommandWrite<'_>,
    confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    admission: Option<MemberWriteAdmission<'_>>,
    confirm_seating_commit: Option<SeatingCommitCheck<'_>>,
) -> Result<(LedgerCommandResult, Option<bool>), LedgerError> {
    if entries.iter().any(|entry| {
        matches!(
            entry.event.transition,
            RunTransition::AdmitDeliveryInput { .. } | RunTransition::ConfirmDeliveryNoInput { .. }
        )
    }) {
        return Err(LedgerError::InvalidCommand);
    }
    let first = entries.first().ok_or(LedgerError::InvalidCommand)?;
    let command = first
        .command_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .ok_or(LedgerError::InvalidCommand)?;
    let run = &first.event.run;
    let actor = write.actor();
    if entries.iter().any(|entry| {
        entry.command_id.as_deref() != Some(command)
            || &entry.event.run != run
            || requires_lifecycle_actor(&entry.event.transition) != actor.is_some()
    }) {
        return Err(LedgerError::InvalidCommand);
    }

    let fence_commit = match &write {
        CommandWrite::BoundMember {
            reserve_delivery: Some(reservation),
            ..
        } => reservation.checks.fence_commit,
        _ => None,
    };
    // Serialize command lookup, validation, and insertion with every ledger writer.
    let mut transaction = crate::ledger::ledger_write!(storage).await?;
    let mut commit_guard = None;
    let mut seating_guard = None;
    let outcome = async {
        let mut admitted_history = None;
        if let Some(admission) = &admission {
            if matches!(write, CommandWrite::Seating(_))
                || (matches!(write, CommandWrite::BoundMember { .. })
                    && first.actor.expected_placement_event.is_none()
                    && matches!(
                        first.event.transition,
                        RunTransition::IssueTask { .. }
                            | RunTransition::RecordReport { .. }
                            | RunTransition::CloseTask { .. }
                    ))
            {
                // Only reuse history inside this writer, before it appends any Events.
                let placements = Box::pin(member_entry::read_member_placements_inspecting(
                    &mut transaction.0,
                    admission.query,
                    admission.credential,
                    false,
                    |team, history, _, _| {
                        if team.id() == run
                            && let member_entry::PlacementHistory::Streamed(rows) = history
                        {
                            admitted_history =
                                Some((Box::new(team.into_owned()), std::mem::take(rows)));
                        }
                    },
                ))
                .await?;
                (admission.consume)(&placements)?;
            } else {
                admit_member_write_in_transaction(&mut transaction, admission).await?;
            }
        }
        let notice = match &write {
            CommandWrite::Seating(preconditions) => preconditions.notice,
            _ => None,
        };
        let result = Box::pin(append_in_transaction(
            &mut transaction,
            entries,
            first,
            command,
            write,
            admitted_history,
        ))
        .await?;
        if !matches!(
            &result,
            CommandAppend::TaskReplay {
                reoffer: Err(_),
                ..
            }
        ) {
            confirm_connection()?;
        }
        if let Some(admission) = &admission {
            if let Some(gate) = &admission.commit_gate {
                #[cfg(feature = "test-fixtures")]
                storage.wait_before_owned_gate().await;
                let guard = gate.clone().lock_owned().await;
                (admission.confirm_live)()?;
                commit_guard = Some(guard);
            } else {
                (admission.confirm_live)()?;
            }
        }
        if let Some(check) = confirm_seating_commit
            && matches!(
                result,
                CommandAppend::Recorded {
                    replayed: false,
                    ..
                }
            )
        {
            seating_guard = Some(check.await?);
        }
        if let (
            Some(render),
            CommandAppend::Recorded {
                result: recorded,
                replayed: false,
                ..
            },
        ) = (notice, &result)
        {
            messages::try_formation_notices(
                &mut transaction,
                command,
                &recorded.projection,
                render(&recorded.projection, entries),
            )
            .await?;
        }
        Ok(result)
    }
    .await;

    let wakes_delivery = matches!(
        first.event.transition,
        RunTransition::IssueTask { .. } | RunTransition::RecordReport { .. }
    );
    let inject_ack_loss = |committed: bool| {
        #[cfg(feature = "test-fixtures")]
        if committed {
            return storage
                .lose_prepared_commit_ack
                .swap(false, std::sync::atomic::Ordering::AcqRel);
        }
        let _ = committed;
        false
    };
    // Mark only a new fence, once all checks have passed and before handing
    // COMMIT to either this request or the task holding its admission guard.
    if let Some(fence_commit) = fence_commit
        && match &outcome {
            Ok(CommandAppend::TaskReplay {
                reoffer: Ok(true), ..
            }) => true,
            Ok(CommandAppend::Recorded {
                result,
                replayed: false,
                ..
            }) => result
                .projection
                .fenced_delivery_generation(&DeliveryId(format!("delivery:{command}")))
                .is_some(),
            _ => false,
        }
    {
        fence_commit.store(true, Ordering::Release);
    }

    let outcome = match outcome {
        Ok(CommandAppend::TaskReplay {
            mut recorded,
            reoffer,
        }) => {
            let wrote_offer = reoffer.as_ref().is_ok_and(|wrote| *wrote);
            let completion = transaction.finish(reoffer).await;
            recorded.delivery_reoffer_error =
                if wrote_offer && (completion.is_err() || inject_ack_loss(true)) {
                    Some(LedgerError::CommitUnknown)
                } else {
                    completion.err()
                };
            if let Some(admission) = admission {
                (admission.record_outcome)(MemberWriteOutcome::Replayed);
            }
            return Ok((recorded, None));
        }
        Ok(CommandAppend::Recorded {
            result,
            replayed,
            report_notification_waiting,
        }) => Ok(((result, report_notification_waiting), replayed)),
        Err(error) => Err(error),
    };
    if let Some(admission) = admission {
        let commit = outcome.is_ok();
        let completion = if let Some(guard) = commit_guard {
            storage
                .complete_with_guard(transaction, guard, commit)
                .await
        } else {
            transaction.0.complete(commit).await
        };
        #[cfg(feature = "test-fixtures")]
        let completion = if completion.is_ok()
            && inject_ack_loss(outcome.as_ref().is_ok_and(|(_, replayed)| !replayed))
        {
            Err(LedgerError::Write)
        } else {
            completion
        };
        let (result, status) = match (wakes_delivery, outcome, completion) {
            (true, Ok(((result, _), _)), Err(_)) => (
                Err(LedgerError::DeliveryCommitUnknown(Box::new(
                    result.projection,
                ))),
                MemberWriteOutcome::CommitUnknown,
            ),
            (_, outcome, completion) => prepared_completion(outcome, completion),
        };
        (admission.record_outcome)(status);
        result
    } else if let Some(guard) = seating_guard {
        let commit = outcome.is_ok();
        let completion = storage
            .complete_with_guard(transaction, guard, commit)
            .await;
        prepared_completion(outcome, completion).0
    } else {
        match outcome {
            Ok((outcome, _)) if wakes_delivery => {
                if transaction.0.complete(true).await.is_err() {
                    return Err(LedgerError::DeliveryCommitUnknown(Box::new(
                        outcome.0.projection,
                    )));
                }
                Ok(outcome)
            }
            other => transaction.finish(other.map(|(result, _)| result)).await,
        }
    }
}

impl Storage {
    #[cfg(feature = "test-fixtures")]
    async fn wait_before_owned_gate(&self) {
        let pause = self
            .pause_owned_before_gate
            .lock()
            .expect("owned gate fixture")
            .take();
        if let Some((reached, resume)) = pause {
            let _ = reached.send(());
            let _ = resume.await;
        }
    }

    /// Inspect the physical Result body and the recorded sequence range for a fixture.
    ///
    /// # Errors
    /// Returns a ledger read error.
    #[cfg(feature = "test-fixtures")]
    #[doc(hidden)]
    pub async fn fixture_result_body_and_range(
        &self,
        body: &str,
        command: &str,
    ) -> Result<(i64, Option<(i64, i64)>), LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let result = async {
            const COUNT: &str = "SELECT COUNT(*) FROM azami_report_content WHERE body = $1";
            let bodies = match read.connection() {
                LedgerConnection::Sqlite(connection) => {
                    sqlx::query_scalar(COUNT)
                        .bind(body)
                        .fetch_one(connection)
                        .await
                }
                LedgerConnection::Postgres(connection) => {
                    sqlx::query_scalar(COUNT)
                        .bind(body)
                        .fetch_one(connection)
                        .await
                }
            }
            .map_err(|_| LedgerError::Read)?;
            let range = recorded_range(read.connection(), command)
                .await?
                .map(|range| (range.first_sequence, range.last_sequence));
            Ok((bodies, range))
        }
        .await;
        read.finish(result).await
    }

    /// Read the persisted body keyed by the Report Event sequence.
    ///
    /// # Errors
    /// Returns a ledger read error.
    #[cfg(feature = "test-fixtures")]
    #[doc(hidden)]
    pub async fn fixture_report_body_at(
        &self,
        run: &RunId,
        sequence: i64,
    ) -> Result<Option<String>, LedgerError> {
        let mut read = self.begin_ledger_read().await?;
        let result = report_content::read_bodies(read.connection(), run, &[sequence], i64::MIN)
            .await
            .map(|mut bodies| bodies.remove(&sequence));
        read.finish(result).await
    }

    async fn complete_with_guard<G: Send + 'static>(
        &self,
        transaction: LedgerWriteTx,
        guard: G,
        commit: bool,
    ) -> Result<(), LedgerError> {
        // Keep authorization until SQL completion even when the caller goes away.
        #[cfg(feature = "test-fixtures")]
        let pause = self
            .pause_owned_commit
            .lock()
            .expect("owned commit fixture")
            .take();
        tokio::spawn(async move {
            let _guard = guard;
            let completion = transaction.0.complete(commit).await;
            #[cfg(feature = "test-fixtures")]
            if let Some((complete, resume)) = pause {
                let _ = complete.send(());
                let _ = resume.await;
            }
            completion
        })
        .await
        .unwrap_or(Err(LedgerError::Write))
    }
}

fn prepared_completion<T>(
    outcome: Result<(T, bool), LedgerError>,
    completion: Result<(), LedgerError>,
) -> (Result<T, LedgerError>, MemberWriteOutcome) {
    let status = match (&outcome, &completion) {
        (Ok((_, true)), Ok(())) => MemberWriteOutcome::Replayed,
        (Ok((_, false)), Ok(())) => MemberWriteOutcome::Committed,
        (Err(_), Ok(())) => MemberWriteOutcome::RolledBack,
        (Ok(_), Err(_)) => MemberWriteOutcome::CommitUnknown,
        (Err(_), Err(_)) => MemberWriteOutcome::RollbackUnconfirmed,
    };
    let result = if status == MemberWriteOutcome::CommitUnknown {
        Err(LedgerError::CommitUnknown)
    } else {
        completion.and(outcome.map(|(result, _)| result))
    };
    (result, status)
}

async fn require_placement_event(
    transaction: &mut LedgerWriteTx,
    run: &RunId,
    member: &MemberId,
    expected: &str,
) -> Result<(), LedgerError> {
    let history = transaction.0.current_writer_history(run).await?;
    if member_entry::placement_event_id_in(history.events(), member) != Some(expected) {
        return Err(LedgerError::SeatBindingChanged);
    }
    Ok(())
}

async fn append_in_transaction(
    transaction: &mut LedgerWriteTx,
    entries: &[NewLedgerEvent],
    first: &NewLedgerEvent,
    command: &str,
    mut write: CommandWrite<'_>,
    admitted_history: Option<(Box<Run>, Vec<LedgerEvent>)>,
) -> Result<CommandAppend, LedgerError> {
    if entries.iter().any(|entry| {
        matches!(
            entry.event.transition,
            RunTransition::RecordMessage { .. } | RunTransition::RecordOperatorMessage { .. }
        )
    }) {
        return Err(LedgerError::InvalidCommand);
    }
    let run = &first.event.run;
    let content = write.take_content();
    let actor = write.actor();
    if let CommandWrite::Seating(SeatingPreconditions {
        derived_team_credential: Some((origin, digest)),
        ..
    }) = &write
    {
        let node = first
            .node_id
            .as_deref()
            .ok_or(LedgerError::WorkerCredentialRejected)?;
        crate::workers::require_worker(transaction, node, origin, digest).await?;
    }
    if let Some(expected) = &first.actor.expected_placement_event {
        let member = match actor {
            Some(SeatingActor::Member { member, .. }) => member,
            Some(_) => return Err(LedgerError::RunActorRequired),
            None => first
                .actor
                .member
                .as_ref()
                .ok_or(LedgerError::RunActorRequired)?,
        };
        let source = match &first.event.transition {
            RunTransition::StartWithSeating {
                source_run: Some(source),
                ..
            } => source,
            _ => run,
        };
        require_placement_event(transaction, source, member, expected).await?;
    }
    let formation_order = matches!(write, CommandWrite::Seating(_))
        && !matches!(first.event.transition, RunTransition::RolesAdded { .. });
    let intent_digest = write.seating_intent();
    if let CommandWrite::WorkerEvidence {
        credential: Some((origin, digest)),
        ..
    } = &write
    {
        let node = first
            .node_id
            .as_deref()
            .ok_or(LedgerError::WorkerCredentialRejected)?;
        crate::workers::require_worker(transaction, node, origin, digest).await?;
        let delivery = match &first.event.transition {
            RunTransition::BindDeliverySession { delivery, .. }
            | RunTransition::RecordDeliveryReceipt { delivery, .. } => delivery,
            _ => return Err(LedgerError::InvalidCommand),
        };
        if delivery_run_for_node(transaction.connection(), delivery, node)
            .await?
            .as_ref()
            != Some(run)
        {
            return Err(LedgerError::DeliveryTransition(
                TransitionError::InvalidDeliveryDestination,
            ));
        }
    }
    let bind_projection = if let RunTransition::BindDeliverySession {
        delivery, evidence, ..
    } = &first.event.transition
    {
        if matches!(
            &write,
            CommandWrite::WorkerEvidence {
                register_reference: true,
                ..
            }
        ) {
            let DeliveryBindEvidence::NativeHook { token_digest, .. } = evidence else {
                return Err(LedgerError::InvalidCommand);
            };
            register_delivery_reference(transaction.connection(), token_digest, delivery, command)
                .await?;
        }
        let history = transaction.0.current_writer_history(run).await?;
        let holds = managed_restart::read_holds(
            transaction,
            run,
            managed_restart::HoldSubject::Session(evidence.session_id()),
        )
        .await?;
        let projection = history.projection()?.clone();
        managed_restart::reject_held_delivery(
            transaction,
            &projection,
            history.events(),
            delivery,
            holds,
        )
        .await?;
        if let Some(current) = projection.fenced_delivery_generation(delivery)
            && !matches!(&write, CommandWrite::WorkerEvidence { generation: Some(generation), .. } if *generation == current)
        {
            return Err(LedgerError::DeliveryTransition(
                TransitionError::DeliveryOfferGenerationMismatch,
            ));
        }
        if let Some((attempt, _)) = projection.message_notice_attempt(delivery)
            && !projection
                .fenced_delivery_generation(delivery)
                .is_some_and(|generation| {
                    command == format!("worker-bind:{}:{generation}:{attempt}", delivery.0)
                })
        {
            return Err(LedgerError::DeliveryTransition(
                TransitionError::DeliveryOfferGenerationMismatch,
            ));
        }
        Some(projection)
    } else {
        None
    };
    if let Some(range) = recorded_range(transaction.connection(), command).await? {
        if let CommandWrite::BoundMember { expected, .. } = &write
            && matches!(first.event.transition, RunTransition::CloseTask { .. })
        {
            let history = transaction.0.current_writer_history(run).await?;
            require_member_binding(
                history.projection()?,
                first.actor.member.as_ref(),
                first.actor.role.as_ref(),
                first.actor.session_id.as_deref(),
                expected,
            )?;
        }
        let mut replay = replay_result(
            transaction,
            command,
            entries,
            &mut write,
            content.as_ref(),
            range,
        )
        .await?;
        if let CommandWrite::BoundMember {
            expected,
            reserve_delivery: Some(reserve),
            ..
        } = write
        {
            let reoffer = reoffer_unadmitted_delivery(
                transaction,
                first,
                command,
                expected,
                reserve,
                &mut replay.projection,
            )
            .await;
            return Ok(CommandAppend::TaskReplay {
                recorded: replay,
                reoffer,
            });
        }
        return Ok(CommandAppend::Recorded {
            result: replay,
            replayed: true,
            report_notification_waiting: None,
        });
    }

    // A matching retry of a legacy SQLite report can contain NUL. New bodies
    // must be storable on both backends.
    if let Some(content) = &content {
        content.validate_for_insert()?;
    }

    let mut adjusted;
    let entries = match &first.event.transition {
        RunTransition::AbandonDeliveryInput { .. } => {
            let now = database_time_ms(transaction).await?;
            adjusted = first.clone();
            adjusted.occurred_at = now;
            if let RunTransition::AbandonDeliveryInput { checked_at_ms, .. } =
                &mut adjusted.event.transition
            {
                *checked_at_ms = now;
            }
            std::slice::from_ref(&adjusted)
        }
        RunTransition::RecordDeliveryReceipt { .. } if entries.len() == 1 => {
            let ended =
                run_contains_event(transaction.connection(), run, GatedEventKind::RunEnded).await?;
            adjusted = first.clone();
            if let RunTransition::RecordDeliveryReceipt { receipt, .. } =
                &mut adjusted.event.transition
            {
                receipt.after_run_end = ended;
            }
            std::slice::from_ref(&adjusted)
        }
        _ => entries,
    };
    if entries.iter().any(|entry| {
        let recorded_member = match actor {
            Some(SeatingActor::Member { member, .. }) => Some(member.0.as_str()),
            Some(SeatingActor::Operator { .. } | SeatingActor::EnrolledWorker { .. }) => None,
            None => entry.actor.member.as_ref().map(|member| member.0.as_str()),
        };
        if let RunTransition::SeatingHandover { by, .. } = &entry.event.transition {
            return by.as_ref().map(|member| member.0.as_str()) != recorded_member;
        }
        member_attribution_conflicts(&entry.event.transition, recorded_member)
    }) {
        return Err(LedgerError::InvalidEvent);
    }

    let mut kinds = std::collections::HashSet::new();
    for entry in entries {
        let (kind, _) = transition_fields(&entry.event.transition);
        let version = if content.as_ref().is_some() {
            report_content::VERSION
        } else if intent_digest.is_some()
            && matches!(
                entry.event.transition,
                RunTransition::SeatingPlanApplied { .. }
            )
        {
            seating::INTENT_VERSION
        } else {
            transition_schema_version(&entry.event.transition)
        };
        if is_gated(kind, version) && kinds.insert((kind, version)) {
            require_active(transaction, kind, version).await?;
        }
    }

    let reserve_delivery = write.take_delivery_reservation();
    let mut projected_entries = Cow::Borrowed(entries);
    let (check_delivery_route, socket_process) = match &write {
        CommandWrite::WorkerEvidence {
            check_route,
            socket_process,
            ..
        } => (*check_route, *socket_process),
        _ => (None, None),
    };
    let mut seating_windows = HashMap::new();
    let mut projection = match (entries, bind_projection) {
        ([entry], Some(projection)) => apply_delivery_event(projection, &entry.event)?,
        _ => {
            project_command(
                transaction,
                &mut projected_entries,
                write,
                reserve_delivery.is_some(),
                admitted_history,
                &mut seating_windows,
            )
            .await?
        }
    };
    let entries = projected_entries.as_ref();
    let first = &entries[0];
    for entry in entries {
        if let RunTransition::RecordDeliveryReceipt {
            delivery, receipt, ..
        } = &entry.event.transition
        {
            let destination = projection.delivery_destination(delivery).ok_or(
                LedgerError::DeliveryTransition(TransitionError::UnknownDelivery),
            )?;
            if entry.node_id.as_deref() != Some(destination.node_id.as_str()) {
                return Err(LedgerError::DeliveryTransition(
                    TransitionError::InvalidReceiptEvidence,
                ));
            }
            if receipt.source == azami_formation::DeliveryReceiptSource::Worker {
                require_delivery_route(
                    &projection,
                    delivery,
                    DeliveryRoute::Native,
                    check_delivery_route,
                )?;
                if let Some(process) = socket_process
                    && !projection.is_cancellation_delivery(delivery)
                    && let Some((task, _)) = projection.delivery_binding(delivery)
                    && let Some(coordinator) =
                        projection.occupant(&projection.start_facts().definition.coordinator)
                    && projection.delivery_receipts(delivery).len() == 1
                {
                    messages::direct::socket_start::remember(
                        transaction,
                        &delivery.0,
                        &destination.node_id,
                        process,
                        Some((&run.0, &task.0, &coordinator.0)),
                    )
                    .await
                    .map_err(|_| LedgerError::Write)?;
                }
            }
            if receipt.stage == azami_formation::DeliveryReceiptStage::TurnStarted {
                messages::direct::socket_start::suppress(transaction, &delivery.0)
                    .await
                    .map_err(|_| LedgerError::Write)?;
            }
        }
    }
    let delivery_events = if let Some(reserve) = reserve_delivery {
        Some(
            command_delivery::prepare_task_delivery(
                transaction,
                first,
                command,
                &mut projection,
                reserve,
                &mut kinds,
            )
            .await?,
        )
    } else {
        None
    };

    let cancellation_event =
        command_delivery::prepare_task_cancellation(transaction, first, command, &mut projection)
            .await?;

    let coordinator = &projection.start_facts().definition.coordinator;
    let moves_coordinator = entries.iter().any(|entry| {
        match &entry.event.transition {
            RunTransition::ChangeSeat(change) => change.ordering_role() == coordinator
                || matches!(change, SeatingChange::Reseat { destination, .. } if destination == coordinator),
            _ => false,
        }
    }) && matches!(first.event.transition, RunTransition::SeatingPlanApplied { .. });
    let ordered_entries = if formation_order {
        in_formation_order(entries, &projection)
    } else {
        entries.iter().collect()
    };
    let mut sequences = Vec::with_capacity(ordered_entries.len());
    let mut report_notification_waiting = None;
    for entry in ordered_entries
        .into_iter()
        .chain(delivery_events.iter().flatten())
        .chain(cancellation_event.iter())
    {
        let intent = intent_digest.as_ref().filter(|_| {
            matches!(
                entry.event.transition,
                RunTransition::SeatingPlanApplied { .. }
            )
        });
        let sequence = append(
            transaction.connection(),
            entry,
            actor,
            content.as_ref(),
            intent,
        )
        .await?;
        if let RunTransition::IssueTask { task, .. } = &entry.event.transition
            && let Some([registration, _]) = &delivery_events
            && let RunTransition::RegisterDelivery {
                delivery,
                destination,
                ..
            } = &registration.event.transition
            && destination.awaiting_session()
        {
            messages::direct::first_input::register(transaction, run, task, delivery, sequence)
                .await
                .map_err(|_| LedgerError::Write)?;
        }
        if let Some(window) = seating_windows.remove(&entry.event_id)
            && let RunTransition::ChangeSeat(change) = &entry.event.transition
            && let Some((_, member, _)) = change.placement()
        {
            messages::direct::record_seating_window(
                transaction,
                run,
                member,
                &entry.event_id,
                &window,
            )
            .await?;
        }
        if let Some(content) = content.as_ref() {
            content
                .insert_in_connection(transaction.connection(), sequence)
                .await?;
            if let RunTransition::RecordReport { report, .. } = &entry.event.transition {
                let coordinator =
                    projection.occupant(&projection.start_facts().definition.coordinator);
                if let Some(coordinator) = coordinator {
                    messages::direct::register_report(
                        transaction,
                        run,
                        coordinator,
                        report,
                        sequence,
                    )
                    .await?;
                }
                report_notification_waiting = Some(coordinator.is_some());
            }
        }
        sequences.push(sequence);
    }
    if let Some([_, outcome]) = &delivery_events
        && let RunTransition::DeferDelivery { delivery, .. } = &outcome.event.transition
    {
        messages::direct::register_task_failure(transaction, &projection, delivery, false).await?;
    }
    for entry in entries {
        if let RunTransition::ChangeSeat(change) = &entry.event.transition {
            let member = match change {
                SeatingChange::Vacate { member, .. } | SeatingChange::Reseat { member, .. } => {
                    member
                }
                SeatingChange::Transfer { outgoing, .. } => outgoing,
                SeatingChange::Add { .. } => continue,
            };
            let window = projection
                .seat_binding(member)
                .and_then(|binding| binding.window_id.as_deref());
            messages::direct::record_moved_message_notices(transaction, run, Some(member), window)
                .await?;
        }
    }
    if matches!(first.event.transition, RunTransition::End) {
        messages::direct::record_moved_message_notices(transaction, run, None, None).await?;
    }
    if moves_coordinator {
        messages::direct::retarget_coordinator_deliveries(transaction, &projection).await?;
    }
    record_command_range(transaction.connection(), command, run, &sequences).await?;
    Ok(CommandAppend::Recorded {
        result: LedgerCommandResult {
            sequences,
            projection,
            delivery_reoffer_error: None,
        },
        replayed: false,
        report_notification_waiting,
    })
}

async fn record_command_range(
    connection: LedgerConnection<'_>,
    command: &str,
    run: &RunId,
    sequences: &[i64],
) -> Result<(), LedgerError> {
    const INSERT: &str = "INSERT INTO azami_ledger_command_results
         (command_id, run_id, first_sequence, last_sequence) VALUES ($1, $2, $3, $4)";
    match connection {
        LedgerConnection::Sqlite(connection) => sqlx::query(INSERT)
            .bind(command)
            .bind(&run.0)
            .bind(sequences.first())
            .bind(sequences.last())
            .execute(connection)
            .await
            .map(|_| ()),
        LedgerConnection::Postgres(connection) => sqlx::query(INSERT)
            .bind(command)
            .bind(&run.0)
            .bind(sequences.first())
            .bind(sequences.last())
            .execute(connection)
            .await
            .map(|_| ()),
    }
    .map_err(|_| LedgerError::Write)
}

fn apply_delivery_event(mut projection: Run, event: &RunEvent) -> Result<Run, LedgerError> {
    projection
        .apply(event)
        .inspect_err(|error| {
            if matches!(error, TransitionError::InvalidReceiptEvidence)
                && let RunTransition::RecordDeliveryReceipt { delivery, .. } = &event.transition
            {
                tracing::warn!(
                    event = "delivery_receipt_rejected",
                    stage = "ledger_binding",
                    reason = "invalid_receipt_evidence",
                    delivery_id = %delivery.0,
                );
            }
        })
        .map_err(LedgerError::DeliveryTransition)?;
    Ok(projection)
}

async fn project_command(
    transaction: &mut LedgerWriteTx,
    entries: &mut Cow<'_, [NewLedgerEvent]>,
    write: CommandWrite<'_>,
    task_delivery: bool,
    admitted_history: Option<(Box<Run>, Vec<LedgerEvent>)>,
    seating_windows: &mut HashMap<String, String>,
) -> Result<Run, LedgerError> {
    let run = &entries[0].event.run;
    let cached;
    let admitted_rows;
    let (rows, projection) = if let Some((projection, rows)) = admitted_history {
        admitted_rows = rows;
        (HistoryEvents::from_slice(&admitted_rows), Some(*projection))
    } else {
        cached = match transaction.0.previously_read_writer_history(run) {
            Some(cached) => cached,
            None => transaction.0.current_writer_history(run).await?,
        };
        (cached.events(), cached.run.as_deref().cloned())
    };
    if task_delivery && let RunTransition::IssueTask { by, task } = &entries[0].event.transition {
        let current = projection.as_ref().ok_or(LedgerError::InvalidEvent)?;
        if current.occupant(&current.start_facts().definition.coordinator) != Some(by) {
            return Err(LedgerError::RunActorRequired);
        }
        let member =
            current
                .select_seated_member(&task.member.0)
                .ok_or(LedgerError::DeliveryTransition(
                    TransitionError::MemberNotSeated,
                ))?;
        // Resolve against the same writer snapshot used to apply the command.
        if member != &task.member
            && let RunTransition::IssueTask { task, .. } = &mut entries.to_mut()[0].event.transition
        {
            task.member = member.clone();
        }
    }
    let first = &entries[0];
    let run = &first.event.run;
    if matches!(
        &first.event.transition,
        RunTransition::RecordDeliveryReceipt { .. }
    ) {
        let require_input_admission = matches!(
            &write,
            CommandWrite::WorkerEvidence {
                require_input_admission: true,
                ..
            }
        );
        validate_receipt_admission(transaction, rows, first, require_input_admission).await?;
    }
    let admissions = match (&write, &first.event.transition) {
        (
            CommandWrite::BoundMember {
                close_lease: Some(_),
                ..
            },
            RunTransition::CloseTask { .. },
        ) => rows
            .iter()
            .filter_map(|row| match &row.entry.event.transition {
                RunTransition::AdmitDeliveryInput {
                    delivery,
                    admission,
                } => Some((
                    delivery.clone(),
                    (row.entry.occurred_at, admission.abandon_after_ms),
                )),
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>(),
        _ => Default::default(),
    };
    let lease = match (write.lease_check(), &first.event.transition) {
        (
            Some(check),
            RunTransition::AbandonDeliveryInput {
                delivery,
                checked_at_ms,
                ..
            },
        ) => rows
            .iter()
            .find_map(|row| match &row.entry.event.transition {
                RunTransition::AdmitDeliveryInput {
                    delivery: id,
                    admission,
                } if id == delivery => Some((
                    check,
                    row.entry.occurred_at,
                    admission.abandon_after_ms,
                    *checked_at_ms,
                )),
                _ => None,
            }),
        _ => None,
    };
    if let RunTransition::IssueTask { by, task } = &first.event.transition
        && let Some(current) = projection.as_ref()
        && current.occupant(&current.start_facts().definition.coordinator) == Some(by)
    {
        let holds = managed_restart::read_holds(
            transaction,
            run,
            managed_restart::HoldSubject::Member(&task.member),
        )
        .await?;
        managed_restart::reject_held_seat(transaction, current, rows, &task.member, holds).await?;
    }
    if entries.len() == 1
        && matches!(
            first.event.transition,
            RunTransition::SeatMember { .. }
                | RunTransition::RecordDeliveryReceipt { .. }
                | RunTransition::DeferDelivery { .. }
        )
    {
        let projection = projection.ok_or(LedgerError::InvalidEvent)?;
        return apply_delivery_event(projection, &first.event);
    }
    match write {
        CommandWrite::BoundMember {
            expected,
            close_lease,
            ..
        } => {
            let mut projection = projection.ok_or(LedgerError::InvalidEvent)?;
            require_member_binding(
                &projection,
                first.actor.member.as_ref(),
                first.actor.role.as_ref(),
                first.actor.session_id.as_deref(),
                expected,
            )?;
            if let RunTransition::RecordReport { task, report } = &first.event.transition
                && !projection
                    .task(task)
                    .is_some_and(|state| state.task().member == report.by)
            {
                return Err(LedgerError::RunActorRequired);
            }
            if task_delivery && let RunTransition::IssueTask { by, task } = &first.event.transition
            {
                if projection.occupant(&projection.start_facts().definition.coordinator) != Some(by)
                {
                    return Err(LedgerError::RunActorRequired);
                }
                if projection.seat_binding(&task.member).is_none() {
                    return Err(LedgerError::DeliveryTransition(
                        TransitionError::MemberNotSeated,
                    ));
                }
            }
            while let (Some(check), RunTransition::CloseTask { task, by }) =
                (close_lease, &first.event.transition)
            {
                let delivery = match apply_command_event(&mut projection, first) {
                    Err(LedgerError::DeliveryTransition(
                        TransitionError::DeliveryInputUnresolved { delivery },
                    )) if projection
                        .task(task)
                        .is_some_and(|state| state.has_current_result()) =>
                    {
                        delivery
                    }
                    outcome => return outcome.map(|()| projection),
                };
                let &(admitted_at, deadline) =
                    admissions.get(&delivery).ok_or(LedgerError::InvalidEvent)?;
                let now = database_time_ms(transaction).await?;
                check(&delivery, admitted_at, deadline, now)?;
                let actor = SeatingActor::Member {
                    member: by.clone(),
                    role: first.actor.role.clone().ok_or(LedgerError::InvalidEvent)?,
                    session_id: expected.session_id.clone(),
                };
                let abandonment = NewLedgerEvent {
                    event_id: format!("close-input-unknown:{}", delivery.0),
                    command_id: None,
                    occurred_at: now,
                    causation_id: Some(format!("delivery-input:{}", delivery.0)),
                    event: RunEvent {
                        run: run.clone(),
                        transition: RunTransition::AbandonDeliveryInput {
                            delivery,
                            reason: "Current assignee Result recorded before Task closure".into(),
                            checked_at_ms: now,
                        },
                    },
                    ..first.clone()
                };
                apply_command_event(&mut projection, &abandonment)?;
                require_active(
                    transaction,
                    GatedEventKind::DeliveryInputAbandoned.name(),
                    SCHEMA_VERSION,
                )
                .await?;
                append(
                    transaction.connection(),
                    &abandonment,
                    Some(&actor),
                    None,
                    None,
                )
                .await?;
            }
            apply_single(projection, first)
        }
        CommandWrite::End {
            actor,
            expected,
            notice,
            ..
        } => {
            let projection = projection.ok_or(LedgerError::InvalidEvent)?;
            validate_end_actor(&projection, actor, expected)?;
            if let Some(notice) = notice {
                if let Some(confirmed) = notice.confirmed_seating_revision
                    && u64::try_from(projection.seating_revision_snapshot().0).ok()
                        != Some(confirmed)
                {
                    return Err(LedgerError::ClosureSeatsChanged);
                }
                let ended = apply_single(projection.clone(), first)?;
                if let Some(body) = (notice.render)(&projection) {
                    let command = first
                        .command_id
                        .as_deref()
                        .ok_or(LedgerError::InvalidCommand)?;
                    let details =
                        messages::try_closing_notices(transaction, command, &projection, &body)
                            .await?;
                    *notice.details.lock().expect("closure notice details") = Some(details);
                }
                return Ok(ended);
            }
            let outcome = apply_single(projection, first);
            if let Some((check, admitted_at, deadline, now)) = lease
                && (outcome.is_ok()
                    || matches!(
                        outcome,
                        Err(LedgerError::DeliveryTransition(
                            TransitionError::DeliveryInputLeaseActive { .. }
                        ))
                    ))
            {
                check(admitted_at, deadline, now)?;
            }
            outcome
        }
        other => {
            if let CommandWrite::Seating(preconditions) = other {
                *seating_windows =
                    validate_seating(transaction, entries, projection.as_ref(), preconditions)
                        .await?;
            }
            let proposed = entries
                .iter()
                .map(|entry| entry.event.clone())
                .collect::<Vec<_>>();
            let result = if let Some(mut current) = projection {
                current.replay_suffix(&proposed).map(|()| current)
            } else {
                Run::replay(&proposed)
            };
            result.map_err(|error| match error {
                ReplayError::InvalidSeatingPlan { source, .. } => {
                    LedgerError::InvalidSeatingPlan(source)
                }
                _ => LedgerError::InvalidEvent,
            })
        }
    }
}

fn matches_seating_intent(
    header: &LedgerEvent,
    actor: Option<&SeatingActor>,
    digest: [u8; 32],
) -> Result<bool, LedgerError> {
    if !matches!(
        header.entry.event.transition,
        RunTransition::SeatingPlanApplied { .. }
    ) || !same_seating_actor(header.seating_actor.as_ref(), actor)
    {
        return Err(LedgerError::CommandConflict);
    }
    match header.seating_intent_digest {
        Some(recorded) if recorded == digest => Ok(true),
        Some(_) => Err(LedgerError::CommandConflict),
        None => Ok(false),
    }
}

async fn reoffer_unadmitted_delivery(
    transaction: &mut LedgerWriteTx,
    original: &NewLedgerEvent,
    command: &str,
    caller: &SeatBinding,
    reserve: DeliveryReservation<'_>,
    recorded_projection: &mut Run,
) -> Result<bool, LedgerError> {
    let mut projection = load_reoffer_run(transaction, &original.event.run).await?;
    let delivery = DeliveryId(format!("delivery:{command}"));
    let Some((destination, previous)) = projection.delivery_reoffer_target(&delivery) else {
        return Ok(false);
    };
    if projection.occupant(&projection.start_facts().definition.coordinator)
        != original.actor.member.as_ref()
        || require_member_binding(
            &projection,
            original.actor.member.as_ref(),
            original.actor.role.as_ref(),
            original.actor.session_id.as_deref(),
            caller,
        )
        .is_err()
    {
        return Ok(false);
    }
    match require_active(
        transaction,
        GatedEventKind::DeliveryFencedOfferReserved.name(),
        FENCED_OFFER_VERSION,
    )
    .await
    {
        Ok(()) => {}
        Err(LedgerError::EventKindUnavailable) => return Ok(false),
        Err(error) => return Err(error),
    }
    let Ok((generation, fenced)) = (reserve.reserve)(destination, Some(previous)) else {
        return Ok(false);
    };
    if !fenced {
        return Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryOfferGenerationMismatch,
        ));
    }
    let order = azami_formation::WindowTaskOrder::Recovery(&generation, reserve.checks.order_probe);
    if projection.has_earlier_window_task(destination, Some(&delivery), order)
        || recovery::window_has_earlier_delivery(
            &mut transaction.0,
            projection.id(),
            destination,
            projection.delivery_root(&delivery),
            false,
            order,
            &mut HashMap::new(),
        )
        .await?
    {
        #[cfg(feature = "test-fixtures")]
        crate::test_fixtures::pause_blocked_task_replay().await;
        return Ok(false);
    }
    let node = destination.node_id.clone();
    let previous = previous.to_owned();
    append_replacement_offer(
        transaction,
        &mut projection,
        delivery,
        &node,
        generation,
        previous,
    )
    .await?;
    *recorded_projection = projection;
    Ok(true)
}

async fn load_reoffer_run(
    transaction: &mut LedgerWriteTx,
    run: &RunId,
) -> Result<Run, LedgerError> {
    let history = transaction.0.current_writer_history(run).await?;
    Ok(history.projection()?.clone())
}

async fn load_reoffer_run_from(
    connection: LedgerConnection<'_>,
    run: &RunId,
) -> Result<Run, LedgerError> {
    let history: Vec<_> = read_run_events_through(connection, run, i64::MAX)
        .await?
        .into_iter()
        .map(|row| row.entry.event)
        .collect();
    Run::replay(&history).map_err(|_| LedgerError::InvalidEvent)
}

async fn append_replacement_offer(
    transaction: &mut LedgerWriteTx,
    projection: &mut Run,
    delivery: DeliveryId,
    node: &str,
    generation: String,
    previous: String,
) -> Result<(), LedgerError> {
    let command = delivery
        .0
        .strip_prefix("delivery:")
        .ok_or(LedgerError::InvalidEvent)?;
    let entry = NewLedgerEvent {
        event_id: format!("delivery-reoffer:{command}:{generation}"),
        occurred_at: database_time_ms(transaction).await?,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(node.to_owned()),
        command_id: None,
        causation_id: Some(delivery.0.clone()),
        event: RunEvent {
            run: projection.id().clone(),
            transition: RunTransition::ReserveFencedDeliveryOffer {
                delivery,
                generation,
                previous_generation: Some(previous),
            },
        },
    };
    projection
        .apply(&entry.event)
        .map_err(LedgerError::DeliveryTransition)?;
    append_worker_event_in_write(transaction, &entry).await?;
    Ok(())
}

async fn require_current_role_actor(
    transaction: &mut LedgerWriteTx,
    run: &RunId,
    actor: &SeatingActor,
    binding: Option<&SeatBinding>,
) -> Result<(), LedgerError> {
    let history = transaction.0.current_writer_history(run).await?;
    check_current_role_actor(history.projection()?, actor, binding)
}

fn check_current_role_actor(
    current: &Run,
    actor: &SeatingActor,
    binding: Option<&SeatBinding>,
) -> Result<(), LedgerError> {
    if current.is_ended() || !current.can_manage_seating(actor) {
        return Err(LedgerError::RunActorRequired);
    }
    if let SeatingActor::Member { member, .. } = actor
        && (binding.is_none() || current.seat_binding(member) != binding)
    {
        return Err(LedgerError::RunActorRequired);
    }
    Ok(())
}

async fn role_add_retry(
    transaction: &mut LedgerWriteTx,
    run: &RunId,
    command: &str,
    actor: &SeatingActor,
    binding: Option<&SeatBinding>,
    digest: [u8; 32],
    range: CommandRange,
) -> Result<LedgerCommandResult, LedgerError> {
    if range.run_id != run.0 {
        return Err(LedgerError::CommandConflict);
    }
    let history =
        read_run_events_through(transaction.connection(), run, range.last_sequence).await?;
    let offset = history.partition_point(|row| row.sequence < range.first_sequence);
    let recorded = &history[offset..];
    let first = recorded
        .first()
        .filter(|row| row.sequence == range.first_sequence)
        .ok_or(LedgerError::InvalidEvent)?;
    let RunTransition::RolesAdded {
        roles,
        intent_digest,
        actor_binding,
    } = &first.entry.event.transition
    else {
        return Err(LedgerError::CommandConflict);
    };
    if first.seating_actor.as_ref() != Some(actor)
        || actor_binding.as_ref() != binding
        || *intent_digest != digest
    {
        return Err(LedgerError::CommandConflict);
    }
    if recorded.len() != roles.len() + 2
        || recorded.last().map(|row| row.sequence) != Some(range.last_sequence)
        || recorded.iter().any(|row| {
            row.entry.command_id.as_deref() != Some(command)
                || row.seating_actor.as_ref() != Some(actor)
        })
    {
        return Err(LedgerError::InvalidEvent);
    }
    let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
    let projection = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
    Ok(LedgerCommandResult {
        sequences: recorded.iter().map(|row| row.sequence).collect(),
        projection,
        delivery_reoffer_error: None,
    })
}

async fn replay_result(
    transaction: &mut LedgerWriteTx,
    command: &str,
    entries: &[NewLedgerEvent],
    write: &mut CommandWrite<'_>,
    content: Option<&ReportContent<'_>>,
    range: CommandRange,
) -> Result<LedgerCommandResult, LedgerError> {
    let actor = write.actor();
    let intent_digest = write.seating_intent();
    let run = &entries[0].event.run;
    if let RunTransition::RolesAdded {
        intent_digest,
        actor_binding,
        ..
    } = &entries[0].event.transition
    {
        let actor = actor.ok_or(LedgerError::InvalidCommand)?;
        require_current_role_actor(transaction, run, actor, actor_binding.as_ref()).await?;
        return role_add_retry(
            transaction,
            run,
            command,
            actor,
            actor_binding.as_ref(),
            *intent_digest,
            range,
        )
        .await;
    }
    if range.run_id != run.0 {
        return Err(LedgerError::CommandConflict);
    }
    let history =
        read_run_events_through(transaction.connection(), run, range.last_sequence).await?;
    let batch = history.partition_point(|row| row.sequence < range.first_sequence);
    let recorded = &history[batch..];
    if recorded.first().map(|row| row.sequence) != Some(range.first_sequence)
        || recorded.last().map(|row| row.sequence) != Some(range.last_sequence)
        || recorded
            .iter()
            .any(|row| row.entry.command_id.as_deref() != Some(command))
    {
        return Err(LedgerError::InvalidEvent);
    }
    let events: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
    let projection = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
    if let Some(digest) = intent_digest
        && matches_seating_intent(&recorded[0], actor, digest)?
    {
        return Ok(LedgerCommandResult {
            sequences: recorded.iter().map(|row| row.sequence).collect(),
            projection,
            delivery_reoffer_error: None,
        });
    }
    if recorded[0].seating_intent_digest.is_some() {
        return Err(LedgerError::CommandConflict);
    }
    let matching_entry = |row: &LedgerEvent, entry: &NewLedgerEvent| {
        matching_delivery_retry(&row.entry, entry)
            && row.report_body_digest.as_deref() == content.map(ReportContent::digest)
            && same_seating_actor(row.seating_actor.as_ref(), actor)
            && (actor.is_some()
                || (row.entry.actor.member == entry.actor.member
                    && row.entry.actor.role == entry.actor.role))
    };
    if matches!(
        entries[0].event.transition,
        RunTransition::CancelTask { .. }
    ) && entries.len() == 1
        && recorded.len() == 2
    {
        let notice = cancellation::registration(&entries[0], command, &projection)?;
        if !matching_entry(&recorded[0], &entries[0]) || !matching_entry(&recorded[1], &notice) {
            return Err(LedgerError::CommandConflict);
        }
        return Ok(LedgerCommandResult {
            sequences: recorded.iter().map(|r| r.sequence).collect(),
            projection,
            delivery_reoffer_error: None,
        });
    }
    if write.reserves_delivery() && recorded.len() > 1 {
        // Only the current creation policy may recover an older generated ID.
        // Compare the recorded actor, intent and historical binding before returning
        // any result; current Run state must not invalidate a committed command.
        let mut candidate = entries[0].clone();
        if let (
            RunTransition::IssueTask {
                task: requested, ..
            },
            RunTransition::IssueTask { task: original, .. },
        ) = (
            &mut candidate.event.transition,
            &recorded[0].entry.event.transition,
        ) && requested.id.0 == format!("task:{command}")
        {
            requested.id = original.id.clone();
            let (selector, exact) = azami_formation::split_member_selector(&requested.member.0);
            if selector != original.member.0 {
                if exact {
                    return Err(LedgerError::CommandConflict);
                }
                let original_seats =
                    Run::replay(&events[..batch]).map_err(|_| LedgerError::InvalidEvent)?;
                if original_seats.select_seated_member(selector) != Some(&original.member) {
                    return Err(LedgerError::CommandConflict);
                }
            }
            requested.member = original.member.clone();
        }
        if !matching_entry(&recorded[0], &candidate) {
            return Err(LedgerError::CommandConflict);
        }
        if let CommandWrite::BoundMember { expected, .. } = write {
            require_member_binding(
                &projection,
                candidate.actor.member.as_ref(),
                candidate.actor.role.as_ref(),
                candidate.actor.session_id.as_deref(),
                expected,
            )
            .map_err(|_| LedgerError::CommandConflict)?;
        }
        let registration = task_delivery(&candidate, command, &projection)?;
        let delivery = DeliveryId(registration.event_id.clone());
        let valid_outcome = match recorded.get(2).map(|row| &row.entry.event.transition) {
            Some(
                RunTransition::ReserveDeliveryOffer { delivery: id, .. }
                | RunTransition::ReserveFencedDeliveryOffer {
                    delivery: id,
                    previous_generation: None,
                    ..
                },
            ) => id == &delivery,
            Some(RunTransition::DeferDelivery {
                delivery: id,
                generation: None,
                ..
            }) => id == &delivery,
            _ => false,
        };
        if recorded.len() != 3 || !matching_entry(&recorded[1], &registration) || !valid_outcome {
            return Err(LedgerError::CommandConflict);
        }
        return Ok(LedgerCommandResult {
            sequences: recorded.iter().map(|row| row.sequence).collect(),
            projection,
            delivery_reoffer_error: None,
        });
    }
    let matches = if is_seating_event(&entries[0].event.transition) {
        // Persisted events use Formation order, while the retry supplies request order.
        let by_id: std::collections::HashMap<_, _> = recorded
            .iter()
            .map(|row| (row.entry.event_id.as_str(), row))
            .collect();
        let mut seen = std::collections::HashSet::new();
        entries.iter().all(|entry| {
            let id = entry.event_id.as_str();
            seen.insert(id) && by_id.get(id).is_some_and(|row| matching_entry(row, entry))
        })
    } else {
        recorded
            .iter()
            .zip(entries.iter())
            .all(|(row, entry)| matching_entry(row, entry))
    };
    if recorded.len() != entries.len() || !matches {
        return Err(LedgerError::CommandConflict);
    }

    let sequences = recorded.iter().map(|row| row.sequence).collect();
    Ok(LedgerCommandResult {
        sequences,
        projection,
        delivery_reoffer_error: None,
    })
}

#[cfg_attr(test, derive(Clone, Debug, PartialEq, serde::Deserialize))]
struct EventRow {
    sequence: i64,
    event_id: String,
    run_id: String,
    assignment_id: Option<String>,
    event_type: String,
    schema_version: i64,
    occurred_at: i64,
    source_at: Option<i64>,
    actor_member_id: Option<String>,
    actor_role_id: Option<String>,
    actor_session_id: Option<String>,
    node_id: Option<String>,
    command_id: Option<String>,
    causation_id: Option<String>,
    transition: String,
    actor_kind: Option<String>,
    actor_operator_id: Option<String>,
}

macro_rules! event_row {
    ($row:ty) => {
        impl FromRow<'_, $row> for EventRow {
            fn from_row(row: &$row) -> Result<Self, sqlx::Error> {
                // Match the fixed projection in read without a name lookup per column.
                Ok(Self {
                    sequence: row.try_get(0)?,
                    event_id: row.try_get(1)?,
                    run_id: row.try_get(2)?,
                    assignment_id: row.try_get(3)?,
                    event_type: row.try_get(4)?,
                    schema_version: row.try_get(5)?,
                    occurred_at: row.try_get(6)?,
                    source_at: row.try_get(7)?,
                    actor_member_id: row.try_get(8)?,
                    actor_role_id: row.try_get(9)?,
                    actor_session_id: row.try_get(10)?,
                    node_id: row.try_get(11)?,
                    command_id: row.try_get(12)?,
                    causation_id: row.try_get(13)?,
                    transition: row.try_get(14)?,
                    actor_kind: row.try_get(15)?,
                    actor_operator_id: row.try_get(16)?,
                })
            }
        }
    };
}

event_row!(SqliteRow);
event_row!(PgRow);

impl EventRow {
    fn decode_event_facts(&self) -> Result<RunTransition, LedgerError> {
        if self.event_type == GatedEventKind::OperatorMessageRecorded.name() {
            if self.transition != "{}" || self.actor_kind.as_deref() != Some("operator") {
                return Err(LedgerError::InvalidEvent);
            }
            return Ok(RunTransition::RecordOperatorMessage {
                operator_id: self
                    .actor_operator_id
                    .clone()
                    .ok_or(LedgerError::InvalidEvent)?,
            });
        }
        let transition = if self.event_type == "cancellation_notice_unsupported" {
            cancellation::decode_unsupported(&self.transition)
        } else if self.event_type == GatedEventKind::MessageNoticeRegistered.name() {
            message_notices::decode(&self.transition)
        } else if self.event_type == GatedEventKind::MessageNoticeRetryScheduled.name() {
            message_notices::decode_retry(&self.transition, self.schema_version)
        } else if self.event_type == "cancellation_notice_registered" {
            cancellation::decode(&self.transition)
        } else if matches!(
            self.event_type.as_str(),
            "delivery_successor_registered"
                | "delivery_recovery_observed"
                | "delivery_rebound_registered"
                | "message_notice_rebound"
        ) {
            recovery::decode(&self.transition)
        } else {
            v1::decode_event(
                &self.transition,
                &self.event_id,
                self.occurred_at,
                self.source_at,
                self.schema_version,
            )
        }
        .map_err(|_| LedgerError::InvalidEvent)?;
        if event_envelope_version(&transition, self.actor_kind.as_deref()) != self.schema_version {
            return Err(LedgerError::InvalidEvent);
        }
        if let RunTransition::MemberRebound {
            destination,
            administrator_recovery: true,
            ..
        } = &transition
            && (self.actor_kind.as_deref() != Some("enrolled_worker_continuation")
                || self.node_id.as_deref() != Some(destination.node_id.as_str()))
        {
            return Err(LedgerError::InvalidEvent);
        }
        Ok(transition)
    }

    fn decode(self) -> Result<LedgerEvent, LedgerError> {
        let (transition, report_body_digest, seating_intent_digest) = match self.schema_version {
            SCHEMA_VERSION => (self.decode_event_facts()?, None, None),
            ENROLLED_CREATE_VERSION
                if self.event_type == GatedEventKind::RunStartedWithName.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            UNADMITTED_REBIND_VERSION
                if self.event_type == GatedEventKind::DeliveryReboundRegistered.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            CROSS_PANE_NOTICE_VERSION
                if self.event_type == GatedEventKind::MessageNoticeRebound.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            CONTINUATION_REBIND_VERSION | ADMIN_RECOVERY_REBIND_VERSION
                if self.event_type == GatedEventKind::MemberRebound.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            FENCED_OFFER_VERSION
                if self.event_type == GatedEventKind::DeliveryFencedOfferReserved.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            SERVER_INPUT_ABANDONMENT_VERSION
                if self.event_type == GatedEventKind::DeliveryInputAbandoned.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            message_notices::CODEX_RETRY_VERSION
                if self.event_type == GatedEventKind::MessageNoticeRetryScheduled.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            NATIVE_BIND_VERSION | OWNED_BIND_VERSION
                if self.event_type == GatedEventKind::DeliverySessionBound.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            OWNED_DELIVERY_VERSION
                if matches!(
                    self.event_type.as_str(),
                    "delivery_receipt_recorded"
                        | "delivery_receipt_after_end"
                        | "delivery_input_not_sent"
                ) =>
            {
                (self.decode_event_facts()?, None, None)
            }
            NOTICE_EXPIRY_VERSION
                if self.event_type == GatedEventKind::DeliveryInputNotSent.name() =>
            {
                (self.decode_event_facts()?, None, None)
            }
            PAYLOAD_SIZE_DEFERRAL_VERSION
                if self.event_type == GatedEventKind::DeliveryDeferred.name() =>
            {
                let PayloadSizeEvent::DeliveryDeferred {
                    delivery,
                    generation,
                    reason: PayloadSizeReason::PayloadTooLarge,
                } = serde_json::from_str(&self.transition)
                    .map_err(|_| LedgerError::InvalidEvent)?;
                (
                    RunTransition::DeferDelivery {
                        delivery: DeliveryId(delivery),
                        generation,
                        reason: DeliveryDeferralReason::PayloadTooLarge,
                    },
                    None,
                    None,
                )
            }
            DETAILED_DEFERRAL_VERSION | CODEX_THREAD_DEFERRAL_VERSION
                if self.event_type == GatedEventKind::DeliveryDeferred.name() =>
            {
                let DetailedDeferralEvent {
                    delivery,
                    generation,
                    reason,
                } = serde_json::from_str(&self.transition)
                    .map_err(|_| LedgerError::InvalidEvent)?;
                if !reason.has_detail()
                    || (self.schema_version == CODEX_THREAD_DEFERRAL_VERSION)
                        != (reason == DeliveryDeferralReason::CodexThreadMissing)
                {
                    return Err(LedgerError::InvalidEvent);
                }
                (
                    RunTransition::DeferDelivery {
                        delivery: DeliveryId(delivery),
                        generation,
                        reason,
                    },
                    None,
                    None,
                )
            }
            report_content::VERSION if self.event_type == report_content::KIND => {
                let (transition, digest) = report_content::decode(&self.transition)?;
                (transition, Some(digest), None)
            }
            seating::INTENT_VERSION
                if self.event_type == GatedEventKind::SeatingPlanApplied.name() =>
            {
                let (transition, digest) = seating::decode_intent(&self.transition)?;
                (transition, None, Some(digest))
            }
            version => return Err(LedgerError::UnsupportedSchemaVersion(version)),
        };
        let transition = match (self.actor_kind.as_deref(), transition) {
            (
                Some("member"),
                RunTransition::HandoverTask {
                    by,
                    task,
                    successor,
                },
            ) => RunTransition::SeatingHandover {
                by: Some(by),
                task,
                successor,
            },
            (_, transition) => transition,
        };
        let (kind, task) = transition_fields(&transition);
        if !delivery_envelope_matches(
            &transition,
            &self.event_id,
            self.node_id.as_deref(),
            self.occurred_at,
            self.source_at,
        ) || kind != self.event_type
            || task.map(|id| id.0.as_str()) != self.assignment_id.as_deref()
            || member_attribution_conflicts(&transition, self.actor_member_id.as_deref())
        {
            return Err(LedgerError::InvalidEvent);
        }
        let seating_actor = match (
            self.actor_kind.as_deref(),
            self.actor_operator_id,
            &self.actor_member_id,
            &self.actor_role_id,
            &self.actor_session_id,
        ) {
            (Some("enrolled_worker_create"), None, None, None, None)
                if is_seating_event(&transition) =>
            {
                Some(SeatingActor::EnrolledWorker {
                    node_id: self.node_id.clone().ok_or(LedgerError::InvalidEvent)?,
                })
            }
            (Some("enrolled_worker_continuation"), None, None, None, None)
                if matches!(transition, RunTransition::MemberRebound { .. }) =>
            {
                Some(SeatingActor::EnrolledWorker {
                    node_id: self.node_id.clone().ok_or(LedgerError::InvalidEvent)?,
                })
            }
            (None, None, _, _, _) if !requires_lifecycle_actor(&transition) => None,
            (None, None, None, None, None)
                if self.schema_version == SERVER_INPUT_ABANDONMENT_VERSION
                    && matches!(&transition, RunTransition::AbandonDeliveryInput { delivery, reason, .. }
                        if input_expiry::valid_facts(delivery, reason, &self.event_id, self.causation_id.as_deref())
                            && self.command_id.is_none() && self.node_id.is_none()
                            && self.source_at.is_none()) =>
            {
                None
            }
            (Some("operator"), Some(operator_id), None, None, None)
                if requires_lifecycle_actor(&transition) && !operator_id.is_empty() =>
            {
                Some(SeatingActor::Operator { operator_id })
            }
            (Some("member"), None, Some(member), Some(role), Some(session_id))
                if requires_lifecycle_actor(&transition) && !session_id.is_empty() =>
            {
                Some(SeatingActor::Member {
                    member: MemberId(member.clone()),
                    role: RoleId(role.clone()),
                    session_id: session_id.clone(),
                })
            }
            _ => return Err(LedgerError::InvalidEvent),
        };
        Ok(LedgerEvent {
            seating_actor,
            report_body_digest,
            seating_intent_digest,
            sequence: self.sequence,
            schema_version: self.schema_version,
            entry: NewLedgerEvent {
                event_id: self.event_id,
                occurred_at: self.occurred_at,
                source_at: self.source_at,
                actor: LedgerActor {
                    expected_placement_event: None,
                    member: self.actor_member_id.map(MemberId),
                    role: self.actor_role_id.map(RoleId),
                    session_id: self.actor_session_id,
                },
                node_id: self.node_id,
                command_id: self.command_id,
                causation_id: self.causation_id,
                event: RunEvent {
                    run: RunId(self.run_id),
                    transition,
                },
            },
        })
    }
}

/// Applies ordinary progress in place, or returns a replacement from full replay.
async fn advance_credential_snapshot(
    transaction: &mut LedgerWriteTx,
    snapshot: &mut Run,
    sequence: i64,
    current: i64,
) -> Result<Option<Run>, LedgerError> {
    let tail = read_run_events_range(
        transaction.connection(),
        snapshot.id(),
        sequence + 1,
        current,
    )
    .await?;
    if tail.last().map(|stored| stored.sequence) != Some(current) {
        return Err(LedgerError::InvalidEvent);
    }
    if tail.iter().all(|stored| {
        matches!(
            stored.entry.event.transition,
            RunTransition::IssueTask { .. }
                | RunTransition::RecordReport { .. }
                | RunTransition::CloseTask { .. }
        )
    }) {
        for stored in tail {
            snapshot
                .apply(&stored.entry.event)
                .map_err(|_| LedgerError::InvalidEvent)?;
        }
        return Ok(None);
    }
    // Seating batches and compatible historical transitions require the full
    // replay rules. Only ordinary work updates use the incremental path.
    let history = match transaction.0.previously_read_writer_history(snapshot.id()) {
        Some(cached) => cached,
        None => transaction.0.current_writer_history(snapshot.id()).await?,
    };
    Ok(Some(history.projection()?.clone()))
}

// The column order is the same as READ_RANGE. Group contiguous Team rows
// before validating the seating envelope and replaying each Team's history.
macro_rules! select_discovery_histories {
    ($filter:literal) => {
        concat!(
            "SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
                occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
                command_id, causation_id, transition, actor_kind, actor_operator_id
             FROM azami_ledger_events AS candidate WHERE ",
            $filter,
            " ORDER BY run_id, sequence"
        )
    };
}

const READ_DISCOVERY_HISTORIES: &str = select_discovery_histories!(
    "($1 IS NULL OR run_id = $1)
       AND ($2 IS NULL OR run_id IN (SELECT run_id FROM azami_active_team_names WHERE name = $2))
       AND (NOT $3 OR NOT EXISTS (SELECT 1 FROM azami_ledger_events ended
            WHERE ended.run_id = candidate.run_id AND ended.event_type = 'run_ended'))"
);

const READ_CURRENT_BINDING_HISTORIES: &str = select_discovery_histories!(
    "run_id IN (SELECT team_id FROM azami_delivery_seats
        WHERE node_id = $1 AND pane_id = $2 AND session_id = $3)"
);

const READ_PLACEMENT_EVENT: &str = select_discovery_histories!("run_id = $1 AND event_id = $2");

const READ_MESSAGE_TEAM_START: &str = concat!(
    select_discovery_histories!(
        "run_id = $1 AND event_type IN
        ('run_started', 'run_started_with_communication', 'run_started_with_name')"
    ),
    " LIMIT 1",
);

// Both run_id columns are non-null. Gather the ended IDs once for the full
// directory scan instead of probing a Team's history for every Event row.
const READ_ACTIVE_DIRECTORY_HISTORIES: &str = select_discovery_histories!(
    "run_id NOT IN (SELECT run_id FROM azami_ledger_events WHERE event_type = 'run_ended')"
);

// The active name projection changes with rename and disappears on close.
// Look up the first and last Event by Team using the existing sequence index.
async fn enrolled_team_heads(
    connection: LedgerConnection<'_>,
    node: &str,
    exact_id: Option<&str>,
) -> Result<Vec<(String, String, i64)>, LedgerError> {
    const SQL: &str = "SELECT names.run_id, names.name,
             (SELECT MAX(sequence) FROM azami_ledger_events WHERE run_id = names.run_id)
        FROM azami_active_team_names names
        JOIN azami_ledger_events started ON started.sequence =
             (SELECT MIN(sequence) FROM azami_ledger_events WHERE run_id = names.run_id)
        WHERE started.event_type = 'run_started_with_name' AND started.node_id = $1
            AND (CAST($2 AS TEXT) IS NULL OR names.run_id = $2)
        ORDER BY names.run_id";
    macro_rules! rows {
        ($connection:expr) => {
            sqlx::query_as(SQL)
                .bind(node)
                .bind(exact_id)
                .fetch_all($connection)
                .await
        };
    }
    match connection {
        LedgerConnection::Sqlite(connection) => rows!(connection),
        LedgerConnection::Postgres(connection) => rows!(connection),
    }
    .map_err(|_| LedgerError::Read)
}

async fn visit_active_directory_histories(
    connection: LedgerConnection<'_>,
    visit: impl FnMut(&mut Vec<LedgerEvent>) -> Result<(), LedgerError>,
) -> Result<(), LedgerError> {
    #[cfg(test)]
    member_discovery_tests::count_history_statement();
    let mut rows = match connection {
        LedgerConnection::Sqlite(conn) => {
            sqlx::query_as::<_, EventRow>(READ_ACTIVE_DIRECTORY_HISTORIES).fetch(conn)
        }
        LedgerConnection::Postgres(conn) => {
            sqlx::query_as::<_, EventRow>(READ_ACTIVE_DIRECTORY_HISTORIES).fetch(conn)
        }
    };
    visit_team_histories(|cx| rows.as_mut().poll_next(cx), visit).await
}

async fn recipient_has_unique_team(
    tx: &mut LedgerTransaction,
    destination: &SeatBinding,
    team: &RunId,
    member: &MemberId,
) -> Result<bool, LedgerError> {
    let seats = enrolled_seats::members_at_binding(tx.connection(), destination).await?;
    Ok(matches!(seats.as_slice(), [(current_team, current_member)]
        if current_team == &team.0 && current_member == &member.0))
}

async fn visit_member_histories(
    connection: LedgerConnection<'_>,
    binding: &SeatBinding,
    team: Option<&RunId>,
    team_name: Option<&azami_formation::TeamName>,
    active_only: bool,
    visit: impl FnMut(&mut Vec<LedgerEvent>) -> Result<(), LedgerError>,
) -> Result<(), LedgerError> {
    if team.is_some() || team_name.is_some() {
        // Explicit scopes still validate the selected Team even if the pane
        // never held a seat there.
        visit_discovery_histories(connection, team, team_name, active_only, visit).await
    } else {
        enrolled_seats::visit_binding_histories(connection, binding, active_only, visit).await
    }
}

async fn visit_discovery_histories(
    connection: LedgerConnection<'_>,
    team: Option<&RunId>,
    team_name: Option<&azami_formation::TeamName>,
    active_only: bool,
    visit: impl FnMut(&mut Vec<LedgerEvent>) -> Result<(), LedgerError>,
) -> Result<(), LedgerError> {
    #[cfg(test)]
    member_discovery_tests::count_history_statement();
    let team = team.map(|run| run.0.as_str());
    let mut rows = match connection {
        LedgerConnection::Sqlite(conn) => sqlx::query_as::<_, EventRow>(READ_DISCOVERY_HISTORIES)
            .bind(team)
            .bind(team_name.map(azami_formation::TeamName::as_str))
            .bind(active_only)
            .fetch(conn),
        LedgerConnection::Postgres(conn) => sqlx::query_as::<_, EventRow>(READ_DISCOVERY_HISTORIES)
            .bind(team)
            .bind(team_name.map(azami_formation::TeamName::as_str))
            .bind(active_only)
            .fetch(conn),
    };
    visit_team_histories(|cx| rows.as_mut().poll_next(cx), visit).await
}

async fn visit_team_histories(
    next_row: impl FnMut(
        &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<EventRow, sqlx::Error>>>,
    mut visit: impl FnMut(&mut Vec<LedgerEvent>) -> Result<(), LedgerError>,
) -> Result<(), LedgerError> {
    let mut next_row = next_row;
    let mut history: Vec<LedgerEvent> = Vec::new();
    // Buffer only the current Team rather than materializing the Ledger.
    while let Some(row) = std::future::poll_fn(&mut next_row).await {
        let row = row.map_err(|_| LedgerError::Read)?;
        if history
            .first()
            .is_some_and(|first| first.entry.event.run.0 != row.run_id)
        {
            validate_seating_envelopes(&history)?;
            #[cfg(test)]
            member_discovery_tests::directory_trial::count_rows(history.len());
            visit(&mut history)?;
            history.clear();
        }
        history.push(row.decode()?);
    }
    if !history.is_empty() {
        validate_seating_envelopes(&history)?;
        #[cfg(test)]
        member_discovery_tests::directory_trial::count_rows(history.len());
        visit(&mut history)?;
    }
    Ok(())
}

macro_rules! read_range {
    ($transition:literal, $range:literal) => {
        concat!(
            "SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
        occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
        command_id, causation_id, ",
            $transition,
            " AS transition, actor_kind, actor_operator_id
     FROM azami_ledger_events WHERE run_id = $1 AND ",
            $range,
            " ORDER BY sequence"
        )
    };
}

const READ_RANGE: &str = read_range!("transition", "sequence >= $2 AND sequence <= $3");

// Return the prefix boundary without its payload, followed by new Events.
// If the boundary is invisible to this snapshot, return the full visible history.
const READ_VISIBLE_SUFFIX: &str = read_range!(
    "CASE WHEN sequence = $2 THEN '' ELSE transition END",
    "sequence >= COALESCE((
        SELECT sequence FROM azami_ledger_events WHERE run_id = $1 AND sequence = $2
    ), $3)"
);

async fn read<'c>(
    executor: impl SqliteExecutor<'c>,
    run: &RunId,
    first_sequence: i64,
    last_sequence: i64,
) -> Result<Vec<LedgerEvent>, LedgerError> {
    let rows = sqlx::query_as(READ_RANGE)
        .bind(&run.0)
        .bind(first_sequence)
        .bind(last_sequence)
        .fetch_all(executor)
        .await
        .map_err(|_| LedgerError::Read)?;
    decode_history(rows)
}

/// Read committed history through a sequence boundary in the supplied transaction.
pub(crate) async fn read_run_events_through(
    connection: LedgerConnection<'_>,
    run: &RunId,
    last_sequence: i64,
) -> Result<Vec<LedgerEvent>, LedgerError> {
    read_run_events_range(connection, run, i64::MIN, last_sequence).await
}

fn delivery_scan_result<T>(
    history: Result<T, LedgerError>,
    team: &RunId,
    skipped: &mut HashSet<RunId>,
) -> Result<Option<T>, LedgerError> {
    match history {
        Ok(history) => Ok(Some(history)),
        Err(error @ (LedgerError::UnsupportedSchemaVersion(_) | LedgerError::InvalidEvent)) => {
            if skipped.insert(team.clone()) {
                tracing::warn!(team_id = %team.0, reason = error.code(), "Skipping unreadable Team during delivery scan");
            }
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

// Memoize each result, including unreadable Teams, within this scan page.
async fn restore_delivery_scan_team<'a>(
    teams: &'a mut HashMap<RunId, Option<Arc<Run>>>,
    transaction: &mut LedgerTransaction,
    run: &RunId,
    skipped: &mut HashSet<RunId>,
) -> Result<Option<&'a Run>, LedgerError> {
    let projection = match teams.entry(run.clone()) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            let projection = transaction
                .committed_histories
                .clone()
                .snapshot_with_optional_replay_slot(transaction, run, None)
                .await
                .and_then(|history| {
                    history
                        .and_then(|history| history.run.clone())
                        .ok_or(LedgerError::InvalidEvent)
                });
            entry.insert(delivery_scan_result(projection, run, skipped)?)
        }
    };
    Ok(projection.as_deref())
}

async fn read_run_events_range(
    connection: LedgerConnection<'_>,
    run: &RunId,
    first_sequence: i64,
    last_sequence: i64,
) -> Result<Vec<LedgerEvent>, LedgerError> {
    fetch_run_event_rows(connection, run, first_sequence, last_sequence)
        .await
        .and_then(decode_history)
}

async fn fetch_run_event_rows(
    connection: LedgerConnection<'_>,
    run: &RunId,
    first: i64,
    last: i64,
) -> Result<Vec<EventRow>, LedgerError> {
    fetch_history_rows(connection, READ_RANGE, run, first, last).await
}

async fn fetch_history_rows(
    connection: LedgerConnection<'_>,
    sql: &'static str,
    run: &RunId,
    first: i64,
    last: i64,
) -> Result<Vec<EventRow>, LedgerError> {
    #[cfg(test)]
    member_discovery_tests::count_history_statement();
    macro_rules! fetch {
        ($conn:expr) => {
            sqlx::query_as(sql)
                .bind(&run.0)
                .bind(first)
                .bind(last)
                .fetch_all($conn)
                .await
        };
    }
    match connection {
        LedgerConnection::Sqlite(connection) => fetch!(connection),
        LedgerConnection::Postgres(connection) => fetch!(connection),
    }
    .map_err(|_| LedgerError::Read)
}

fn decode_history(rows: Vec<EventRow>) -> Result<Vec<LedgerEvent>, LedgerError> {
    #[cfg(test)]
    member_discovery_tests::count_history_rows(rows.len());
    decode_history_rows(rows)
}

fn decode_history_rows(rows: Vec<EventRow>) -> Result<Vec<LedgerEvent>, LedgerError> {
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        events.push(row.decode()?);
    }
    validate_seating_envelopes(&events)?;
    Ok(events)
}

#[cfg(test)]
#[tokio::test]
async fn ledger_transaction_boundary_reads_and_rolls_back_on_the_same_connection() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();

    let mut write = storage.begin_ledger_write().await.unwrap();
    let LedgerConnection::Sqlite(sqlite) = write.connection() else {
        panic!("the SQLite fixture must use a SQLite transaction");
    };
    sqlx::query("CREATE TABLE ledger_boundary_test (id INTEGER)")
        .execute(sqlite)
        .await
        .unwrap();
    assert!(database_time_ms(&mut write).await.unwrap() > 0);
    assert_eq!(
        require_active(&mut write, "not_activated", 1).await,
        Err(LedgerError::EventKindUnavailable),
    );
    assert_eq!(
        write.finish::<()>(Err(LedgerError::InvalidCommand)).await,
        Err(LedgerError::InvalidCommand),
    );

    let mut read = storage.begin_ledger_read().await.unwrap();
    let LedgerConnection::Sqlite(sqlite) = read.connection() else {
        panic!("the SQLite fixture must use a SQLite snapshot");
    };
    let table_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = 'ledger_boundary_test')",
    )
    .fetch_one(sqlite)
    .await
    .unwrap();
    assert!(!table_exists);
    read.finish(Ok(())).await.unwrap();
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster"]
async fn postgres_queued_writers_leave_a_connection_for_reads() {
    use std::time::{Duration, Instant};
    use tokio::{
        sync::Barrier,
        task::JoinSet,
        time::{sleep, timeout},
    };

    let database = crate::PostgresDatabase::create().await.unwrap();
    let storage = Arc::new(
        Storage::open_ledger(database.url(), crate::MigrationMode::Explicit)
            .await
            .unwrap(),
    );
    let Pool::Postgres(pool) = &storage.pool else {
        panic!("expected a PostgreSQL pool");
    };
    let waiters = pool.options().get_max_connections() as usize - 1;
    let read = || async {
        let mut read = storage.begin_ledger_read().await.unwrap();
        assert!(read.database_time_ms().await.unwrap() > 0);
        read.finish(Ok(())).await.unwrap();
    };
    let mut timed_out = 0;
    for run in 1..=7 {
        let start = Instant::now();
        read().await;
        let idle_us = start.elapsed().as_micros();
        let owner = storage.begin_ledger_write().await.unwrap();
        let ready = Arc::new(Barrier::new(waiters + 1));
        let mut writers = JoinSet::new();
        for _ in 0..waiters {
            let storage = Arc::clone(&storage);
            let ready = Arc::clone(&ready);
            writers.spawn(async move {
                ready.wait().await;
                storage
                    .begin_ledger_write()
                    .await
                    .unwrap()
                    .finish(Ok(()))
                    .await
                    .unwrap();
            });
        }
        ready.wait().await;
        sleep(Duration::from_millis(200)).await;
        let checked_out = pool.size() as usize - pool.num_idle();
        let start = Instant::now();
        let reached = timeout(Duration::from_millis(500), read()).await.is_ok();
        let waited_us = start.elapsed().as_micros();
        println!(
            "sample={run} idle_us={idle_us} read_us={waited_us} checked_out={checked_out} waiters={waiters} timed_out={}",
            !reached
        );
        timed_out += usize::from(!reached);
        owner.finish(Ok(())).await.unwrap();
        while let Some(writer) = writers.join_next().await {
            writer.unwrap();
        }
    }
    pool.close().await;
    assert_eq!(timed_out, 0, "queued writers starved an independent read");
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster"]
async fn postgres_cancelled_queued_writer_does_not_block_its_successor() {
    use std::{
        future::{Future, poll_fn},
        task::Poll,
        time::Duration,
    };

    let database = crate::PostgresDatabase::create().await.unwrap();
    let storage = Storage::open_ledger(database.url(), crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let owner = storage.begin_ledger_write().await.unwrap();
    let mut cancelled = Box::pin(storage.begin_ledger_write());
    let mut successor = Box::pin(storage.begin_ledger_write());
    poll_fn(|context| {
        assert!(cancelled.as_mut().poll(context).is_pending());
        assert!(successor.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;
    drop(cancelled);
    owner.finish(Ok(())).await.unwrap();
    let successor = tokio::time::timeout(Duration::from_secs(3), successor)
        .await
        .expect("cancelling the first waiter must leave its successor runnable")
        .unwrap();
    successor.finish(Ok(())).await.unwrap();
    crate::test_fixtures::close_pool(&storage).await;
}

#[cfg(test)]
mod core_contract {
    use super::*;

    #[tokio::test]
    async fn sqlite_ledger_core_roundtrip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ledger.sqlite3");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        ledger_core_roundtrip(&storage).await;
    }

    #[tokio::test]
    #[ignore = "requires AZAMI_TEST_POSTGRES_ADMIN_URL pointing to a disposable PostgreSQL cluster"]
    async fn postgres_ledger_core_roundtrip() {
        use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
        use sqlx::{AssertSqlSafe, Connection};

        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let mut control = PgConnection::connect(&url).await.unwrap();
        let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut control)
            .await
            .unwrap();
        let schema = format!("ledger_core_{backend}");
        // The schema name consists of a fixed prefix and a database-provided integer.
        sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&mut control)
            .await
            .unwrap();
        let options = url
            .parse::<PgConnectOptions>()
            .unwrap()
            .options([("search_path", &schema)]);
        #[expect(
            clippy::disallowed_methods,
            reason = "This test isolates the ledger in its own PostgreSQL schema."
        )]
        let pool = PgPoolOptions::new().connect_with(options).await.unwrap();
        let outcome = tokio::spawn({
            let pool = pool.clone();
            async move { ledger_core_roundtrip(&Storage::from_pool(Pool::Postgres(pool))).await }
        })
        .await;
        pool.close().await;
        sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&mut control)
            .await
            .unwrap();
        outcome.unwrap();
    }

    async fn ledger_core_roundtrip(storage: &Storage) {
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let start = v1::fixture_start();
        let run = RunId("ledger-core".into());
        let role = RoleId("worker".into());
        let member = MemberId("SeLf".into());
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        let add_coordinator = RunTransition::ChangeSeat(SeatingChange::Add {
            role: RoleId("lead".into()),
            member: MemberId("coordinator".into()),
            binding: SeatBinding {
                window_id: None,
                node_id: "node".into(),
                pane_id: "coordinator-pane".into(),
                session_id: "coordinator-session".into(),
            },
        });
        let add = RunTransition::ChangeSeat(SeatingChange::Add {
            role: role.clone(),
            member: member.clone(),
            binding: SeatBinding {
                window_id: None,
                node_id: "node".into(),
                pane_id: "pane".into(),
                session_id: "session".into(),
            },
        });
        let vacate = SeatingChange::Vacate {
            role: role.clone(),
            member: member.clone(),
        };
        let event = |event_id: &str, command: &str, transition| NewLedgerEvent {
            event_id: event_id.into(),
            occurred_at: 1,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: Some(command.into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let start = [
            event(
                "start",
                "start",
                RunTransition::StartWithSeating {
                    name: None,
                    start: Box::new(start),
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: 2,
                },
            ),
            event("coordinator-seat", "start", add_coordinator),
            event("seat", "start", add),
        ];
        // Seed just the codecs used in this test. Reader activation is exercised
        // separately from the command transaction.
        let mut writer = storage.begin_ledger_write().await.unwrap();
        let codecs = start
            .iter()
            .map(|entry| {
                let transition = &entry.event.transition;
                (
                    transition_fields(transition).0,
                    transition_schema_version(transition),
                )
            })
            .chain([
                (
                    GatedEventKind::SeatingPlanApplied.name(),
                    seating::INTENT_VERSION,
                ),
                (GatedEventKind::MemberUnseated.name(), SCHEMA_VERSION),
            ]);
        const ACTIVATE: &str = "INSERT INTO azami_ledger_active_events (event_type, schema_version) VALUES ($1, $2) ON CONFLICT DO NOTHING";
        for (kind, version) in codecs {
            match writer.connection() {
                LedgerConnection::Sqlite(connection) => {
                    sqlx::query(ACTIVATE)
                        .bind(kind)
                        .bind(version)
                        .execute(connection)
                        .await
                        .unwrap();
                }
                LedgerConnection::Postgres(connection) => {
                    sqlx::query(ACTIVATE)
                        .bind(kind)
                        .bind(version)
                        .execute(connection)
                        .await
                        .unwrap();
                }
            }
        }
        writer.finish(Ok(())).await.unwrap();

        assert_eq!(
            storage
                .append_seating_command(&start, &actor, None, |_| true)
                .await,
            Err(LedgerError::ReservedMemberId)
        );
        assert!(storage.read_run_events(&run).await.unwrap().is_empty());

        // Persist the batch as an older server would have written it, below
        // new-write validation. Both engines exercise the real replay path.
        let mut writer = storage.begin_ledger_write().await.unwrap();
        let mut sequences = Vec::new();
        for entry in &start {
            sequences.push(
                append(writer.connection(), entry, Some(&actor), None, None)
                    .await
                    .unwrap(),
            );
        }
        record_command_range(writer.connection(), "start", &run, &sequences)
            .await
            .unwrap();
        writer.finish(Ok(())).await.unwrap();

        let started = storage
            .append_seating_command(&start, &actor, None, |_| panic!("retry must replay"))
            .await
            .unwrap();
        assert_eq!(started.sequences, sequences);
        let historical = storage.read_run_events(&run).await.unwrap();
        let replay = Run::replay(
            &historical
                .into_iter()
                .map(|row| row.entry.event)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(replay, started.projection);
        assert_eq!(replay.occupant(&role), Some(&member));
        assert_eq!(
            replay.occupant(&RoleId("lead".into())),
            Some(&MemberId("coordinator".into()))
        );

        let mut changed = start.clone();
        let RunTransition::ChangeSeat(SeatingChange::Add { member, .. }) =
            &mut changed[2].event.transition
        else {
            unreachable!("fixture seats its second Member");
        };
        *member = MemberId("replacement-member".into());
        assert_eq!(
            storage
                .append_seating_command(&changed, &actor, None, |_| panic!(
                    "conflict must not write"
                ))
                .await,
            Err(LedgerError::CommandConflict)
        );
        let revision = started
            .projection
            .seating_revision(std::slice::from_ref(&vacate));
        let mut changes = [
            event(
                "plan",
                "vacate",
                RunTransition::SeatingPlanApplied { entries: 1 },
            ),
            event("seat", "vacate", RunTransition::ChangeSeat(vacate)),
        ];
        let digest = [7; 32];
        // The second INSERT fails on the old seat's event ID. Its header
        // and result must not survive, and the same command ID can be retried.
        assert!(
            storage
                .append_seating_command_with_intent(
                    &changes,
                    &actor,
                    Some(&revision),
                    Some(digest),
                    |_| true
                )
                .await
                .is_err()
        );
        assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 3);
        assert_eq!(
            storage
                .read_seating_intent(&run, "vacate", &actor, digest)
                .await,
            Ok(None)
        );
        changes[1].event_id = "vacate-seat".into();
        let written = storage
            .append_seating_command_with_intent(
                &changes,
                &actor,
                Some(&revision),
                Some(digest),
                |_| true,
            )
            .await
            .unwrap();
        assert_eq!(
            storage
                .read_seating_intent(&run, "vacate", &actor, digest)
                .await,
            Ok(Some(written.projection))
        );
        assert_eq!(
            storage
                .read_seating_intent(&run, "vacate", &actor, [8; 32])
                .await,
            Err(LedgerError::CommandConflict)
        );
        let sequences: Vec<_> = storage
            .read_run_events(&run)
            .await
            .unwrap()
            .into_iter()
            .map(|event| event.sequence)
            .collect();
        assert_eq!(sequences, [started.sequences, written.sequences].concat());
        role_add_roundtrip(storage, &run, &actor).await;
        concurrent_additions_check_only_their_roles_and_windows(storage, &actor).await;
        team_names::team_name_storage_contract(storage, started.projection.start_facts()).await;
        team_names::team_name_conflicts_and_replay(storage, started.projection.start_facts()).await;
    }

    async fn concurrent_additions_check_only_their_roles_and_windows(
        storage: &Storage,
        actor: &SeatingActor,
    ) {
        let _reader = storage.register_ledger_reader().await.unwrap();
        let run = &RunId("add-races".into());
        let mut start = v1::fixture_start();
        for case in ["disjoint", "role", "window"] {
            for side in ["left", "right"] {
                start.definition.roles.push(azami_formation::Role {
                    id: RoleId(format!("vacant-{case}-{side}")),
                });
            }
        }
        let lead = RunTransition::ChangeSeat(SeatingChange::Add {
            role: start.definition.coordinator.clone(),
            member: MemberId("lead".into()),
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: "lead-window".into(),
                session_id: "lead-session".into(),
                window_id: None,
            },
        });
        let initial = seating_entries(
            &SeatingCommand {
                run,
                command_id: "start-add-races",
                occurred_at: 1,
                actor,
            },
            RunTransition::StartWithSeating {
                start: Box::new(start),
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: 1,
                name: None,
            },
            [lead],
        );
        storage
            .append_seating_command(&initial, actor, None, |_| true)
            .await
            .unwrap();
        for (mode, create_roles) in [("vacant", false), ("new", true)] {
            for (case, same_role, same_window) in [
                ("disjoint", false, false),
                ("role", true, false),
                ("window", false, true),
            ] {
                let project = |history: &[LedgerEvent]| {
                    Run::replay(
                        &history
                            .iter()
                            .map(|row| row.entry.event.clone())
                            .collect::<Vec<_>>(),
                    )
                    .unwrap()
                };
                let before = storage.read_run_events(run).await.unwrap();
                let projection = project(&before);
                let batches = ["left", "right"].map(|side| {
                    let id = format!("add-{mode}-{case}-{side}");
                    let role = RoleId(format!(
                        "{mode}-{case}-{}",
                        if same_role { "left" } else { side }
                    ));
                    let window =
                        format!("{mode}-{case}-{}", if same_window { "left" } else { side });
                    let seat = SeatingChange::Add {
                        role: role.clone(),
                        member: MemberId(id.clone()),
                        binding: SeatBinding {
                            window_id: None,
                            node_id: "node".into(),
                            pane_id: window.clone(),
                            session_id: window,
                        },
                    };
                    let revision = projection.seating_revision(std::slice::from_ref(&seat));
                    let mut transitions = vec![
                        RunTransition::SeatingPlanApplied { entries: 1 },
                        RunTransition::ChangeSeat(seat),
                    ];
                    if create_roles {
                        transitions.insert(
                            0,
                            RunTransition::RolesAdded {
                                roles: vec![role.clone()],
                                intent_digest: [5; 32],
                                actor_binding: None,
                            },
                        );
                    }
                    let mut transitions = transitions.into_iter();
                    let entries = seating_entries(
                        &SeatingCommand {
                            run,
                            command_id: &id,
                            occurred_at: 1,
                            actor,
                        },
                        transitions.next().unwrap(),
                        transitions,
                    );
                    (entries, revision, role, MemberId(id))
                });
                let submit = async |(entries, revision, ..): &(
                    Vec<NewLedgerEvent>,
                    Vec<usize>,
                    RoleId,
                    MemberId,
                )| {
                    if create_roles {
                        storage
                            .append_role_add_command(entries, actor, revision, |_| true, || Ok(()))
                            .await
                    } else {
                        storage
                            .append_seating_command(entries, actor, Some(revision), |_| true)
                            .await
                    }
                };
                let (left, right) = tokio::join!(submit(&batches[0]), submit(&batches[1]));
                let after = storage.read_run_events(run).await.unwrap();
                let projected = project(&after);
                let mut written = 0;
                for ((entries, _, role, member), result) in batches.iter().zip([left, right]) {
                    match result {
                        Ok(recorded) => {
                            assert_eq!(recorded.sequences.len(), entries.len());
                            assert_eq!(projected.occupant(role), Some(member));
                            written += entries.len();
                        }
                        Err(LedgerError::InvalidSeatingPlan(_)) if same_role || same_window => {
                            assert_ne!(projected.occupant(role), Some(member));
                            assert!(
                                !after
                                    .iter()
                                    .any(|row| row.entry.command_id == entries[0].command_id)
                            );
                        }
                        Err(error) => panic!("{mode} additions with {case} targets: {error:?}"),
                    }
                }
                let accepted = if same_role || same_window { 1 } else { 2 };
                assert_eq!(written, accepted * batches[0].0.len(), "{mode} / {case}");
                assert_eq!(after.len() - before.len(), written);
            }
        }
    }

    async fn role_add_roundtrip(storage: &Storage, run: &RunId, owner: &SeatingActor) {
        use event_registry::register_reader_without_role_addition as old_reader;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let confirm_actor = || Ok(());

        let coordinator = SeatingActor::Member {
            member: MemberId("coordinator".into()),
            role: RoleId("lead".into()),
            session_id: "coordinator-session".into(),
        };
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "coordinator-pane".into(),
            session_id: "coordinator-session".into(),
        };
        let initial = storage.read_run_events(run).await.unwrap();
        let initial_facts = initial
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>();
        let before = Run::replay(&initial_facts).unwrap();
        let batch = |id: &str, count: usize| {
            let roles = Vec::from_fn(count, |i| RoleId(format!("helper-{id}-{i}")));
            let changes: Vec<_> = roles
                .iter()
                .enumerate()
                .map(|(i, role)| SeatingChange::Add {
                    role: role.clone(),
                    member: MemberId(if id == "reserved" && i == 1 {
                        "CoOrDiNaToR".into()
                    } else {
                        format!("member-{id}-{i}")
                    }),
                    binding: SeatBinding {
                        window_id: None,
                        node_id: "node".into(),
                        pane_id: format!("pane-{id}-{i}"),
                        session_id: format!("session-{id}-{i}"),
                    },
                })
                .collect();
            let events: Vec<_> = [
                RunTransition::RolesAdded {
                    roles,
                    intent_digest: [5; 32],
                    actor_binding: Some(binding.clone()),
                },
                RunTransition::SeatingPlanApplied { entries: count },
            ]
            .into_iter()
            .chain(changes.iter().cloned().map(RunTransition::ChangeSeat))
            .enumerate()
            .map(|(i, transition)| NewLedgerEvent {
                event_id: format!("role-add-{id}-{i}"),
                occurred_at: 1,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some(id.into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition,
                },
            })
            .collect();
            (events, changes)
        };
        let legacy = old_reader(storage).await.unwrap();
        let expires = old_reader(storage).await.unwrap();
        let current = storage.register_ledger_reader().await.unwrap();
        let (entries, changes) = batch("expand", 4);
        let revision = before.seating_revision(&changes);
        let attempt = || {
            storage.append_role_add_command(
                &entries,
                &coordinator,
                &revision,
                |_| true,
                confirm_actor,
            )
        };
        assert!(matches!(
            attempt().await,
            Err(LedgerError::EventKindUnavailable)
        ));
        assert_eq!(storage.read_run_events(run).await.unwrap(), initial);
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &coordinator,
                    Some(&binding),
                    [5; 32],
                    confirm_actor
                )
                .await,
            Ok(None)
        );
        legacy.retire().await.unwrap();
        current.renew().await.unwrap();
        assert_eq!(attempt().await, Err(LedgerError::EventKindUnavailable));
        event_registry::expire_fixture_reader(&expires).await;
        // Admission, rather than a first Stage B write, can activate the codec.
        let restarted = storage.register_ledger_reader().await.unwrap();
        assert!(matches!(
            old_reader(storage).await,
            Err(LedgerError::ReaderIncompatible)
        ));
        let (reserved, reserved_changes) = batch("reserved", 2);
        assert_eq!(
            storage
                .append_role_add_command(
                    &reserved,
                    &coordinator,
                    &before.seating_revision(&reserved_changes),
                    |_| panic!("reserved batch must not confirm a target"),
                    confirm_actor
                )
                .await,
            Err(LedgerError::ReservedMemberId),
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), initial);
        let (old_collision, _) = batch("vacate", 1);
        assert_eq!(
            storage
                .append_role_add_command(
                    &old_collision,
                    &coordinator,
                    &revision,
                    |_| true,
                    confirm_actor
                )
                .await,
            Err(LedgerError::CommandConflict)
        );
        let mut extra = entries.clone();
        let mut extra_seat = extra.last().unwrap().clone();
        extra_seat.event_id.push_str("-extra");
        extra.push(extra_seat);
        assert_eq!(
            storage
                .append_role_add_command(&extra, &coordinator, &revision, |_| true, confirm_actor)
                .await,
            Err(LedgerError::InvalidCommand)
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), initial);
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &coordinator,
                    Some(&binding),
                    [5; 32],
                    confirm_actor
                )
                .await,
            Ok(None)
        );
        let targets_verified = AtomicUsize::new(0);
        assert_eq!(
            storage
                .append_role_add_command(
                    &entries,
                    &coordinator,
                    &revision,
                    |_| {
                        targets_verified.fetch_add(1, Ordering::Relaxed);
                        true
                    },
                    || {
                        assert_eq!(targets_verified.load(Ordering::Relaxed), changes.len());
                        Err(LedgerError::RunActorRequired)
                    },
                )
                .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), initial);
        let added = attempt().await.unwrap();
        assert_eq!(added.sequences.len(), 6);
        assert_eq!(added.projection.added_roles().len(), 4);
        assert_eq!(added.projection.start_facts(), before.start_facts());
        assert_eq!(
            storage
                .read_seating_intent(run, "expand", &coordinator, [5; 32])
                .await,
            Err(LedgerError::CommandConflict)
        );
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &coordinator,
                    Some(&binding),
                    [5; 32],
                    confirm_actor
                )
                .await,
            Ok(Some(added.projection.clone()))
        );
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &coordinator,
                    Some(&binding),
                    [5; 32],
                    || Err(LedgerError::RunActorRequired),
                )
                .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(
            storage
                .append_role_add_command(
                    &entries,
                    &coordinator,
                    &revision,
                    |_| panic!("retry rechecked target"),
                    || Err(LedgerError::RunActorRequired),
                )
                .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(
            storage
                .append_role_add_command(
                    &entries,
                    &coordinator,
                    &revision,
                    |_| panic!("retry rechecked target"),
                    confirm_actor
                )
                .await,
            Ok(added.clone())
        );
        let history = storage.read_run_events(run).await.unwrap();
        let replay: Vec<_> = history.iter().map(|row| row.entry.event.clone()).collect();
        assert_eq!(Run::replay(&replay).unwrap(), added.projection);
        assert!(Run::replay(&replay[..replay.len() - 1]).is_err());
        let mut misordered = replay.clone();
        let len = misordered.len();
        misordered.swap(len - 1, len - 2);
        assert!(Run::replay(&misordered).is_err());
        let mut corrupt = history.clone();
        corrupt.last_mut().unwrap().entry.command_id = Some("other".into());
        assert!(validate_seating_envelopes(&corrupt).is_err());
        let separate = Run::start(RunId("follow-on".into()), before.start_facts().clone()).unwrap();
        assert_eq!(
            separate.effective_roles().count(),
            before.effective_roles().count()
        );
        assert_eq!(
            storage
                .read_role_add_intent(run, "expand", owner, None, [5; 32], confirm_actor)
                .await,
            Err(LedgerError::CommandConflict)
        );
        let other_owner = SeatingActor::Operator {
            operator_id: "other".into(),
        };
        assert_eq!(
            storage
                .read_role_add_intent(run, "expand", &other_owner, None, [5; 32], confirm_actor)
                .await,
            Err(LedgerError::RunActorRequired)
        );
        let ordinary = SeatingActor::Member {
            member: MemberId("member-expand-0".into()),
            role: RoleId("helper-expand-0".into()),
            session_id: "session-expand-0".into(),
        };
        assert_eq!(
            storage
                .read_role_add_intent(run, "expand", &ordinary, None, [5; 32], confirm_actor)
                .await,
            Err(LedgerError::RunActorRequired)
        );
        let (next, next_changes) = batch("single", 1);
        let next_revision = added.projection.seating_revision(&next_changes);
        assert!(
            storage
                .append_role_add_command(
                    &next,
                    &coordinator,
                    &next_revision,
                    |_| false,
                    confirm_actor
                )
                .await
                .is_err()
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), history);
        assert_eq!(
            storage
                .append_role_add_command(
                    &next,
                    &coordinator,
                    &next_revision,
                    |_| true,
                    confirm_actor
                )
                .await
                .unwrap()
                .sequences
                .len(),
            3
        );
        let (left, competing) = batch("race-left", 1);
        let mut right = left.clone();
        for (index, row) in right.iter_mut().enumerate() {
            row.event_id = format!("race-right-{index}");
            row.command_id = Some("race-right".into());
        }
        let current_history = storage.read_run_events(run).await.unwrap();
        let current_events: Vec<_> = current_history
            .iter()
            .map(|row| row.entry.event.clone())
            .collect();
        let current_run = Run::replay(&current_events).unwrap();
        let expected = current_run.seating_revision(&competing);
        let (a, b) = tokio::join!(
            storage.append_role_add_command(
                &left,
                &coordinator,
                &expected,
                |_| true,
                confirm_actor
            ),
            storage.append_role_add_command(
                &right,
                &coordinator,
                &expected,
                |_| true,
                confirm_actor
            ),
        );
        let (winner, loser) = if a.is_ok() { (a, b) } else { (b, a) };
        assert!(
            matches!(
                loser,
                Err(LedgerError::InvalidSeatingPlan(_) | LedgerError::SeatingPlanStale { .. })
            ),
            "{loser:?}"
        );
        let after_race = winner.unwrap().projection;

        let successor_binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "successor-pane".into(),
            session_id: "successor-session".into(),
        };
        let successor = SeatingActor::Member {
            member: MemberId("new-coordinator".into()),
            role: RoleId("lead".into()),
            session_id: successor_binding.session_id.clone(),
        };
        let transfer = SeatingChange::Transfer {
            role: RoleId("lead".into()),
            outgoing: MemberId("coordinator".into()),
            successor: MemberId("new-coordinator".into()),
            binding: successor_binding.clone(),
            tasks: vec![],
        };
        let transfer_revision = after_race.seating_revision(std::slice::from_ref(&transfer));
        let event = |id: &str, command: &str, transition| NewLedgerEvent {
            event_id: id.into(),
            occurred_at: 1,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: Some(command.into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let (stale, stale_changes) = batch("stale", 1);
        let stale_revision = after_race.seating_revision(&stale_changes);
        let mut reserved = transfer.clone();
        let SeatingChange::Transfer {
            successor: reserved_successor,
            ..
        } = &mut reserved
        else {
            unreachable!("fixture transfers the coordinator seat");
        };
        *reserved_successor = MemberId("SELF".into());
        let before_transfer = storage.read_run_events(run).await.unwrap();
        assert_eq!(
            storage
                .append_seating_command(
                    &[
                        event(
                            "reserved-transfer-header",
                            "reserved-transfer",
                            RunTransition::SeatingPlanApplied { entries: 1 }
                        ),
                        event(
                            "reserved-transfer-seat",
                            "reserved-transfer",
                            RunTransition::ChangeSeat(reserved)
                        ),
                    ],
                    owner,
                    Some(&transfer_revision),
                    |_| panic!("reserved transfer must not confirm a target"),
                )
                .await,
            Err(LedgerError::ReservedMemberId),
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), before_transfer);
        storage
            .append_seating_command(
                &[
                    event(
                        "transfer-header",
                        "transfer",
                        RunTransition::SeatingPlanApplied { entries: 1 },
                    ),
                    event(
                        "transfer-seat",
                        "transfer",
                        RunTransition::ChangeSeat(transfer),
                    ),
                ],
                owner,
                Some(&transfer_revision),
                |_| true,
            )
            .await
            .unwrap();
        let before_denials = storage.read_run_events(run).await.unwrap();
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &coordinator,
                    Some(&binding),
                    [5; 32],
                    confirm_actor
                )
                .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &successor,
                    Some(&successor_binding),
                    [5; 32],
                    confirm_actor
                )
                .await,
            Err(LedgerError::CommandConflict)
        );
        assert_eq!(
            storage
                .append_role_add_command(
                    &stale,
                    &coordinator,
                    &stale_revision,
                    |_| true,
                    confirm_actor
                )
                .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(storage.read_run_events(run).await.unwrap(), before_denials);
        storage
            .append_run_end(&event("end", "end", RunTransition::End), owner, None)
            .await
            .unwrap();
        assert_eq!(
            storage
                .read_role_add_intent(
                    run,
                    "expand",
                    &successor,
                    Some(&successor_binding),
                    [5; 32],
                    confirm_actor
                )
                .await,
            Err(LedgerError::RunActorRequired)
        );
        assert_eq!(
            storage
                .read_role_add_intent(run, "expand", owner, None, [5; 32], confirm_actor)
                .await,
            Err(LedgerError::RunActorRequired)
        );

        current.retire().await.unwrap();
        restarted.retire().await.unwrap();
        let _compatible = storage.register_ledger_reader().await.unwrap();
        assert!(matches!(
            old_reader(storage).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }
}

#[cfg(test)]
#[tokio::test]
async fn sqlite_worker_delivery_fence_and_credentials() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("worker-fence.db");
    let url = format!("sqlite://{}?mode=rwc", path.display());
    Box::pin(worker_delivery_fence_contract(&url)).await;
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_worker_delivery_fence_and_credentials() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(pool) = &control.pool else {
        panic!("the CI service must use PostgreSQL");
    };
    // Keep the seeded activation gates out of the registry and E2E fixtures.
    sqlx::query("CREATE SCHEMA azami_worker_fence_contract")
        .execute(pool)
        .await
        .unwrap();
    let mut fixture_url = url::Url::parse(&url).unwrap();
    fixture_url
        .query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_worker_fence_contract");
    Box::pin(worker_delivery_fence_contract(fixture_url.as_str())).await;
    sqlx::query("DROP SCHEMA azami_worker_fence_contract CASCADE")
        .execute(pool)
        .await
        .unwrap();
}

#[cfg(test)]
fn credential_fixture_snapshot(history: &[LedgerEvent]) -> (Run, i64) {
    let events: Vec<_> = history
        .iter()
        .map(|stored| stored.entry.event.clone())
        .collect();
    (
        Run::replay(&events).unwrap(),
        history.last().unwrap().sequence,
    )
}

#[cfg(test)]
async fn worker_delivery_fence_contract(url: &str) {
    use azami_formation::{Report, ReportId, ReportKind, Task};

    let storage = Storage::open_ledger(url, crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let run = RunId("worker-fence-run".into());
    let member = MemberId("lead-member".into());
    let role = RoleId("lead".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: "worker-fence-node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let origin = "https://worker-fence.example.test";
    let digest = [23; 32];
    crate::test_fixtures::seed_enrolled_worker(&storage, &binding.node_id, origin, &digest)
        .await
        .unwrap();
    let event = |id: &str, actor, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 1,
        source_at: None,
        actor,
        node_id: None,
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: run.clone(),
            transition,
        },
    };
    let mut write = storage.begin_ledger_write().await.unwrap();
    // Seed the reader gates and Run without enabling the incomplete PostgreSQL
    // server capability or depending on the seating and registry ports.
    async fn activate_fixture_gate(transaction: &mut LedgerWriteTx, kind: &str, version: i64) {
        const ADD_GATE: &str = "INSERT INTO azami_ledger_active_events
            (event_type, schema_version) VALUES ($1, $2) ON CONFLICT DO NOTHING";
        match transaction.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query(ADD_GATE)
                .bind(kind)
                .bind(version)
                .execute(conn)
                .await
                .map(|_| ()),
            LedgerConnection::Postgres(conn) => sqlx::query(ADD_GATE)
                .bind(kind)
                .bind(version)
                .execute(conn)
                .await
                .map(|_| ()),
        }
        .unwrap();
    }
    for (kind, version) in [
        (GatedEventKind::DeliveryRegistered.name(), SCHEMA_VERSION),
        (
            GatedEventKind::DeliveryCapacityDeferred.name(),
            SCHEMA_VERSION,
        ),
        (
            GatedEventKind::DeliverySessionBound.name(),
            NATIVE_BIND_VERSION,
        ),
        (GatedEventKind::DeliveryInputAdmitted.name(), SCHEMA_VERSION),
        (GatedEventKind::DeliveryInputNotSent.name(), SCHEMA_VERSION),
        (GatedEventKind::DeliveryDeferred.name(), SCHEMA_VERSION),
        (GatedEventKind::DeliveryOfferReserved.name(), SCHEMA_VERSION),
        (report_content::KIND, report_content::VERSION),
    ] {
        activate_fixture_gate(&mut write, kind, version).await;
    }
    let start = v1::fixture_start();
    let operator = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    for mut entry in [
        event(
            "worker-fence-start",
            LedgerActor::default(),
            RunTransition::StartWithSeating {
                name: None,
                start: Box::new(start),
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: 1,
            },
        ),
        event(
            "worker-fence-seat",
            LedgerActor::default(),
            RunTransition::ChangeSeat(SeatingChange::Add {
                role: role.clone(),
                member: member.clone(),
                binding: binding.clone(),
            }),
        ),
    ] {
        entry.command_id = Some("worker-fence-start".into());
        append(write.connection(), &entry, Some(&operator), None, None)
            .await
            .unwrap();
    }
    write.finish(Ok(())).await.unwrap();

    let initial = credential_fixture_snapshot(&storage.read_run_events(&run).await.unwrap());
    let actor = LedgerActor {
        expected_placement_event: None,
        member: Some(member.clone()),
        role: Some(role.clone()),
        session_id: Some(binding.session_id.clone()),
    };
    let task = |id: &str, assignment_id: &str| {
        event(
            id,
            actor.clone(),
            RunTransition::IssueTask {
                by: member.clone(),
                task: Task {
                    id: TaskId(assignment_id.into()),
                    member: member.clone(),
                    summary: "Check the Worker fence".into(),
                    touching: vec![],
                    acceptance: vec!["Admit input once".into()],
                },
            },
        )
    };
    let mut checkpoints = vec![initial];
    let progress = [
        task("worker-fence-progress", "progress"),
        event(
            "worker-fence-report",
            actor.clone(),
            RunTransition::RecordReport {
                task: TaskId("progress".into()),
                report: Report {
                    id: ReportId("progress-report".into()),
                    kind: ReportKind::Progress,
                    by: member.clone(),
                },
            },
        ),
        task("worker-fence-next", "next"),
    ];
    for entry in progress {
        if matches!(entry.event.transition, RunTransition::RecordReport { .. }) {
            storage
                .append_bound_member_report(&entry, &binding, "Fixture report")
                .await
                .unwrap();
        } else {
            storage
                .append_bound_member_command(&entry, &binding)
                .await
                .unwrap();
        }
        let expected = credential_fixture_snapshot(&storage.read_run_events(&run).await.unwrap());
        let mut transaction = storage.begin_ledger_write().await.unwrap();
        for (snapshot, sequence) in &checkpoints {
            let mut actual = snapshot.clone();
            let replacement =
                advance_credential_snapshot(&mut transaction, &mut actual, *sequence, expected.1)
                    .await
                    .unwrap();
            assert!(replacement.is_none());
            assert_eq!(actual, expected.0);
        }
        transaction.finish(Ok(())).await.unwrap();
        checkpoints.push(expected);
    }

    let simple = task("worker-fence-simple", "simple");
    let simple_delivery = DeliveryId("delivery:worker-fence-simple".into());
    let simple_result = storage
        .append_task_fenced_delivery(&simple, &binding, |_, _| {
            Err(DeliveryDeferralReason::WorkerUnavailable)
        })
        .await
        .unwrap();
    assert_eq!(
        simple_result
            .projection
            .delivery_deferral_reason(&simple_delivery),
        Some(DeliveryDeferralReason::WorkerUnavailable)
    );
    assert!(
        !simple_result
            .projection
            .delivery_is_pending(&simple_delivery)
    );
    assert_eq!(
        storage
            .read_run_events(&run)
            .await
            .unwrap()
            .last()
            .unwrap()
            .schema_version,
        SCHEMA_VERSION
    );

    let historical = task("worker-fence-legacy-offer", "legacy-offer");
    let historical_delivery = DeliveryId("delivery:worker-fence-legacy-offer".into());
    let historical_result = storage
        .append_task_delivery(&historical, &binding, |_| Ok("legacy-generation".into()))
        .await
        .unwrap();
    assert!(
        historical_result
            .projection
            .delivery_is_pending(&historical_delivery)
    );
    assert!(matches!(
        &storage.read_run_events(&run).await.unwrap().last().unwrap().entry.event.transition,
        RunTransition::ReserveDeliveryOffer { delivery, generation }
            if delivery == &historical_delivery && generation == "legacy-generation"
    ));

    let before_rejection = storage.read_run_events(&run).await.unwrap();
    let create_task = task("worker-fence-assign", "worker-fence-assignment");
    assert_eq!(
        storage
            .append_task_fenced_delivery(&create_task, &binding, |_, _| {
                Ok(("generation".into(), true))
            })
            .await,
        Err(LedgerError::EventKindUnavailable)
    );
    assert_eq!(
        storage.read_run_events(&run).await.unwrap(),
        before_rejection
    );
    let mut writer = storage.begin_ledger_write().await.unwrap();
    for version in [DETAILED_DEFERRAL_VERSION, CODEX_THREAD_DEFERRAL_VERSION] {
        assert_eq!(
            require_active(
                &mut writer,
                GatedEventKind::DeliveryDeferred.name(),
                version
            )
            .await,
            Err(LedgerError::EventKindUnavailable)
        );
    }
    writer.finish(Ok(())).await.unwrap();
    let early_offline = task("worker-fence-early-offline", "early-offline");
    let result = storage
        .append_task_fenced_delivery(&early_offline, &binding, |_, _| {
            Err(DeliveryDeferralReason::WorkerOffline)
        })
        .await
        .unwrap();
    let early_delivery = DeliveryId("delivery:worker-fence-early-offline".into());
    assert!(!result.projection.delivery_is_pending(&early_delivery));
    assert_eq!(
        result.projection.delivery_deferral_reason(&early_delivery),
        Some(DeliveryDeferralReason::WorkerUnavailable)
    );

    let mut activation = storage.begin_ledger_write().await.unwrap();
    activate_fixture_gate(
        &mut activation,
        GatedEventKind::DeliveryFencedOfferReserved.name(),
        FENCED_OFFER_VERSION,
    )
    .await;
    activation.finish(Ok(())).await.unwrap();

    storage
        .append_task_fenced_delivery(&create_task, &binding, |_, _| {
            Ok(("generation".into(), true))
        })
        .await
        .unwrap();
    let seat_matches = |current: &Run| {
        !current.is_ended()
            && current.occupant(&role) == Some(&member)
            && current.seat_binding(&member) == Some(&binding)
    };
    assert_eq!(
        storage
            .with_member_credential_snapshot(
                (
                    checkpoints[0].0.clone(),
                    checkpoints[0].1,
                    (&member, "worker-fence-seat")
                ),
                &binding.node_id,
                origin,
                &digest,
                seat_matches,
                || "issued"
            )
            .await,
        Ok("issued")
    );

    let delivery = DeliveryId("delivery:worker-fence-assign".into());
    let mut bind = event(
        "worker-fence-bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: binding.session_id.clone(),
                token_digest: [24; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some(binding.node_id.clone());
    bind.causation_id = Some(delivery.0.clone());
    let credential = Some((origin, &digest));
    assert!(matches!(
        storage
            .append_worker_delivery_evidence_with_credential(&bind, Some("old"), credential, || Ok(
                ()
            ))
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryOfferGenerationMismatch
        )),
    ));
    assert!(matches!(
        storage
            .append_worker_deferral_with_credential(
                &delivery,
                (&binding.node_id, "old"),
                DeliveryDeferralReason::NoEligibleNativeRoute,
                2,
                (None, credential, None),
                || Ok(()),
            )
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryOfferGenerationMismatch
        )),
    ));
    let prior_rows = storage.read_run_events(&run).await.unwrap().len();
    let (saved, statements, rows) = member_discovery_tests::counted_rows(
        storage.append_worker_delivery_evidence_with_credential(
            &bind,
            Some("generation"),
            credential,
            || Ok(()),
        ),
    )
    .await;
    let saved = saved.unwrap();
    assert_eq!(
        statements, 1,
        "generation validation and Bind share one history read"
    );
    assert!(
        rows <= prior_rows,
        "Bind must never read more than one full history"
    );
    assert_eq!(
        storage
            .append_worker_delivery_evidence_with_credential(
                &bind,
                Some("generation"),
                credential,
                || Ok(()),
            )
            .await,
        Ok(saved.clone())
    );
    let bound = credential_fixture_snapshot(&storage.read_run_events(&run).await.unwrap());
    assert_eq!(bound.1, saved.sequences[0]);
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    for (snapshot, sequence) in &checkpoints {
        let mut actual = snapshot.clone();
        let replacement =
            advance_credential_snapshot(&mut transaction, &mut actual, *sequence, bound.1)
                .await
                .unwrap();
        assert_eq!(replacement.as_ref(), Some(&bound.0));
    }
    transaction.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage
            .with_member_credential_snapshot(
                (bound.0.clone(), bound.1, (&member, "worker-fence-seat")),
                &binding.node_id,
                origin,
                &digest,
                |_| panic!("the current sequence needs no seat replay"),
                || "issued"
            )
            .await,
        Ok("issued")
    );

    let admit = || {
        storage.append_delivery_input_with_credential(
            &delivery,
            &binding.node_id,
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: &binding.session_id,
                bind_event_id: &bind.event_id,
            },
            (60_000, 0),
            credential,
            |_| Ok(()),
        )
    };
    let (left, right) = tokio::join!(admit(), admit());
    let (accepted, rejected) = if left.is_ok() {
        (left, right)
    } else {
        (right, left)
    };
    assert!(accepted.unwrap().is_some());
    assert_eq!(
        rejected,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputAlreadyAdmitted
        ))
    );
    storage
        .append_task_fenced_delivery(&create_task, &binding, |_, _| {
            panic!("admitted input cannot be reoffered")
        })
        .await
        .unwrap();

    let oversized = task("worker-fence-oversized", "oversized");
    storage
        .append_task_fenced_delivery(&oversized, &binding, |_, _| Ok(("generation".into(), true)))
        .await
        .unwrap();
    let oversized_delivery = DeliveryId("delivery:worker-fence-oversized".into());
    let legacy = event_registry::register_reader_without_payload_size_version(&storage).await;
    let current = storage.register_ledger_reader().await.unwrap();
    let offline = task("worker-fence-offline", "offline");
    storage
        .append_task_fenced_delivery(&offline, &binding, |_, _| {
            Err(DeliveryDeferralReason::WorkerOffline)
        })
        .await
        .unwrap();
    let offline_event = storage.read_run_events(&run).await.unwrap().pop().unwrap();
    assert_eq!(offline_event.schema_version, SCHEMA_VERSION);
    assert!(matches!(
        offline_event.entry.event.transition,
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::WorkerUnavailable,
            ..
        }
    ));
    let defer_oversized = || {
        storage.append_worker_deferral_with_credential(
            &oversized_delivery,
            (&binding.node_id, "generation"),
            DeliveryDeferralReason::PayloadTooLarge,
            3,
            (None, credential, None),
            || Ok(()),
        )
    };
    let before_deferral = storage.read_run_events(&run).await.unwrap();
    let rejected = defer_oversized().await;
    let after_deferral = storage.read_run_events(&run).await.unwrap();
    assert_eq!(rejected, Err(LedgerError::EventKindUnavailable));
    assert_eq!(after_deferral, before_deferral);

    legacy.retire().await.unwrap();
    let no_socket = task("worker-fence-no-socket", "no-socket");
    storage
        .append_task_fenced_delivery(&no_socket, &binding, |_, _| Ok(("generation".into(), true)))
        .await
        .unwrap();
    let no_socket_delivery = DeliveryId("delivery:worker-fence-no-socket".into());
    let defer_no_socket = |reason| {
        storage.append_worker_deferral_with_credential(
            &no_socket_delivery,
            (&binding.node_id, "generation"),
            reason,
            3,
            (None, credential, None),
            || Ok(()),
        )
    };
    let mut warm = storage.begin_ledger_write().await.unwrap();
    warm.0.current_writer_history(&run).await.unwrap();
    warm.finish(Ok(())).await.unwrap();
    let (saved_detail, reads, rows) = member_discovery_tests::counted_rows(defer_no_socket(
        DeliveryDeferralReason::NativeSocketMissing,
    ))
    .await;
    assert_eq!((reads, rows), (1, 0), "deferral must only read the suffix");
    let saved_detail = saved_detail.unwrap().unwrap();
    assert_eq!(
        defer_no_socket(DeliveryDeferralReason::NoEligibleNativeRoute).await,
        Ok(Some((saved_detail.0.clone(), None)))
    );
    assert_eq!(
        defer_no_socket(DeliveryDeferralReason::NativeExecutableMissing).await,
        Err(LedgerError::CommandConflict)
    );
    let detail_event = storage.read_run_events(&run).await.unwrap().pop().unwrap();
    assert_eq!(detail_event.entry.event_id, saved_detail.0);
    assert_eq!(detail_event.schema_version, DETAILED_DEFERRAL_VERSION);
    assert!(matches!(
        detail_event.entry.event.transition,
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::NativeSocketMissing,
            ..
        }
    ));
    let codex = task("worker-fence-codex-store", "codex-store");
    storage
        .append_task_fenced_delivery(&codex, &binding, |_, _| Ok(("generation".into(), true)))
        .await
        .unwrap();
    let codex_delivery = DeliveryId("delivery:worker-fence-codex-store".into());
    storage
        .append_worker_deferral_with_credential(
            &codex_delivery,
            (&binding.node_id, "generation"),
            DeliveryDeferralReason::CodexThreadMissing,
            3,
            (None, credential, None),
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    let events = storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        events.last().unwrap().schema_version,
        CODEX_THREAD_DEFERRAL_VERSION
    );
    let restored = Run::replay(
        &events
            .into_iter()
            .map(|event| event.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(
        restored.delivery_deferral_reason(&codex_delivery),
        Some(DeliveryDeferralReason::CodexThreadMissing)
    );
    assert_eq!(restored.codex_store_deferrals().count(), 1);

    let before_deferral = storage.read_run_events(&run).await.unwrap();
    let saved = defer_oversized().await.unwrap().unwrap();
    assert_eq!(defer_oversized().await, Ok(Some((saved.0.clone(), None))));
    let events = storage.read_run_events(&run).await.unwrap();
    assert_eq!(events.len(), before_deferral.len() + 1);
    let last = events.last().unwrap();
    assert_eq!(last.entry.event_id, saved.0);
    assert_eq!(last.schema_version, PAYLOAD_SIZE_DEFERRAL_VERSION);
    assert!(matches!(
        &last.entry.event.transition,
        RunTransition::DeferDelivery {
            delivery,
            reason: DeliveryDeferralReason::PayloadTooLarge,
            ..
        } if delivery == &oversized_delivery
    ));
    let reissued = task("worker-fence-reoffer", "reoffer-assignment");
    storage
        .append_task_fenced_delivery(&reissued, &binding, |_, _| Ok(("generation".into(), true)))
        .await
        .unwrap();
    let reoffer_id = DeliveryId("delivery:worker-fence-reoffer".into());
    let before_reoffer = storage.read_run_events(&run).await.unwrap();
    let middle = before_reoffer
        .iter()
        .find(|event| event.entry.event_id == reoffer_id.0)
        .unwrap()
        .sequence;

    let other = SeatBinding {
        node_id: "other-node".into(),
        ..binding.clone()
    };
    for (team, destination) in [("other", &other), ("ended", &binding)] {
        member_discovery_tests::seed(&storage, team, destination, false).await;
        let task = TaskId(format!("task:{team}"));
        let delivery = DeliveryId(format!("delivery:{team}"));
        let member = MemberId("member".into());
        let mut events = vec![
            (
                format!("issue-{team}"),
                RunTransition::IssueTask {
                    by: member.clone(),
                    task: Task {
                        id: task.clone(),
                        member,
                        summary: "Check reoffer scope".into(),
                        touching: vec![],
                        acceptance: vec![],
                    },
                },
            ),
            (
                delivery.0.clone(),
                RunTransition::RegisterDelivery {
                    delivery: delivery.clone(),
                    task: task.clone(),
                    destination: destination.clone(),
                },
            ),
            (
                format!("reserve-{team}"),
                RunTransition::ReserveFencedDeliveryOffer {
                    delivery,
                    generation: "generation".into(),
                    previous_generation: None,
                },
            ),
        ];
        if team == "ended" {
            events.extend([
                (
                    "cancel-ended".into(),
                    RunTransition::CancelTask {
                        task,
                        reason: "Finished the fixture".into(),
                    },
                ),
                ("end-fixture".into(), RunTransition::End),
            ]);
        }
        delivery_scan_tests::append_events(&storage, team, destination, events).await;
    }
    let mut warm = storage.begin_ledger_write().await.unwrap();
    warm.0.current_writer_history(&run).await.unwrap();
    warm.finish(Ok(())).await.unwrap();
    let mut skipped = HashSet::new();
    let (scan, reads, rows) = member_discovery_tests::counted_rows(storage.scan_delivery_recovery(
        &binding.node_id,
        "replacement",
        0,
        &mut skipped,
    ))
    .await;
    let DeliveryRecoveryScan {
        through: watermark,
        reoffers: candidates,
        ..
    } = scan.unwrap();
    assert!(skipped.is_empty());
    assert_eq!((reads, rows), (0, 0), "an exact cached Team needs no read");
    let DeliveryRecoveryScan {
        through: same_watermark,
        reoffers: subsequent,
        ..
    } = storage
        .scan_delivery_recovery(&binding.node_id, "replacement", watermark, &mut skipped)
        .await
        .unwrap();
    assert_eq!(same_watermark, watermark);
    assert!(subsequent.is_empty());
    assert_eq!(
        candidates
            .iter()
            .filter(|offer| offer.delivery == reoffer_id)
            .count(),
        1
    );
    assert!(candidates.iter().all(|offer| offer.run == run));
    let DeliveryRecoveryScan {
        through: same_watermark,
        reoffers: remaining,
        ..
    } = storage
        .scan_delivery_recovery(&binding.node_id, "replacement", middle, &mut skipped)
        .await
        .unwrap();
    assert_eq!(same_watermark, watermark);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].delivery, reoffer_id);
    let other_offers = storage
        .scan_delivery_recovery(&other.node_id, "replacement", middle, &mut skipped)
        .await
        .unwrap()
        .reoffers;
    assert_eq!(other_offers.len(), 1);
    assert_eq!(other_offers[0].delivery.0, "delivery:other");
    let candidate = candidates
        .iter()
        .find(|offer| offer.delivery == reoffer_id)
        .unwrap();
    let before_reoffer = storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        storage
            .reserve_delivery_reoffer(candidate, "replacement", (origin, &[99; 32]), None, || {
                panic!("unregistered credentials must not reach the live check")
            })
            .await,
        Err(LedgerError::WorkerCredentialRejected)
    );
    assert_eq!(
        storage
            .reserve_delivery_reoffer(candidate, "replacement", (origin, &digest), None, || {
                Err(LedgerError::WorkerDeliveryConnectionExpired)
            })
            .await,
        Err(LedgerError::WorkerDeliveryConnectionExpired)
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), before_reoffer);
    let (offer, _, rows) = member_discovery_tests::counted_rows(storage.reserve_delivery_reoffer(
        candidate,
        "replacement",
        (origin, &digest),
        None,
        || Ok(()),
    ))
    .await;
    assert!(matches!(
        offer.unwrap(),
        DeliveryReofferReservation::Reserved(_)
    ));
    assert!(rows <= 1, "Task reoffer decoded {rows} history rows");
    assert_eq!(
        storage
            .reserve_delivery_reoffer(candidate, "replacement", (origin, &digest), None, || {
                panic!("a stale reservation must not reach the live check")
            })
            .await,
        Ok(DeliveryReofferReservation::Obsolete)
    );
    let after_reoffer = storage.read_run_events(&run).await.unwrap();
    assert_eq!(
        &after_reoffer[..before_reoffer.len()],
        before_reoffer.as_slice()
    );
    assert_eq!(after_reoffer.len(), before_reoffer.len() + 1);
    assert!(matches!(
        &after_reoffer.last().unwrap().entry.event.transition,
        RunTransition::ReserveFencedDeliveryOffer { delivery, generation, previous_generation }
            if delivery == &reoffer_id && generation == "replacement"
                && previous_generation.as_deref() == Some("generation")
    ));

    current.retire().await.unwrap();

    assert!(
        storage
            .revoke_worker_registration(&binding.node_id)
            .await
            .unwrap()
    );
    assert_eq!(admit().await, Err(LedgerError::WorkerCredentialRejected));

    let retained = storage.read_run_events(&run).await.unwrap();
    let (before_reopen, _) = credential_fixture_snapshot(&retained);
    drop(storage);
    let reopened = Storage::open_ledger(
        url,
        crate::MigrationMode::Startup {
            budget: std::time::Duration::from_secs(10),
        },
    )
    .await
    .unwrap();
    let reader = reopened.register_ledger_reader().await.unwrap();
    let reopened_events = reopened.read_run_events(&run).await.unwrap();
    assert_eq!(reopened_events, retained);
    let (after_reopen, _) = credential_fixture_snapshot(&reopened_events);
    assert_eq!(after_reopen, before_reopen);
    assert!(after_reopen.delivery_is_pending(&historical_delivery));
    assert_eq!(
        after_reopen.fenced_delivery_generation(&historical_delivery),
        None
    );
    for (id, reason) in [
        (simple_delivery, DeliveryDeferralReason::WorkerUnavailable),
        (
            DeliveryId("delivery:worker-fence-offline".into()),
            DeliveryDeferralReason::WorkerUnavailable,
        ),
        (
            no_socket_delivery,
            DeliveryDeferralReason::NativeSocketMissing,
        ),
        (codex_delivery, DeliveryDeferralReason::CodexThreadMissing),
        (oversized_delivery, DeliveryDeferralReason::PayloadTooLarge),
    ] {
        assert_eq!(after_reopen.delivery_deferral_reason(&id), Some(reason));
    }
    reader.retire().await.unwrap();
}

#[cfg(test)]
#[tokio::test]
async fn both_ledger_backends_support_member_credentials_and_delivery_receipts() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let sqlite = Storage::connect(sqlite_fixture.url()).await.unwrap();
    assert!(sqlite.supports_member_credentials());
    assert!(sqlite.supports_delivery_receipts());

    #[expect(
        clippy::disallowed_methods,
        reason = "This storage test constructs a pool without opening a database connection."
    )]
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgresql://localhost/azami")
        .unwrap();
    let postgres = Storage::from_pool(Pool::Postgres(pool));
    assert!(postgres.supports_member_credentials());
    assert!(postgres.supports_delivery_receipts());
}

#[cfg(test)]
#[tokio::test]
async fn rejected_ledger_writes_wait_for_writer_rollback() {
    use azami_formation::{Report, ReportId, ReportKind, Task};
    use sqlx::SqlitePool;
    use std::future::{Future, poll_fn};
    use std::sync::{Arc, mpsc};
    use std::task::Poll;
    use tokio::sync::Notify;

    async fn observe_rollback<T>(
        pool: &SqlitePool,
        rejected: impl Future<Output = T>,
    ) -> (bool, T) {
        let rollback_entered = Arc::new(Notify::new());
        let (finish_rollback, release) = mpsc::channel();
        let mut connection = pool.acquire().await.unwrap();
        connection.lock_handle().await.unwrap().set_rollback_hook({
            let entered = Arc::clone(&rollback_entered);
            move || {
                entered.notify_one();
                let _ = release.recv();
            }
        });
        drop(connection);

        tokio::pin!(rejected);
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let returned_early = tokio::time::timeout_at(deadline, async {
            tokio::select! {
                biased;
                value = &mut rejected => Some(value),
                () = rollback_entered.notified() => {
                    poll_fn(|cx| Poll::Ready(match rejected.as_mut().poll(cx) {
                        Poll::Ready(value) => Some(value),
                        Poll::Pending => None,
                    })).await
                }
            }
        })
        .await
        .expect("timed out waiting for the rejected-writer rollback hook");
        finish_rollback.send(()).unwrap();
        match returned_early {
            Some(result) => (true, result),
            None => (
                false,
                tokio::time::timeout_at(deadline, rejected)
                    .await
                    .expect("timed out waiting for the rejected writer to finish rolling back"),
            ),
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("deferral.sqlite");
    let mut early_rejections = Vec::new();
    for url in [
        "sqlite://:memory:".to_owned(),
        format!("sqlite://{}?mode=rwc", path.display()),
    ] {
        #[expect(
            clippy::disallowed_methods,
            reason = "This storage test pins one connection to control its rollback hook."
        )]
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .unwrap();
        let storage = Storage::from_pool(Pool::Sqlite(pool.clone()));
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let run = RunId("run".into());
        let member = MemberId("lead-member".into());
        let role = RoleId("lead".into());
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        let actor = LedgerActor {
            expected_placement_event: None,
            member: Some(member.clone()),
            role: Some(role.clone()),
            session_id: Some(binding.session_id.clone()),
        };
        let event = |id: &str, command: &str, actor, transition| NewLedgerEvent {
            event_id: id.into(),
            occurred_at: 1,
            source_at: None,
            node_id: None,
            command_id: Some(command.into()),
            causation_id: None,
            actor,
            event: RunEvent {
                run: run.clone(),
                transition,
            },
        };
        let start = v1::fixture_start();
        storage
            .append_seating_command(
                &[
                    event(
                        "start",
                        "start",
                        LedgerActor::default(),
                        RunTransition::StartWithSeating {
                            name: None,
                            start: Box::new(start),
                            operator_id: "operator".into(),
                            communication_tag: None,
                            source_run: None,
                            seats: 1,
                        },
                    ),
                    event(
                        "seat",
                        "start",
                        LedgerActor::default(),
                        RunTransition::ChangeSeat(SeatingChange::Add {
                            role,
                            member: member.clone(),
                            binding: binding.clone(),
                        }),
                    ),
                ],
                &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
                None,
                |_| true,
            )
            .await
            .unwrap();
        storage
            .append_task_delivery(
                &event(
                    "assign",
                    "assign",
                    actor.clone(),
                    RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: TaskId("task".into()),
                            member: member.clone(),
                            summary: "Check the fixture".into(),
                            touching: vec![],
                            acceptance: vec!["Pass the check".into()],
                        },
                    },
                ),
                &binding,
                |_| Ok("original-generation".into()),
            )
            .await
            .unwrap();

        let delivery = DeliveryId("delivery:assign".into());
        let reason = DeliveryDeferralReason::NoEligibleNativeRoute;
        let (returned_early, rejection) = observe_rollback(
            &pool,
            storage.append_worker_delivery_deferral(
                &delivery,
                ("node", "wrong-generation"),
                reason,
                2,
                None,
                || Ok(()),
            ),
        )
        .await;
        if returned_early {
            early_rejections.push(("deferral", url.clone()));
        }
        assert_eq!(
            rejection,
            Err(LedgerError::DeliveryTransition(
                TransitionError::DeliveryOfferGenerationMismatch
            ))
        );
        assert_eq!(
            storage
                .append_worker_delivery_deferral(
                    &delivery,
                    ("node", "original-generation"),
                    reason,
                    3,
                    None,
                    || Ok(()),
                )
                .await
                .unwrap(),
            Some("worker-delivery-deferral:delivery:assign".into())
        );

        let task = TaskId("task".into());
        let report = event(
            "report",
            "report",
            actor.clone(),
            RunTransition::RecordReport {
                task: task.clone(),
                report: Report {
                    id: ReportId("result".into()),
                    kind: ReportKind::Result,
                    by: member.clone(),
                },
            },
        );
        storage
            .append_bound_member_report(&report, &binding, "Fixture result")
            .await
            .unwrap();
        let close = |command, task| {
            event(
                command,
                command,
                actor.clone(),
                RunTransition::CloseTask {
                    by: member.clone(),
                    task,
                },
            )
        };
        let before_close =
            credential_fixture_snapshot(&storage.read_run_events(&run).await.unwrap());
        storage
            .append_bound_member_command(&close("close", task.clone()), &binding)
            .await
            .unwrap();
        let conflicting_retry = close("close", TaskId("different".into()));
        let (returned_early, rejection) = observe_rollback(
            &pool,
            storage.append_bound_member_command(&conflicting_retry, &binding),
        )
        .await;
        if returned_early {
            early_rejections.push(("closure replay conflict", url.clone()));
        }
        assert_eq!(rejection, Err(LedgerError::CommandConflict));
        let new_close = close("new-close", task);
        assert_eq!(
            storage
                .append_bound_member_command(&new_close, &binding)
                .await,
            Err(LedgerError::TaskClosure(TransitionError::TaskClosed))
        );

        let origin = "https://worker.example.test";
        let worker_digest = [2; 32];
        crate::test_fixtures::seed_enrolled_worker(&storage, "node", origin, &worker_digest)
            .await
            .unwrap();
        for (digest, expected) in [
            ([0; 32], LedgerError::WorkerCredentialRejected),
            (worker_digest, LedgerError::SeatBindingChanged),
        ] {
            let (returned_early, rejection) = observe_rollback(
                &pool,
                storage.with_member_credential_snapshot(
                    (before_close.0.clone(), before_close.1, (&member, "seat")),
                    "node",
                    origin,
                    &digest,
                    |_| false,
                    || panic!("a rejected credential snapshot must not issue a credential"),
                ),
            )
            .await;
            if returned_early {
                early_rejections.push((expected.code(), url.clone()));
            }
            assert_eq!(rejection, Err::<(), _>(expected));
        }
    }
    assert!(
        early_rejections.is_empty(),
        "rejection preceded rollback completion: {early_rejections:?}"
    );
}

#[cfg(test)]
#[tokio::test]
async fn reading_an_unfamiliar_event_schema_fails() {
    let directory = tempfile::Builder::new()
        .prefix("azami-storage-")
        .tempdir()
        .unwrap();
    let database = directory.path().join("ledger.db");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let Pool::Sqlite(pool) = &storage.pool else {
        unreachable!()
    };
    sqlx::query(
        "INSERT INTO azami_ledger_events
         (event_id, run_id, event_type, schema_version, occurred_at, transition)
         VALUES ('future', 'run', 'future_event', 2, 0, '{}')",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        storage.read_run_events(&RunId("run".into())).await,
        Err(LedgerError::UnsupportedSchemaVersion(2))
    );
}

#[cfg(test)]
#[tokio::test]
async fn replays_a_version_one_end_with_tagged_actor() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ended.sqlite");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
        .await
        .unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let Pool::Sqlite(pool) = &storage.pool else {
        unreachable!();
    };

    let _reader = storage.register_ledger_reader().await.unwrap();
    let actor = SeatingActor::Operator {
        operator_id: "owning-operator".into(),
    };
    let entry = NewLedgerEvent {
        event_id: "start".into(),
        occurred_at: 0,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some("start".into()),
        causation_id: None,
        event: RunEvent {
            run: RunId("run".into()),
            transition: RunTransition::StartWithSeating {
                name: Some(azami_formation::TeamName::parse("ended").unwrap()),
                start: Box::new(v1::fixture_start()),
                operator_id: "owning-operator".into(),
                communication_tag: None,
                source_run: None,
                seats: 1,
            },
        },
    };
    let mut seat = entry.clone();
    seat.event_id = "seat".into();
    seat.event.transition = RunTransition::ChangeSeat(SeatingChange::Add {
        role: RoleId("lead".into()),
        member: MemberId("lead".into()),
        binding: SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        },
    });
    storage
        .append_seating_command(&[entry, seat], &actor, None, |_| true)
        .await
        .unwrap();
    let end = v1::encode(&RunTransition::End).unwrap();
    assert_eq!(end, r#"{"run_ended":{}}"#);
    sqlx::query(
        "INSERT INTO azami_ledger_events
         (event_id, run_id, event_type, schema_version, occurred_at, transition,
          actor_kind, actor_operator_id)
         VALUES ('end', 'run', 'run_ended', 1, 1, ?, 'operator', 'owning-operator')",
    )
    .bind(end)
    .execute(pool)
    .await
    .unwrap();
    let records = storage.read_run_events(&RunId("run".into())).await.unwrap();
    assert_eq!(
        records[2].seating_actor,
        Some(SeatingActor::Operator {
            operator_id: "owning-operator".into(),
        }),
    );
    let events: Vec<_> = records
        .into_iter()
        .map(|record| record.entry.event)
        .collect();
    assert!(Run::replay(&events).unwrap().is_ended());
}

#[cfg(test)]
mod baseline_encoding_tests;
#[cfg(test)]
mod delivery_scan_tests;
#[cfg(test)]
mod member_discovery_tests;

/// Command metadata supplied by the server after authenticating the caller
/// and authorizing access to the repository.
/// The actor is derived from that authenticated identity.
pub struct SeatingCommand<'a> {
    pub run: &'a RunId,
    pub command_id: &'a str,
    pub occurred_at: i64,
    pub actor: &'a SeatingActor,
}

/// Identify one event by its index in a seating command batch.
#[must_use]
pub fn seating_event_id(command: &str, index: usize) -> String {
    format!("seating:{command}:{index}")
}

/// Build the canonical event batch for a seating command.
pub fn seating_entries(
    command: &SeatingCommand<'_>,
    header: RunTransition,
    changes: impl IntoIterator<Item = RunTransition>,
) -> Vec<NewLedgerEvent> {
    std::iter::once(header)
        .chain(changes)
        .enumerate()
        .map(|(index, transition)| NewLedgerEvent {
            event_id: seating_event_id(command.command_id, index),
            occurred_at: command.occurred_at,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: match command.actor {
                SeatingActor::EnrolledWorker { node_id } => Some(node_id.clone()),
                SeatingActor::Member { .. } => match &transition {
                    RunTransition::StartWithSeating { start, .. } => start
                        .enrolled_create
                        .as_ref()
                        .map(|source| source.node_id.clone()),
                    _ => None,
                },
                _ => None,
            },
            command_id: Some(command.command_id.to_owned()),
            causation_id: None,
            event: RunEvent {
                run: command.run.clone(),
                transition,
            },
        })
        .collect()
}
