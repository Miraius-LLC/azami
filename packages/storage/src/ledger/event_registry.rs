//! Reader admission and monotonic activation of versioned Event writes.

use std::sync::RwLock;
use std::time::Duration;

use sqlx::{PgPool, Sqlite, Transaction};
use tokio::time::{Instant, sleep_until, timeout_at};

use super::{
    LedgerConnection, LedgerError, LedgerWriteTx, NATIVE_BIND_VERSION,
    PAYLOAD_SIZE_DEFERRAL_VERSION, SCHEMA_VERSION, WriterAcquisitionFailure, database_time_ms,
    report_content, seating,
};
use crate::{Backend, Pool, Storage};

const LEASE: Duration = Duration::from_secs(30);
const RENEWAL_RETRY_DELAY: Duration = Duration::from_millis(250);

#[cfg(test)]
tokio::task_local! {
    static TEST_RENEWAL_RETRYING: std::sync::Arc<tokio::sync::Notify>;
}

#[derive(Clone, Copy)]
pub(super) enum GatedEventKind {
    DeliveryFencedOfferReserved,
    RunStartedWithCommunication,
    RunStartedWithName,
    TeamRenamed,
    RunEnded,
    SeatingPlanApplied,
    RunRolesAdded,
    MemberSeatedWithActor,
    MemberUnseated,
    MemberTransferred,
    MemberReseated,
    MemberRebound,
    MemberSessionAttached,
    MessageNoticeRebound,
    AssignmentHandedOverByOperator,
    AssignmentCanceled,
    // Delivery codecs extend schema version 1 without a database migration.
    // Old readers can keep serving before activation. Their live leases block
    // new writes, and admission rejects them once the new kinds are active.
    DeliveryRegistered,
    CancellationNoticeRegistered,
    MessageNoticeRegistered,
    OperatorMessageRecorded,
    MessageNoticeRetryScheduled,
    CancellationNoticeUnsupported,
    DeliverySuccessorRegistered,
    DeliveryReboundRegistered,
    DeliveryRecoveryObserved,
    DeliverySessionBound,
    DeliveryReceiptRecorded,
    DeliveryDeferred,
    DeliveryCapacityDeferred,
    DeliveryOfferReserved,
    DeliveryInputAdmitted,
    DeliveryInputAbandoned,
    DeliveryInputNotSent,
    DeliveryReceiptAfterEnd,
}

impl GatedEventKind {
    const ALL: [Self; 33] = [
        Self::RunStartedWithCommunication,
        Self::RunStartedWithName,
        Self::TeamRenamed,
        Self::RunEnded,
        Self::SeatingPlanApplied,
        Self::RunRolesAdded,
        Self::MemberSeatedWithActor,
        Self::MemberUnseated,
        Self::MemberTransferred,
        Self::MemberReseated,
        Self::MemberRebound,
        Self::MemberSessionAttached,
        Self::MessageNoticeRebound,
        Self::AssignmentHandedOverByOperator,
        Self::AssignmentCanceled,
        Self::DeliveryRegistered,
        Self::CancellationNoticeRegistered,
        Self::MessageNoticeRegistered,
        Self::OperatorMessageRecorded,
        Self::MessageNoticeRetryScheduled,
        Self::CancellationNoticeUnsupported,
        Self::DeliverySuccessorRegistered,
        Self::DeliveryReboundRegistered,
        Self::DeliveryRecoveryObserved,
        Self::DeliverySessionBound,
        Self::DeliveryReceiptRecorded,
        Self::DeliveryDeferred,
        Self::DeliveryCapacityDeferred,
        Self::DeliveryOfferReserved,
        Self::DeliveryInputAdmitted,
        Self::DeliveryInputAbandoned,
        Self::DeliveryInputNotSent,
        Self::DeliveryReceiptAfterEnd,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::RunStartedWithName => "run_started_with_name",
            Self::TeamRenamed => "team_renamed",
            Self::RunStartedWithCommunication => "run_started_with_communication",
            Self::RunEnded => "run_ended",
            Self::RunRolesAdded => "run_roles_added",
            Self::SeatingPlanApplied => "seating_plan_applied",
            Self::MemberSeatedWithActor => "member_seated_with_actor",
            Self::MemberUnseated => "member_unseated",
            Self::MemberTransferred => "member_transferred",
            Self::MemberReseated => "member_reseated",
            Self::MemberSessionAttached => "member_session_attached",
            Self::MemberRebound => "member_rebound",
            Self::MessageNoticeRebound => "message_notice_rebound",
            Self::AssignmentHandedOverByOperator => "assignment_handed_over_by_operator",
            Self::AssignmentCanceled => "assignment_canceled",
            Self::DeliverySuccessorRegistered => "delivery_successor_registered",
            Self::DeliveryReboundRegistered => "delivery_rebound_registered",
            Self::DeliveryRecoveryObserved => "delivery_recovery_observed",
            Self::CancellationNoticeUnsupported => "cancellation_notice_unsupported",
            Self::CancellationNoticeRegistered => "cancellation_notice_registered",
            Self::MessageNoticeRegistered => "message_notice_registered",
            Self::OperatorMessageRecorded => "operator_message_recorded",
            Self::MessageNoticeRetryScheduled => "message_notice_retry_scheduled",
            Self::DeliveryRegistered => "delivery_registered",
            Self::DeliverySessionBound => "delivery_session_bound",
            Self::DeliveryReceiptRecorded => "delivery_receipt_recorded",
            Self::DeliveryDeferred => "delivery_deferred",
            Self::DeliveryCapacityDeferred => "delivery_capacity_deferred",
            Self::DeliveryOfferReserved => "delivery_offer_reserved",
            Self::DeliveryFencedOfferReserved => "delivery_fenced_offer_reserved",
            Self::DeliveryInputAdmitted => "delivery_input_admitted",
            Self::DeliveryInputNotSent => "delivery_input_not_sent",
            Self::DeliveryInputAbandoned => "delivery_input_abandoned",
            Self::DeliveryReceiptAfterEnd => "delivery_receipt_after_end",
        }
    }
}

pub(super) fn owned_delivery_event_versions() -> impl Iterator<Item = (&'static str, i64)> {
    [
        (
            GatedEventKind::DeliverySessionBound,
            super::OWNED_BIND_VERSION,
        ),
        (
            GatedEventKind::DeliveryReceiptRecorded,
            super::OWNED_DELIVERY_VERSION,
        ),
        (
            GatedEventKind::DeliveryReceiptAfterEnd,
            super::OWNED_DELIVERY_VERSION,
        ),
        (
            GatedEventKind::DeliveryInputNotSent,
            super::OWNED_DELIVERY_VERSION,
        ),
    ]
    .into_iter()
    .map(|(kind, version)| (kind.name(), version))
}

// These pairs require reader agreement before the writer can activate them.
fn gated_event_versions() -> impl Iterator<Item = (&'static str, i64)> {
    GatedEventKind::ALL
        .into_iter()
        .map(|kind| (kind.name(), SCHEMA_VERSION))
        .chain([
            // Writers without the restart table's hold checks must retire
            // before the first reservation, even though it isn't an Event.
            (super::managed_restart::READER_CAPABILITY, SCHEMA_VERSION),
            (
                GatedEventKind::RunStartedWithName.name(),
                super::ENROLLED_CREATE_VERSION,
            ),
            (
                GatedEventKind::MemberRebound.name(),
                super::CONTINUATION_REBIND_VERSION,
            ),
            (
                GatedEventKind::MemberRebound.name(),
                super::ADMIN_RECOVERY_REBIND_VERSION,
            ),
            (
                GatedEventKind::DeliveryReboundRegistered.name(),
                super::UNADMITTED_REBIND_VERSION,
            ),
            (
                GatedEventKind::MessageNoticeRebound.name(),
                super::CROSS_PANE_NOTICE_VERSION,
            ),
            (report_content::KIND, report_content::VERSION),
            (
                GatedEventKind::DeliveryInputAbandoned.name(),
                super::SERVER_INPUT_ABANDONMENT_VERSION,
            ),
            (
                GatedEventKind::DeliveryFencedOfferReserved.name(),
                super::FENCED_OFFER_VERSION,
            ),
            (
                GatedEventKind::SeatingPlanApplied.name(),
                seating::INTENT_VERSION,
            ),
            (
                GatedEventKind::DeliverySessionBound.name(),
                NATIVE_BIND_VERSION,
            ),
            (
                GatedEventKind::DeliveryDeferred.name(),
                PAYLOAD_SIZE_DEFERRAL_VERSION,
            ),
            (
                GatedEventKind::DeliveryDeferred.name(),
                super::DETAILED_DEFERRAL_VERSION,
            ),
            (
                GatedEventKind::DeliveryDeferred.name(),
                super::CODEX_THREAD_DEFERRAL_VERSION,
            ),
            (
                GatedEventKind::MessageNoticeRetryScheduled.name(),
                super::message_notices::CODEX_RETRY_VERSION,
            ),
            (
                GatedEventKind::DeliveryInputNotSent.name(),
                super::NOTICE_EXPIRY_VERSION,
            ),
            (super::messages::EVENT_KIND, SCHEMA_VERSION),
        ])
        .chain(owned_delivery_event_versions())
}

#[cfg(test)]
pub(super) async fn register_reader_without_payload_size_version(
    storage: &Storage,
) -> LedgerReaderLease {
    let readable: Vec<_> = gated_event_versions()
        .filter(|pair| {
            *pair
                != (
                    GatedEventKind::DeliveryDeferred.name(),
                    PAYLOAD_SIZE_DEFERRAL_VERSION,
                )
                && *pair
                    != (
                        GatedEventKind::DeliveryDeferred.name(),
                        super::DETAILED_DEFERRAL_VERSION,
                    )
                && *pair
                    != (
                        GatedEventKind::DeliveryDeferred.name(),
                        super::CODEX_THREAD_DEFERRAL_VERSION,
                    )
        })
        .collect();
    advertise(storage, &readable, |_| {}).await.unwrap()
}

#[cfg(test)]
pub(super) async fn register_reader_without_role_addition(
    storage: &Storage,
) -> Result<LedgerReaderLease, LedgerError> {
    let readable: Vec<_> = gated_event_versions()
        .filter(|(kind, _)| *kind != GatedEventKind::RunRolesAdded.name())
        .collect();
    advertise(storage, &readable, |_| {}).await
}

#[cfg(test)]
pub(super) async fn expire_fixture_reader(reader: &LedgerReaderLease) {
    let mut transaction = reader.storage.begin_ledger_write().await.unwrap();
    const EXPIRE: &str = "UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = $1";
    match transaction.connection() {
        LedgerConnection::Sqlite(connection) => {
            sqlx::query(EXPIRE)
                .bind(&reader.id)
                .execute(connection)
                .await
                .unwrap();
        }
        LedgerConnection::Postgres(connection) => {
            sqlx::query(EXPIRE)
                .bind(&reader.id)
                .execute(connection)
                .await
                .unwrap();
        }
    }
    transaction.finish(Ok(())).await.unwrap();
}

pub(super) fn is_gated(kind: &str, version: i64) -> bool {
    gated_event_versions().any(|pair| pair == (kind, version))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewalStage {
    BeforeTransaction,
    AcquireTransaction,
    UpdateRegistration,
    ActivateVersions,
    Commit,
    Rollback,
}

impl RenewalStage {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::BeforeTransaction => "before_transaction",
            Self::AcquireTransaction => "acquire_transaction",
            Self::UpdateRegistration => "update_registration",
            Self::ActivateVersions => "activate_versions",
            Self::Commit => "commit",
            Self::Rollback => "rollback",
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Ledger reader renewal failed while in {}: {error}", .stage.code())]
pub struct ReaderRenewalFailure {
    #[source]
    pub error: Box<LedgerError>,
    pub stage: RenewalStage,
    pub elapsed: Duration,
    pub budget: Option<Duration>,
    pub transaction_error: Option<&'static str>,
    transient_acquisition: bool,
}

impl ReaderRenewalFailure {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self.error.as_ref() {
            LedgerError::ReaderLeaseExpired => "ledger_reader_lease_expired",
            _ => "ledger_reader_renewal_failed",
        }
    }

    #[must_use]
    pub fn next_action(&self) -> &'static str {
        if matches!(*self.error, LedgerError::ReaderLeaseExpired) {
            return "Check database availability and writer contention, restart the server, then run azami server show.";
        }
        match self.stage {
            RenewalStage::Commit => {
                "Check database availability and the unconfirmed COMMIT before restarting."
            }
            RenewalStage::Rollback => {
                "Check the original database error and ROLLBACK before restarting."
            }
            _ => "Check the renewal error and database schema or permissions before restarting.",
        }
    }
}

struct RenewalAttempt {
    stage: RenewalStage,
    transaction_error: Option<&'static str>,
    transient_acquisition: bool,
}

fn transient_writer_acquisition(error: &sqlx::Error) -> bool {
    if matches!(error, sqlx::Error::PoolTimedOut) {
        return true;
    }
    let Some(database) = error.as_database_error() else {
        return false;
    };
    if let Some(postgres) = database.try_downcast_ref::<sqlx::postgres::PgDatabaseError>() {
        return postgres.code() == "55P03";
    }
    database
        .try_downcast_ref::<sqlx::sqlite::SqliteError>()
        .and_then(sqlx::error::DatabaseError::code)
        .and_then(|code| code.parse::<u32>().ok())
        .is_some_and(|code| code & 0xff == 5)
}

impl RenewalAttempt {
    fn acquisition_error(
        &mut self,
        error: &sqlx::Error,
        progress: WriterAcquisitionFailure,
    ) -> LedgerError {
        let transient = transient_writer_acquisition(error);
        match progress {
            WriterAcquisitionFailure::RollingBack => {
                self.stage = RenewalStage::Rollback;
                self.transaction_error = Some(if transient {
                    "ledger_writer_lock_unavailable"
                } else {
                    LedgerError::Write.code()
                });
            }
            WriterAcquisitionFailure::Finished => self.transient_acquisition = transient,
        }
        LedgerError::Write
    }

    async fn finish(
        &mut self,
        transaction: LedgerWriteTx,
        outcome: Result<(), LedgerError>,
        finish: impl AsyncFnOnce(LedgerWriteTx, Result<(), LedgerError>) -> Result<(), LedgerError>,
    ) -> Result<(), LedgerError> {
        self.transaction_error = outcome.as_ref().err().map(LedgerError::code);
        self.stage = if outcome.is_ok() {
            RenewalStage::Commit
        } else {
            RenewalStage::Rollback
        };
        finish(transaction, outcome).await
    }
}

/// A running server's ledger reader registration.
pub struct LedgerReaderLease {
    storage: Storage,
    id: String,
    local_deadline: RwLock<Option<Instant>>,
}

impl Storage {
    /// Register a reader from before owned Delivery Event codecs were available.
    ///
    /// # Errors
    /// Returns an error if the older reader cannot be admitted.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub async fn register_pre_owned_delivery_reader_fixture(
        &self,
    ) -> Result<LedgerReaderLease, LedgerError> {
        let versions: Vec<_> = gated_event_versions()
            .filter(|pair| !owned_delivery_event_versions().any(|owned| owned == *pair))
            .collect();
        advertise(self, &versions, |_| {}).await
    }

    /// Admit this server with the Event codecs it supports.
    ///
    /// # Errors
    ///
    /// Returns an error if an activated Event is unreadable or registration fails.
    pub async fn register_ledger_reader(&self) -> Result<LedgerReaderLease, LedgerError> {
        self.register_ledger_reader_with_progress(|_| {}).await
    }

    /// Admit a reader and report each stage before its database work begins.
    ///
    /// # Errors
    ///
    /// Returns an error if an activated Event is unreadable or registration fails.
    pub async fn register_ledger_reader_with_progress(
        &self,
        progress: impl FnMut(&'static str),
    ) -> Result<LedgerReaderLease, LedgerError> {
        // Baseline Events are always readable. The registry records the pairs
        // whose activation can change deployment compatibility.
        let readable: Vec<_> = gated_event_versions().collect();
        advertise(self, &readable, progress).await
    }
}

impl LedgerReaderLease {
    /// The backend that holds this registration.
    #[must_use]
    pub const fn backend(&self) -> Backend {
        match &self.storage.pool {
            Pool::Sqlite(_) => Backend::Sqlite,
            Pool::Postgres(_) => Backend::Postgres,
        }
    }

    /// How often a serving instance should refresh its registration.
    #[must_use]
    pub const fn renewal_interval(&self) -> Duration {
        Duration::from_secs(10)
    }

    /// Whether the local serving deadline is still valid.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.local_deadline
            .read()
            .is_ok_and(|deadline| deadline.is_some_and(|deadline| Instant::now() < deadline))
    }

    /// Refresh this registration and reevaluate pending Event activations.
    ///
    /// # Errors
    ///
    /// Returns an error if the registration expired or the database failed.
    pub async fn renew(&self) -> Result<(), LedgerError> {
        self.renew_with_evidence()
            .await
            .map_err(|failure| *failure.error)
    }

    /// Refresh the reader and retain the last observed stage on failure.
    ///
    /// # Errors
    /// Returns the renewal error and its observed timing and stage.
    pub async fn renew_with_evidence(&self) -> Result<(), ReaderRenewalFailure> {
        self.renew_with_finish(async |tx, outcome| tx.finish(outcome).await)
            .await
    }

    /// Retry known acquisition failures within the last confirmed lease.
    ///
    /// # Errors
    /// Returns expiry or a renewal failure that cannot safely be retried.
    pub async fn renew_with_retry(&self) -> Result<(), ReaderRenewalFailure> {
        loop {
            let mut failure = match self.renew_with_evidence().await {
                Err(failure) if failure.transient_acquisition => failure,
                outcome => return outcome,
            };
            let deadline = self
                .local_deadline
                .read()
                .ok()
                .and_then(|deadline| *deadline);
            let Some(deadline) = deadline else {
                return Err(failure);
            };
            #[cfg(test)]
            let _ = TEST_RENEWAL_RETRYING.try_with(|retrying| retrying.notify_one());
            sleep_until(deadline.min(Instant::now() + RENEWAL_RETRY_DELAY)).await;
            if !self.is_current() {
                *failure.error = LedgerError::ReaderLeaseExpired;
                return Err(failure);
            }
        }
    }

    async fn renew_with_finish(
        &self,
        finish: impl AsyncFnOnce(LedgerWriteTx, Result<(), LedgerError>) -> Result<(), LedgerError>,
    ) -> Result<(), ReaderRenewalFailure> {
        let requested_at = Instant::now();
        let mut attempt = RenewalAttempt {
            stage: RenewalStage::BeforeTransaction,
            transaction_error: None,
            transient_acquisition: false,
        };
        let mut budget = None;
        let result = async {
            let deadline = self
                .local_deadline
                .read()
                .map_err(|_| LedgerError::Write)?
                .ok_or(LedgerError::ReaderLeaseExpired)?;
            budget = Some(deadline.saturating_duration_since(requested_at));
            if requested_at >= deadline {
                return Err(LedgerError::ReaderLeaseExpired);
            }
            timeout_at(deadline, self.renew_registration(&mut attempt, finish))
                .await
                .map_err(|_| LedgerError::ReaderLeaseExpired)??;

            let mut deadline = self
                .local_deadline
                .write()
                .map_err(|_| LedgerError::Write)?;
            let current_deadline = deadline.as_mut().ok_or(LedgerError::ReaderLeaseExpired)?;
            if Instant::now() >= *current_deadline {
                return Err(LedgerError::ReaderLeaseExpired);
            }
            *current_deadline = (*current_deadline).max(requested_at + LEASE);
            Ok(())
        }
        .await;
        result.map_err(|error| ReaderRenewalFailure {
            error: Box::new(error),
            stage: attempt.stage,
            elapsed: requested_at.elapsed(),
            budget,
            transaction_error: attempt.transaction_error,
            transient_acquisition: attempt.transient_acquisition,
        })
    }

    async fn renew_registration(
        &self,
        attempt: &mut RenewalAttempt,
        finish: impl AsyncFnOnce(LedgerWriteTx, Result<(), LedgerError>) -> Result<(), LedgerError>,
    ) -> Result<(), LedgerError> {
        attempt.stage = RenewalStage::AcquireTransaction;
        let mut transaction = crate::ledger::ledger_write!(self.storage, |error, progress| {
            attempt.acquisition_error(error, progress)
        })
        .await?;
        attempt.stage = RenewalStage::UpdateRegistration;
        let outcome = async {
            const RENEW: &str = "UPDATE azami_ledger_readers SET expires_at = $1
                                 WHERE id = $2 AND expires_at > $3";
            let now = database_time_ms(&mut transaction).await?;
            let expires = now.checked_add(lease_millis()).ok_or(LedgerError::Write)?;
            let updated = match transaction.connection() {
                LedgerConnection::Sqlite(connection) => sqlx::query(RENEW)
                    .bind(expires)
                    .bind(&self.id)
                    .bind(now)
                    .execute(connection)
                    .await
                    .map(|result| result.rows_affected()),
                LedgerConnection::Postgres(connection) => sqlx::query(RENEW)
                    .bind(expires)
                    .bind(&self.id)
                    .bind(now)
                    .execute(connection)
                    .await
                    .map(|result| result.rows_affected()),
            }
            .map_err(|_| LedgerError::Write)?;
            if updated != 1 {
                return Err(LedgerError::ReaderLeaseExpired);
            }
            attempt.stage = RenewalStage::ActivateVersions;
            activate(transaction.connection(), now, ReaderChange::Renewed)
                .await
                .map_err(|_| LedgerError::Write)
        }
        .await;
        attempt.finish(transaction, outcome, finish).await
    }

    /// Retire this registration after the server has stopped serving.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot remove the registration.
    pub async fn retire(&self) -> Result<(), LedgerError> {
        self.retire_with_error(|stage, error| {
            #[cfg(any(test, feature = "test-fixtures"))]
            eprintln!("Ledger reader retirement failed at {stage}: {error}");
            #[cfg(not(any(test, feature = "test-fixtures")))]
            let _ = (stage, error);
        })
        .await
    }

    async fn retire_with_error(
        &self,
        mut report: impl FnMut(&'static str, &sqlx::Error) + Send,
    ) -> Result<(), LedgerError> {
        *self
            .local_deadline
            .write()
            .map_err(|_| LedgerError::Write)? = None;
        if let Pool::Postgres(pool) = &self.storage.pool {
            return retire_postgres(pool, &self.id).await;
        }
        let mut transaction = crate::ledger::ledger_write!(self.storage, |error, _| {
            report("acquire_writer", error);
            LedgerError::Write
        })
        .await?;
        let outcome = async {
            let LedgerConnection::Sqlite(connection) = transaction.connection() else {
                unreachable!("PostgreSQL retirement uses its own transaction");
            };
            sqlx::query(DELETE_READER)
                .bind(&self.id)
                .execute(&mut *connection)
                .await
                .map_err(|error| {
                    report("delete_reader", &error);
                    LedgerError::Write
                })?;
            let now = sqlx::query_scalar(super::SQLITE_DATABASE_TIME)
                .fetch_one(&mut *connection)
                .await
                .map_err(|error| {
                    report("database_time", &error);
                    LedgerError::Read
                })?;
            activate(
                LedgerConnection::Sqlite(connection),
                now,
                ReaderChange::Membership,
            )
            .await
            .map_err(|error| {
                report("activate_versions", &error);
                LedgerError::Write
            })
        }
        .await;
        let commit = outcome.is_ok();
        transaction
            .0
            .complete_with_database_error(commit)
            .await
            .map_err(|error| {
                report(if commit { "commit" } else { "rollback" }, &error);
                LedgerError::Write
            })?;
        outcome
    }
}

const DELETE_READER: &str = "DELETE FROM azami_ledger_readers WHERE id = $1";

async fn retire_postgres(pool: &PgPool, id: &str) -> Result<(), LedgerError> {
    let mut transaction = pool
        .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
        .await
        .map_err(|_| LedgerError::Write)?;
    let outcome = async {
        let can_activate = crate::postgres::try_lock_ledger_writer(&mut transaction)
            .await
            .map_err(|_| LedgerError::Write)?;
        // The drained reader can remove its own registration independently.
        // Leave activation to registration or renewal if another writer holds
        // the lock that serializes changes to the set of active Event versions.
        sqlx::query(DELETE_READER)
            .bind(id)
            .execute(&mut *transaction)
            .await
            .map_err(|_| LedgerError::Write)?;
        if can_activate {
            let now = sqlx::query_scalar(super::POSTGRES_DATABASE_TIME)
                .fetch_one(&mut *transaction)
                .await
                .map_err(|_| LedgerError::Read)?;
            activate(
                LedgerConnection::Postgres(&mut transaction),
                now,
                ReaderChange::Membership,
            )
            .await
            .map_err(|_| LedgerError::Write)?;
        }
        Ok(())
    }
    .await;
    if outcome.is_ok() {
        transaction.commit().await.map_err(|_| LedgerError::Write)?;
    } else {
        transaction
            .rollback()
            .await
            .map_err(|_| LedgerError::Write)?;
    }
    outcome
}

async fn advertise(
    storage: &Storage,
    readable: &[(&str, i64)],
    mut progress: impl FnMut(&'static str),
) -> Result<LedgerReaderLease, LedgerError> {
    let requested_at = Instant::now();
    let readable = serde_json::to_string(readable).map_err(|_| LedgerError::Write)?;
    progress("begin_write_transaction");
    let mut transaction = crate::ledger::ledger_write!(storage).await?;
    let outcome = async {
        progress("check_active_event_versions");
        let unsupported: bool = match transaction.connection() {
            LedgerConnection::Sqlite(connection) => {
                sqlx::query_scalar(
                    "SELECT EXISTS (
                    SELECT 1 FROM azami_ledger_active_events AS active
                    WHERE NOT EXISTS (
                        SELECT 1 FROM json_each($1) AS supported
                        WHERE json_extract(supported.value, '$[0]') = active.event_type
                          AND json_extract(supported.value, '$[1]') = active.schema_version
                    )
                )",
                )
                .bind(&readable)
                .fetch_one(connection)
                .await
            }
            LedgerConnection::Postgres(connection) => {
                sqlx::query_scalar(
                    "SELECT EXISTS (
                    SELECT 1 FROM azami_ledger_active_events AS active
                    WHERE NOT EXISTS (
                        SELECT 1 FROM jsonb_array_elements($1::text::jsonb) AS supported(pair)
                        WHERE supported.pair ->> 0 = active.event_type
                          AND (supported.pair ->> 1)::bigint = active.schema_version
                    )
                )",
                )
                .bind(&readable)
                .fetch_one(connection)
                .await
            }
        }
        .map_err(|_| LedgerError::Read)?;
        if unsupported {
            return Err(LedgerError::ReaderIncompatible);
        }

        progress("insert_reader");
        let now = database_time_ms(&mut transaction).await?;
        let expires = now.checked_add(lease_millis()).ok_or(LedgerError::Write)?;
        let id: String = match transaction.connection() {
            LedgerConnection::Sqlite(connection) => {
                sqlx::query_scalar(
                    "INSERT INTO azami_ledger_readers (id, expires_at, readable_events)
                 VALUES (lower(hex(randomblob(16))), $1, $2) RETURNING id",
                )
                .bind(expires)
                .bind(&readable)
                .fetch_one(connection)
                .await
            }
            LedgerConnection::Postgres(connection) => {
                sqlx::query_scalar(
                    "INSERT INTO azami_ledger_readers (id, expires_at, readable_events)
                 VALUES (gen_random_uuid()::text, $1, $2::text::jsonb) RETURNING id",
                )
                .bind(expires)
                .bind(&readable)
                .fetch_one(connection)
                .await
            }
        }
        .map_err(|_| LedgerError::Write)?;
        progress("activate_event_versions");
        activate(transaction.connection(), now, ReaderChange::Membership)
            .await
            .map_err(|_| LedgerError::Write)?;
        progress("commit");
        Ok(id)
    }
    .await;
    let id = transaction.finish(outcome).await?;
    let local_deadline = requested_at + LEASE;
    if Instant::now() >= local_deadline {
        return Err(LedgerError::ReaderLeaseExpired);
    }
    let pool = match &storage.pool {
        Pool::Sqlite(pool) => Pool::Sqlite(pool.clone()),
        Pool::Postgres(pool) => Pool::Postgres(pool.clone()),
    };
    Ok(LedgerReaderLease {
        storage: Storage::from_pool_with_writer_diagnostics(
            pool,
            storage.writer_diagnostics.clone(),
        ),
        id,
        local_deadline: RwLock::new(Some(local_deadline)),
    })
}

enum ReaderChange {
    Membership,
    Renewed,
}

async fn activate(
    connection: LedgerConnection<'_>,
    now: i64,
    change: ReaderChange,
) -> Result<(), sqlx::Error> {
    const PRUNE: &str = "DELETE FROM azami_ledger_readers WHERE expires_at <= $1";

    // Activate only the intersection of live reader advertisements.
    // Persisted activations are monotonic even after all readers retire.
    match connection {
        LedgerConnection::Sqlite(connection) => {
            let pruned = sqlx::query(PRUNE)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            // Renewal changes only the expiry. SQLite registration and
            // retirement already recompute activation in their transaction.
            if matches!(change, ReaderChange::Renewed) && pruned.rows_affected() == 0 {
                return Ok(());
            }
            sqlx::query(
                "INSERT OR IGNORE INTO azami_ledger_active_events (event_type, schema_version)
                 SELECT json_extract(supported.value, '$[0]'), json_extract(supported.value, '$[1]')
                 FROM azami_ledger_readers AS reader, json_each(reader.readable_events) AS supported
                 GROUP BY 1, 2
                 HAVING COUNT(DISTINCT reader.id) = (SELECT COUNT(*) FROM azami_ledger_readers)",
            )
            .execute(connection)
            .await?;
        }
        LedgerConnection::Postgres(connection) => {
            // A PostgreSQL retirement may have deleted a reader without
            // the writer lock, leaving activation for a later renewal.
            sqlx::query(PRUNE)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            sqlx::query(
                "INSERT INTO azami_ledger_active_events (event_type, schema_version)
                 SELECT supported.pair ->> 0, (supported.pair ->> 1)::bigint
                 FROM azami_ledger_readers AS reader
                 CROSS JOIN LATERAL jsonb_array_elements(reader.readable_events) AS supported(pair)
                 GROUP BY 1, 2
                 HAVING COUNT(DISTINCT reader.id) = (SELECT COUNT(*) FROM azami_ledger_readers)
                 ON CONFLICT (event_type, schema_version) DO NOTHING",
            )
            .execute(connection)
            .await?;
        }
    }
    Ok(())
}

pub(super) async fn require_active(
    transaction: &mut Transaction<'_, Sqlite>,
    kind: &str,
    version: i64,
) -> Result<(), LedgerError> {
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM azami_ledger_active_events WHERE event_type = ? AND schema_version = ?
        )",
    )
    .bind(kind)
    .bind(version)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|_| LedgerError::Read)?;
    if !active {
        return Err(LedgerError::EventKindUnavailable);
    }
    Ok(())
}

pub(super) async fn database_time(
    transaction: &mut Transaction<'_, Sqlite>,
) -> Result<i64, LedgerError> {
    sqlx::query_scalar(super::SQLITE_DATABASE_TIME)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| LedgerError::Read)
}

fn lease_millis() -> i64 {
    i64::try_from(LEASE.as_millis()).expect("lease duration fits in i64 milliseconds")
}

#[cfg(test)]
mod tests {
    use super::super::require_active as require_gate;
    use super::*;
    use crate::MigrationMode;

    #[test]
    fn writer_acquisition_reports_rollback_before_enabling_retry() {
        let mut attempt = RenewalAttempt {
            stage: RenewalStage::AcquireTransaction,
            transaction_error: None,
            transient_acquisition: false,
        };
        let error = sqlx::Error::PoolTimedOut;
        attempt.acquisition_error(&error, WriterAcquisitionFailure::RollingBack);
        assert_eq!(attempt.stage, RenewalStage::Rollback);
        assert_eq!(
            attempt.transaction_error,
            Some("ledger_writer_lock_unavailable")
        );
        assert!(!attempt.transient_acquisition);

        attempt.acquisition_error(&error, WriterAcquisitionFailure::Finished);
        assert!(attempt.transient_acquisition);
    }

    async fn renewal_timeout_at_finish(reject_body: bool) -> ReaderRenewalFailure {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        if reject_body {
            let mut tx = storage.begin_ledger_write().await.unwrap();
            let LedgerConnection::Sqlite(connection) = tx.connection() else {
                unreachable!();
            };
            sqlx::query("DELETE FROM azami_ledger_readers")
                .execute(connection)
                .await
                .unwrap();
            tx.finish(Ok(())).await.unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        *reader.local_deadline.write().unwrap() = Some(deadline);
        let failure = reader
            .renew_with_finish(async |_tx, outcome| {
                assert_eq!(outcome.is_err(), reject_body);
                // Model a driver whose transaction finish has not acknowledged.
                std::future::pending().await
            })
            .await
            .expect_err("a pending finish must exhaust the lease");
        assert_eq!(failure.code(), "ledger_reader_lease_expired");
        assert_eq!(*reader.local_deadline.read().unwrap(), Some(deadline));
        assert!(!reader.is_current());
        failure
    }

    #[tokio::test]
    async fn owned_delivery_versions_wait_for_the_old_reader_to_retire() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let old_versions: Vec<_> = gated_event_versions()
            .filter(|pair| {
                *pair
                    != (
                        GatedEventKind::DeliverySessionBound.name(),
                        super::super::OWNED_BIND_VERSION,
                    )
            })
            .collect();
        let old = advertise(&storage, &old_versions, |_| {}).await.unwrap();
        let _current = storage.register_ledger_reader().await.unwrap();
        assert!(!storage.owned_delivery_events_active().await.unwrap());
        old.retire().await.unwrap();
        assert!(storage.owned_delivery_events_active().await.unwrap());
    }

    #[tokio::test]
    async fn reader_expiry_reports_commit_wait_without_extending_lease() {
        let failure = renewal_timeout_at_finish(false).await;
        assert_eq!(failure.stage, RenewalStage::Commit);
        assert_eq!(failure.transaction_error, None);
    }

    #[tokio::test]
    async fn reader_expiry_reports_rollback_wait_with_the_body_error() {
        let failure = renewal_timeout_at_finish(true).await;
        assert_eq!(failure.stage, RenewalStage::Rollback);
        assert_eq!(
            failure.transaction_error,
            Some("ledger_reader_lease_expired")
        );
    }

    #[tokio::test]
    async fn reader_renewal_can_finish_after_a_delay_within_its_budget() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        *reader.local_deadline.write().unwrap() = Some(deadline);
        let (started, finishing) = tokio::sync::oneshot::channel();
        let (release, released) = tokio::sync::oneshot::channel();
        let renewal = reader.renew_with_finish(async |tx, outcome| {
            started.send(()).unwrap();
            released.await.unwrap();
            tx.finish(outcome).await
        });
        tokio::pin!(renewal);
        tokio::select! {
            result = &mut renewal => panic!("renewal ended before transaction finish: {result:?}"),
            signal = timeout_at(deadline, finishing) => signal.unwrap().unwrap(),
        }
        assert_eq!(*reader.local_deadline.read().unwrap(), Some(deadline));
        release.send(()).unwrap();
        renewal.await.unwrap();
        assert!(reader.local_deadline.read().unwrap().unwrap() > deadline);
    }

    #[tokio::test]
    async fn reader_renewal_database_error_keeps_its_failure_category() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let expired = storage.register_ledger_reader().await.unwrap();
        expire_fixture_reader(&expired).await;
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let LedgerConnection::Sqlite(connection) = tx.connection() else {
            unreachable!();
        };
        sqlx::query("DROP TABLE azami_ledger_active_events")
            .execute(connection)
            .await
            .unwrap();
        tx.finish(Ok(())).await.unwrap();

        let failure = reader.renew_with_retry().await.unwrap_err();
        assert_eq!(failure.code(), "ledger_reader_renewal_failed");
        assert_eq!(failure.stage, RenewalStage::Rollback);
        assert_eq!(failure.transaction_error, Some(LedgerError::Write.code()));
        assert!(
            reader.is_current(),
            "this database failure preceded lease expiry"
        );
    }

    #[tokio::test]
    async fn retired_reader_stops_serving_and_cannot_be_renewed() {
        with_sqlite_file(reader_lease_lifecycle).await;
    }

    #[tokio::test]
    async fn sqlite_reader_retirement_retains_the_database_error() {
        with_sqlite_file(async |storage| {
            let reader = storage.register_ledger_reader().await.unwrap();
            let mut tx = storage.begin_ledger_write().await.unwrap();
            let LedgerConnection::Sqlite(connection) = tx.connection() else {
                unreachable!();
            };
            sqlx::query("DROP TABLE azami_ledger_active_events")
                .execute(connection)
                .await
                .unwrap();
            tx.finish(Ok(())).await.unwrap();

            let mut errors = Vec::new();
            let outcome = reader
                .retire_with_error(|stage, error| {
                    let database = error.as_database_error().unwrap();
                    errors.push((stage, database.message().to_owned()));
                })
                .await;
            assert!(matches!(outcome, Err(LedgerError::Write)));
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].0, "activate_versions");
            assert!(errors[0].1.contains("azami_ledger_active_events"));
        })
        .await;
    }

    #[tokio::test]
    async fn sqlite_writer_rejects_a_contender_when_the_database_is_busy() {
        use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

        let directory = tempfile::tempdir().unwrap();
        let options = SqliteConnectOptions::new()
            .filename(directory.path().join("writer.sqlite"))
            .create_if_missing(true)
            .busy_timeout(Duration::ZERO);
        #[expect(
            clippy::disallowed_methods,
            reason = "The writer test owns a pool with a fail-fast SQLite busy handler."
        )]
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .unwrap();
        let storage = Storage::from_pool(Pool::Sqlite(pool.clone()));
        storage.migrate(MigrationMode::Explicit).await.unwrap();

        let blocker = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let error = sqlx::query("BEGIN IMMEDIATE")
            .execute(&pool)
            .await
            .expect_err("the competing connection must see SQLite writer contention");
        assert_eq!(
            error
                .as_database_error()
                .and_then(sqlx::error::DatabaseError::code)
                .as_deref(),
            Some("5"),
            "expected SQLITE_BUSY, got {error}"
        );
        assert!(
            matches!(storage.begin_ledger_write().await, Err(LedgerError::Write)),
            "the Ledger must acquire the writer lock before returning a transaction"
        );
        blocker.rollback().await.unwrap();
        storage
            .begin_ledger_write()
            .await
            .unwrap()
            .finish(Ok(()))
            .await
            .unwrap();

        // Exercise the local deadline independently of the database's busy
        // policy. Both connections are reserved before renewal starts.
        let reader = storage.register_ledger_reader().await.unwrap();
        let first = pool.acquire().await.unwrap();
        let second = pool.acquire().await.unwrap();
        *reader.local_deadline.write().unwrap() = Some(Instant::now() + Duration::from_millis(100));
        let failure = reader.renew_with_evidence().await.unwrap_err();
        assert_eq!(failure.code(), "ledger_reader_lease_expired");
        assert_eq!(failure.stage, RenewalStage::AcquireTransaction);
        assert!(!reader.is_current());
        drop((first, second));
        reader.retire().await.unwrap();

        reader_retries_writer_contention(&storage, &storage).await;
    }

    async fn reader_retries_writer_contention(storage: &Storage, writers: &Storage) {
        let reader = storage.register_ledger_reader().await.unwrap();
        let original_deadline = *reader.local_deadline.read().unwrap();
        let blocker = writers.begin_ledger_write().await.unwrap();
        let failure = reader.renew_with_evidence().await.unwrap_err();
        assert!(failure.transient_acquisition, "{failure:?}");
        let stage = match reader.backend() {
            Backend::Sqlite => RenewalStage::AcquireTransaction,
            Backend::Postgres => RenewalStage::Rollback,
        };
        assert_eq!(failure.stage, stage);
        if stage == RenewalStage::Rollback {
            assert_eq!(
                failure.transaction_error,
                Some("ledger_writer_lock_unavailable")
            );
        }

        let retrying = std::sync::Arc::new(tokio::sync::Notify::new());
        let renewal = TEST_RENEWAL_RETRYING
            .scope(std::sync::Arc::clone(&retrying), reader.renew_with_retry());
        tokio::pin!(renewal);
        tokio::select! {
            biased;
            outcome = &mut renewal => panic!("renewal completed while the writer was blocked: {outcome:?}"),
            result = timeout_at(original_deadline.unwrap(), retrying.notified()) => {
                result.expect("renewal must observe writer contention before the lease expires");
            }
        }
        assert!(reader.is_current());
        assert_eq!(*reader.local_deadline.read().unwrap(), original_deadline);
        blocker.finish(Ok(())).await.unwrap();
        renewal.await.unwrap();
        assert!(*reader.local_deadline.read().unwrap() > original_deadline);

        let blocker = writers.begin_ledger_write().await.unwrap();
        let deadline = Instant::now() + Duration::from_millis(125);
        *reader.local_deadline.write().unwrap() = Some(deadline);
        let failure = reader.renew_with_retry().await.unwrap_err();
        assert_eq!(failure.code(), "ledger_reader_lease_expired");
        assert_eq!(failure.stage, stage);
        assert_eq!(*reader.local_deadline.read().unwrap(), Some(deadline));
        assert!(!reader.is_current());
        blocker.finish(Ok(())).await.unwrap();
        reader.retire().await.unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster in AZAMI_TEST_POSTGRES_ADMIN_URL"]
    async fn postgres_reader_expiry_reports_writer_wait_and_preserves_codec_gate() {
        with_postgres_database(async |storage, _| {
            postgres_reader_waits_for_writer_and_expires(&storage).await;
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster in AZAMI_TEST_POSTGRES_ADMIN_URL"]
    async fn postgres_reader_retries_writer_contention_within_its_lease() {
        with_postgres_database(async |storage, options| {
            #[expect(
                clippy::disallowed_methods,
                reason = "The reader retry test sets a short lock timeout in its disposable database."
            )]
            let readers = sqlx::postgres::PgPoolOptions::new()
                .connect_with(options.options([("lock_timeout", "30ms")]))
                .await
                .unwrap();
            reader_retries_writer_contention(
                &Storage::from_pool(Pool::Postgres(readers.clone())),
                &storage,
            )
            .await;
            readers.close().await;
        })
        .await;
    }

    async fn with_postgres_database(
        run: impl AsyncFnOnce(Storage, sqlx::postgres::PgConnectOptions),
    ) {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let options = database.url().parse().unwrap();
        let pool = crate::postgres::connect(database.url()).await.unwrap();
        let storage = Storage::from_pool(Pool::Postgres(pool.clone()));
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        run(storage, options).await;
        pool.close().await;
    }

    async fn postgres_reader_waits_for_writer_and_expires(storage: &Storage) {
        let Pool::Postgres(pool) = &storage.pool else {
            panic!("expected a PostgreSQL fixture");
        };
        let kind = report_content::KIND;
        let reader = advertise(storage, &[(kind, 1)], |_| {}).await.unwrap();
        let newer = advertise(storage, &[(kind, 1), (kind, 2)], |_| {})
            .await
            .unwrap();
        let mut gate = storage.begin_ledger_write().await.unwrap();
        assert_eq!(
            require_gate(&mut gate, kind, 2).await,
            Err(LedgerError::EventKindUnavailable)
        );
        gate.finish(Ok(())).await.unwrap();
        let mut blocker = pool.begin().await.unwrap();
        let blocker_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *blocker)
            .await
            .unwrap();
        // Acquire the reference lock directly, independently of the code under test.
        sqlx::query("SELECT pg_advisory_xact_lock(1096433997, 1)")
            .execute(&mut *blocker)
            .await
            .unwrap();
        let mut observer = pool.acquire().await.unwrap();
        let see_wait = async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "SELECT EXISTS (
                         SELECT 1 FROM pg_stat_activity activity
                         JOIN pg_locks locks ON locks.pid = activity.pid
                         WHERE activity.wait_event_type = 'Lock'
                           AND activity.wait_event = 'advisory'
                           AND $1 = ANY(pg_blocking_pids(activity.pid))
                           AND locks.locktype = 'advisory'
                           AND locks.classid = 1096433997 AND locks.objid = 1
                           AND locks.objsubid = 2 AND NOT locks.granted
                     )",
                )
                .bind(blocker_pid)
                .fetch_one(&mut *observer)
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::task::yield_now().await;
            }
        };
        *reader.local_deadline.write().unwrap() = Some(Instant::now() + Duration::from_secs(5));
        let renewal = reader.renew_with_evidence();
        tokio::pin!(renewal);
        tokio::select! {
            result = &mut renewal => panic!("renewal finished before the database reported the writer wait: {result:?}"),
            () = see_wait => {}
        }
        let failure = renewal.await.unwrap_err();
        assert_eq!(failure.stage, RenewalStage::AcquireTransaction);
        assert_eq!(failure.error.as_ref(), &LedgerError::ReaderLeaseExpired);
        assert!(failure.budget.is_some());
        assert_eq!(failure.transaction_error, None);
        assert!(!reader.is_current());
        blocker.rollback().await.unwrap();

        // Local expiry alone does not remove the old reader from the DB gate.
        let mut gate = storage.begin_ledger_write().await.unwrap();
        assert_eq!(
            require_gate(&mut gate, kind, 2).await,
            Err(LedgerError::EventKindUnavailable)
        );
        gate.finish(Ok(())).await.unwrap();

        // Advance only the fixture row's expiry instead of waiting 30 seconds.
        let mut expire = storage.begin_ledger_write().await.unwrap();
        let LedgerConnection::Postgres(connection) = expire.connection() else {
            unreachable!();
        };
        assert_eq!(
            sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = $1")
                .bind(&reader.id)
                .execute(connection)
                .await
                .unwrap()
                .rows_affected(),
            1
        );
        expire.finish(Ok(())).await.unwrap();
        newer.renew_with_evidence().await.unwrap();
        let mut gate = storage.begin_ledger_write().await.unwrap();
        assert_eq!(require_gate(&mut gate, kind, 2).await, Ok(()));
        gate.finish(Ok(())).await.unwrap();
        assert!(matches!(
            advertise(storage, &[(kind, 1)], |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }

    async fn reader_lease_lifecycle(storage: &Storage) {
        let reader = storage.register_ledger_reader().await.unwrap();
        assert!(reader.is_current());
        assert_eq!(reader.renewal_interval(), Duration::from_secs(10));
        assert_eq!(reader.renew().await, Ok(()));
        assert_eq!(reader.retire().await, Ok(()));
        assert!(!reader.is_current());
        assert_eq!(reader.renew().await, Err(LedgerError::ReaderLeaseExpired));
    }

    #[tokio::test]
    async fn payload_size_deferral_waits_for_readers_with_the_new_version() {
        assert_deferral_codec_activation(PAYLOAD_SIZE_DEFERRAL_VERSION).await;
    }

    #[tokio::test]
    async fn detailed_deferral_activation_blocks_rollback_before_the_first_event() {
        assert_deferral_codec_activation(super::super::DETAILED_DEFERRAL_VERSION).await;
        assert_deferral_codec_activation(super::super::CODEX_THREAD_DEFERRAL_VERSION).await;
    }

    async fn assert_deferral_codec_activation(version: i64) {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let kind = GatedEventKind::DeliveryDeferred.name();
        let legacy: Vec<_> = gated_event_versions()
            .filter(|pair| *pair != (kind, version))
            .collect();
        let older = advertise(&storage, &legacy, |_| {}).await.unwrap();
        let _newer = storage.register_ledger_reader().await.unwrap();

        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(
            require_gate(&mut transaction, kind, SCHEMA_VERSION).await,
            Ok(())
        );
        assert_eq!(
            require_gate(&mut transaction, kind, version).await,
            Err(LedgerError::EventKindUnavailable)
        );
        transaction.finish(Ok(())).await.unwrap();
        older.retire().await.unwrap();

        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(require_gate(&mut transaction, kind, version).await, Ok(()));
        transaction.finish(Ok(())).await.unwrap();
        assert!(matches!(
            advertise(&storage, &legacy, |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }

    #[tokio::test]
    async fn version_one_delivery_events_wait_for_readers_with_the_new_codecs() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let delivery = [
            GatedEventKind::DeliveryRegistered.name(),
            GatedEventKind::DeliverySessionBound.name(),
            GatedEventKind::DeliveryReceiptRecorded.name(),
            GatedEventKind::DeliveryDeferred.name(),
            GatedEventKind::DeliveryCapacityDeferred.name(),
            GatedEventKind::DeliveryOfferReserved.name(),
            GatedEventKind::DeliveryInputAdmitted.name(),
            GatedEventKind::DeliveryInputAbandoned.name(),
            GatedEventKind::DeliveryInputNotSent.name(),
            GatedEventKind::DeliveryReceiptAfterEnd.name(),
        ];
        let old_capabilities: Vec<_> = GatedEventKind::ALL
            .into_iter()
            .map(GatedEventKind::name)
            .filter(|kind| !delivery.contains(kind))
            .map(|kind| (kind, SCHEMA_VERSION))
            .chain([(report_content::KIND, report_content::VERSION)])
            .collect();
        let older = advertise(&storage, &old_capabilities, |_| {})
            .await
            .unwrap();
        let mut stages = Vec::new();
        let _newer = storage
            .register_ledger_reader_with_progress(|stage| stages.push(stage))
            .await
            .unwrap();
        assert_eq!(
            stages,
            [
                "begin_write_transaction",
                "check_active_event_versions",
                "insert_reader",
                "activate_event_versions",
                "commit",
            ],
        );

        let mut transaction = storage.begin_ledger_write().await.unwrap();
        for kind in delivery {
            assert_eq!(
                require_gate(&mut transaction, kind, 1).await,
                Err(LedgerError::EventKindUnavailable),
            );
        }
        transaction.finish(Ok(())).await.unwrap();
        older.retire().await.unwrap();

        let mut transaction = storage.begin_ledger_write().await.unwrap();
        for kind in delivery {
            assert_eq!(require_gate(&mut transaction, kind, 1).await, Ok(()));
        }
        transaction.finish(Ok(())).await.unwrap();
        assert!(matches!(
            advertise(&storage, &old_capabilities, |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }

    #[tokio::test]
    async fn old_readers_block_fenced_reservations_until_they_retire() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let legacy_kind = GatedEventKind::DeliveryOfferReserved.name();
        let fenced_kind = GatedEventKind::DeliveryFencedOfferReserved.name();
        let legacy = advertise(&storage, &[(legacy_kind, SCHEMA_VERSION)], |_| {})
            .await
            .unwrap();
        let _current = storage.register_ledger_reader().await.unwrap();

        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(
            require_gate(&mut transaction, legacy_kind, SCHEMA_VERSION).await,
            Ok(())
        );
        assert_eq!(
            require_gate(
                &mut transaction,
                fenced_kind,
                super::super::FENCED_OFFER_VERSION
            )
            .await,
            Err(LedgerError::EventKindUnavailable)
        );
        transaction.finish(Ok(())).await.unwrap();

        legacy.retire().await.unwrap();
        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(
            require_gate(
                &mut transaction,
                fenced_kind,
                super::super::FENCED_OFFER_VERSION
            )
            .await,
            Ok(())
        );
        transaction.finish(Ok(())).await.unwrap();
        assert!(matches!(
            advertise(&storage, &[(legacy_kind, SCHEMA_VERSION)], |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }

    #[tokio::test]
    async fn an_old_delivery_reader_allows_binding_but_blocks_input_admission() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let readable: Vec<_> = GatedEventKind::ALL
            .into_iter()
            .filter(|kind| {
                !matches!(
                    kind,
                    GatedEventKind::DeliveryInputAdmitted
                        | GatedEventKind::DeliveryInputAbandoned
                        | GatedEventKind::DeliveryInputNotSent
                        | GatedEventKind::DeliveryReceiptAfterEnd
                )
            })
            .map(|kind| (kind.name(), SCHEMA_VERSION))
            .collect();
        let _old = advertise(&storage, &readable, |_| {}).await.unwrap();
        let _current = storage.register_ledger_reader().await.unwrap();
        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(
            require_gate(
                &mut transaction,
                GatedEventKind::DeliverySessionBound.name(),
                SCHEMA_VERSION,
            )
            .await,
            Ok(())
        );
        assert_eq!(
            require_gate(
                &mut transaction,
                GatedEventKind::DeliveryInputAdmitted.name(),
                SCHEMA_VERSION,
            )
            .await,
            Err(LedgerError::EventKindUnavailable)
        );
        transaction.finish(Ok(())).await.unwrap();
    }

    #[tokio::test]
    async fn activates_only_the_versions_every_live_reader_can_read() {
        with_sqlite_file(reader_activation_contract).await;
    }

    async fn with_sqlite_file(run: impl AsyncFnOnce(&Storage)) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("registry.sqlite");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        run(&storage).await;
    }

    async fn reader_activation_contract(storage: &Storage) {
        let kind = report_content::KIND;
        let older = advertise(storage, &[(kind, 1)], |_| {}).await.unwrap();
        let newer = advertise(storage, &[(kind, 1), (kind, 2)], |_| {})
            .await
            .unwrap();
        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(require_gate(&mut transaction, kind, 1).await, Ok(()));
        assert_eq!(
            require_gate(&mut transaction, kind, 2).await,
            Err(LedgerError::EventKindUnavailable),
        );
        transaction.finish(Ok(())).await.unwrap();

        // An expired instance no longer blocks activation, and its original
        // registration cannot be reused by a resumed process.
        let mut expired = storage.begin_ledger_write().await.unwrap();
        const EXPIRE: &str = "UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = $1";
        match expired.connection() {
            LedgerConnection::Sqlite(connection) => sqlx::query(EXPIRE)
                .bind(&older.id)
                .execute(connection)
                .await
                .map(|_| ()),
            LedgerConnection::Postgres(connection) => sqlx::query(EXPIRE)
                .bind(&older.id)
                .execute(connection)
                .await
                .map(|_| ()),
        }
        .unwrap();
        expired.finish(Ok(())).await.unwrap();
        assert_eq!(older.renew().await, Err(LedgerError::ReaderLeaseExpired));
        newer.renew().await.unwrap();
        let mut transaction = storage.begin_ledger_write().await.unwrap();
        assert_eq!(require_gate(&mut transaction, kind, 2).await, Ok(()));
        transaction.finish(Ok(())).await.unwrap();
        newer.retire().await.unwrap();
        assert!(matches!(
            advertise(storage, &[(kind, 1)], |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
        assert!(
            advertise(storage, &[(kind, 1), (kind, 2)], |_| {})
                .await
                .is_ok()
        );
    }
    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster in AZAMI_TEST_POSTGRES_ADMIN_URL"]
    async fn postgres_reader_activates_only_versions_supported_by_live_readers() {
        with_postgres_schema(reader_activation_contract).await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL cluster in AZAMI_TEST_POSTGRES_ADMIN_URL"]
    async fn postgres_retired_reader_stops_serving_and_cannot_be_renewed() {
        with_postgres_schema(reader_lease_lifecycle).await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL database in AZAMI_TEST_POSTGRES_URL"]
    async fn postgres_reader_retires_during_writer_contention_without_activating() {
        with_postgres_schema(async |storage| {
            let kind = report_content::KIND;
            let older = advertise(storage, &[(kind, 1)], |_| {}).await.unwrap();
            let newer = advertise(storage, &[(kind, 1), (kind, 2)], |_| {})
                .await
                .unwrap();
            let mut writer = storage.begin_ledger_write().await.unwrap();
            tokio::time::timeout(Duration::from_secs(5), older.retire())
                .await
                .expect("reader removal must finish while the writer holds the lock")
                .unwrap();

            let LedgerConnection::Postgres(connection) = writer.connection() else {
                unreachable!();
            };
            let still_registered: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM azami_ledger_readers WHERE id = $1)",
            )
            .bind(&older.id)
            .fetch_one(connection)
            .await
            .unwrap();
            assert!(!still_registered);
            assert_eq!(
                require_gate(&mut writer, kind, 2).await,
                Err(LedgerError::EventKindUnavailable)
            );
            writer.finish(Ok(())).await.unwrap();

            newer.renew().await.unwrap();
            let mut writer = storage.begin_ledger_write().await.unwrap();
            assert_eq!(require_gate(&mut writer, kind, 2).await, Ok(()));
            writer.finish(Ok(())).await.unwrap();
            assert!(matches!(
                advertise(storage, &[(kind, 1)], |_| {}).await,
                Err(LedgerError::ReaderIncompatible)
            ));
        })
        .await;
    }

    async fn with_postgres_schema(run: impl AsyncFnOnce(&Storage)) {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        assert_eq!(crate::Backend::from_url(&url), Ok(crate::Backend::Postgres));
        let admin = crate::postgres::connect(&url).await.unwrap();
        let schema = postgres_fixture_name(&admin).await;
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
            .execute(&admin)
            .await
            .unwrap();
        let separator = if url.contains('?') { '&' } else { '?' };
        let scoped_url = format!("{url}{separator}options=-csearch_path%3D{schema}");
        let storage = Storage::connect(&scoped_url).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        run(&storage).await;
        let Pool::Postgres(pool) = storage.pool else {
            unreachable!();
        };
        pool.close().await;
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
            .execute(&admin)
            .await
            .unwrap();
    }

    async fn postgres_fixture_name<'e>(admin: impl sqlx::postgres::PgExecutor<'e>) -> String {
        let name: String =
            sqlx::query_scalar("SELECT 'registry_' || replace(gen_random_uuid()::text, '-', '')")
                .fetch_one(admin)
                .await
                .unwrap();
        // SQL identifiers cannot be bound. Validate the generated name before
        // interpolating it into statements that create and drop fixtures.
        let suffix = name.strip_prefix("registry_").unwrap();
        assert_eq!(suffix.len(), 32);
        assert!(suffix.bytes().all(|byte| byte.is_ascii_hexdigit()));
        name
    }
    #[tokio::test]
    async fn old_readers_block_recovery_and_cannot_rejoin_after_activation() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let old_versions: Vec<_> = gated_event_versions()
            .filter(|(kind, _)| {
                *kind != GatedEventKind::DeliverySuccessorRegistered.name()
                    && *kind != GatedEventKind::DeliveryRecoveryObserved.name()
            })
            .collect();
        let old = advertise(&storage, &old_versions, |_| {}).await.unwrap();
        let _current = storage.register_ledger_reader().await.unwrap();
        for kind in [
            GatedEventKind::DeliverySuccessorRegistered,
            GatedEventKind::DeliveryRecoveryObserved,
        ] {
            let mut tx = storage.begin_ledger_write().await.unwrap();
            assert_eq!(
                require_gate(&mut tx, kind.name(), SCHEMA_VERSION).await,
                Err(LedgerError::EventKindUnavailable)
            );
            tx.finish(Ok(())).await.unwrap();
        }
        old.retire().await.unwrap();
        for kind in [
            GatedEventKind::DeliverySuccessorRegistered,
            GatedEventKind::DeliveryRecoveryObserved,
        ] {
            let mut tx = storage.begin_ledger_write().await.unwrap();
            require_gate(&mut tx, kind.name(), SCHEMA_VERSION)
                .await
                .unwrap();
            tx.finish(Ok(())).await.unwrap();
        }
        assert!(matches!(
            advertise(&storage, &old_versions, |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }
}
