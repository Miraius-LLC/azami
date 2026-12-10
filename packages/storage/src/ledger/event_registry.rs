//! Reader admission and monotonic activation of versioned Event writes.

use std::sync::RwLock;
use std::time::Duration;

use sqlx::{Sqlite, SqlitePool, Transaction};
use tokio::time::Instant;

use super::{LedgerError, NATIVE_BIND_VERSION, SCHEMA_VERSION, report_content, seating};
use crate::{Pool, Storage};

const LEASE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
pub(super) enum GatedEventKind {
    DeliveryFencedOfferReserved,
    RunStartedWithCommunication,
    RunEnded,
    SeatingPlanApplied,
    MemberSeatedWithActor,
    MemberUnseated,
    MemberTransferred,
    MemberReseated,
    AssignmentHandedOverByOperator,
    // Delivery codecs extend schema version 1 without a database migration.
    // Old readers can keep serving before activation. Their live leases block
    // new writes, and admission rejects them once the new kinds are active.
    DeliveryRegistered,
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
    const ALL: [Self; 18] = [
        Self::RunStartedWithCommunication,
        Self::RunEnded,
        Self::SeatingPlanApplied,
        Self::MemberSeatedWithActor,
        Self::MemberUnseated,
        Self::MemberTransferred,
        Self::MemberReseated,
        Self::AssignmentHandedOverByOperator,
        Self::DeliveryRegistered,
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
            Self::RunStartedWithCommunication => "run_started_with_communication",
            Self::RunEnded => "run_ended",
            Self::SeatingPlanApplied => "seating_plan_applied",
            Self::MemberSeatedWithActor => "member_seated_with_actor",
            Self::MemberUnseated => "member_unseated",
            Self::MemberTransferred => "member_transferred",
            Self::MemberReseated => "member_reseated",
            Self::AssignmentHandedOverByOperator => "assignment_handed_over_by_operator",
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

pub(super) fn is_gated(kind: &str, version: i64) -> bool {
    if kind == report_content::KIND && version == report_content::VERSION {
        return true;
    }
    (kind == GatedEventKind::DeliveryFencedOfferReserved.name()
        && version == super::FENCED_OFFER_VERSION)
        || (kind == GatedEventKind::DeliverySessionBound.name() && version == NATIVE_BIND_VERSION)
        || (kind == GatedEventKind::SeatingPlanApplied.name() && version == seating::INTENT_VERSION)
        || (version == SCHEMA_VERSION
            && GatedEventKind::ALL.iter().any(|event| event.name() == kind))
}

/// A running server's SQLite reader registration.
pub struct LedgerReaderLease {
    pool: SqlitePool,
    id: String,
    local_deadline: RwLock<Instant>,
}

impl Storage {
    /// Admit this server with the Event codecs it supports.
    ///
    /// PostgreSQL does not yet host the Formation ledger and returns `None`.
    ///
    /// # Errors
    ///
    /// Returns an error if an activated Event is unreadable or registration fails.
    pub async fn register_ledger_reader(&self) -> Result<Option<LedgerReaderLease>, LedgerError> {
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
    ) -> Result<Option<LedgerReaderLease>, LedgerError> {
        let Pool::Sqlite(pool) = &self.pool else {
            return Ok(None);
        };
        // Baseline Events are always readable. The registry records the pairs
        // whose activation can change deployment compatibility.
        let readable: Vec<_> = GatedEventKind::ALL
            .into_iter()
            .map(|kind| (kind.name(), SCHEMA_VERSION))
            .chain([
                (report_content::KIND, report_content::VERSION),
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
            ])
            .collect();
        advertise(pool, &readable, progress).await.map(Some)
    }
}

impl LedgerReaderLease {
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
            .is_ok_and(|deadline| Instant::now() < *deadline)
    }

    /// Refresh this registration and reevaluate pending Event activations.
    ///
    /// # Errors
    ///
    /// Returns an error if the registration expired or the database failed.
    pub async fn renew(&self) -> Result<(), LedgerError> {
        let requested_at = Instant::now();
        if !self.is_current() {
            return Err(LedgerError::ReaderLeaseExpired);
        }
        let mut transaction = begin(&self.pool).await?;
        let now = database_time(&mut transaction).await?;
        let result = sqlx::query(
            "UPDATE azami_ledger_readers SET expires_at = ?
             WHERE id = ? AND expires_at > ?",
        )
        .bind(now + lease_millis())
        .bind(&self.id)
        .bind(now)
        .execute(&mut *transaction)
        .await
        .map_err(|_| LedgerError::Write)?;
        if result.rows_affected() != 1 {
            return Err(LedgerError::ReaderLeaseExpired);
        }
        activate(&mut transaction, now).await?;
        transaction.commit().await.map_err(|_| LedgerError::Write)?;
        *self
            .local_deadline
            .write()
            .map_err(|_| LedgerError::Write)? = requested_at + LEASE;
        Ok(())
    }

    /// Retire this registration after the server has stopped serving.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot remove the registration.
    pub async fn retire(&self) -> Result<(), LedgerError> {
        let mut transaction = begin(&self.pool).await?;
        sqlx::query("DELETE FROM azami_ledger_readers WHERE id = ?")
            .bind(&self.id)
            .execute(&mut *transaction)
            .await
            .map_err(|_| LedgerError::Write)?;
        let now = database_time(&mut transaction).await?;
        activate(&mut transaction, now).await?;
        transaction.commit().await.map_err(|_| LedgerError::Write)
    }
}

async fn advertise(
    pool: &SqlitePool,
    readable: &[(&str, i64)],
    mut progress: impl FnMut(&'static str),
) -> Result<LedgerReaderLease, LedgerError> {
    let requested_at = Instant::now();
    progress("begin_write_transaction");
    let mut transaction = begin(pool).await?;
    progress("check_active_event_versions");
    let readable = serde_json::to_string(readable).map_err(|_| LedgerError::Write)?;
    let unsupported: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM azami_ledger_active_events AS active
            WHERE NOT EXISTS (
                SELECT 1 FROM json_each(?) AS supported
                WHERE json_extract(supported.value, '$[0]') = active.event_type
                  AND json_extract(supported.value, '$[1]') = active.schema_version
            )
        )",
    )
    .bind(&readable)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| LedgerError::Read)?;
    if unsupported {
        return Err(LedgerError::ReaderIncompatible);
    }

    progress("insert_reader");
    let now = database_time(&mut transaction).await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO azami_ledger_readers (id, expires_at, readable_events)
         VALUES (lower(hex(randomblob(16))), ?, ?) RETURNING id",
    )
    .bind(now + lease_millis())
    .bind(readable)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|_| LedgerError::Write)?;
    progress("activate_event_versions");
    activate(&mut transaction, now).await?;
    progress("commit");
    transaction.commit().await.map_err(|_| LedgerError::Write)?;
    Ok(LedgerReaderLease {
        pool: pool.clone(),
        id,
        local_deadline: RwLock::new(requested_at + LEASE),
    })
}

async fn activate(transaction: &mut Transaction<'_, Sqlite>, now: i64) -> Result<(), LedgerError> {
    sqlx::query("DELETE FROM azami_ledger_readers WHERE expires_at <= ?")
        .bind(now)
        .execute(&mut **transaction)
        .await
        .map_err(|_| LedgerError::Write)?;

    // Form a union of the live advertisements, then keep only pairs that
    // occur in every live advertisement. Activated pairs remain durable.
    sqlx::query(
        "INSERT OR IGNORE INTO azami_ledger_active_events (event_type, schema_version)
         SELECT json_extract(supported.value, '$[0]'), json_extract(supported.value, '$[1]')
         FROM azami_ledger_readers AS reader, json_each(reader.readable_events) AS supported
         GROUP BY 1, 2
         HAVING COUNT(DISTINCT reader.id) = (SELECT COUNT(*) FROM azami_ledger_readers)",
    )
    .execute(&mut **transaction)
    .await
    .map_err(|_| LedgerError::Write)?;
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

async fn begin(pool: &SqlitePool) -> Result<Transaction<'_, Sqlite>, LedgerError> {
    pool.begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| LedgerError::Write)
}

pub(super) async fn database_time(
    transaction: &mut Transaction<'_, Sqlite>,
) -> Result<i64, LedgerError> {
    sqlx::query_scalar("SELECT CAST(unixepoch('subsec') * 1000 AS INTEGER)")
        .fetch_one(&mut **transaction)
        .await
        .map_err(|_| LedgerError::Read)
}

fn lease_millis() -> i64 {
    i64::try_from(LEASE.as_millis()).expect("lease duration fits in SQLite INTEGER")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MigrationMode;

    #[tokio::test]
    async fn version_one_delivery_events_wait_for_readers_with_the_new_codecs() {
        let storage = Storage::connect("sqlite://:memory:").await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let Pool::Sqlite(pool) = &storage.pool else {
            unreachable!();
        };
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
        let older = advertise(pool, &old_capabilities, |_| {}).await.unwrap();
        let mut stages = Vec::new();
        let _newer = storage
            .register_ledger_reader_with_progress(|stage| stages.push(stage))
            .await
            .unwrap()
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

        let mut transaction = begin(pool).await.unwrap();
        for kind in delivery {
            assert_eq!(
                require_active(&mut transaction, kind, 1).await,
                Err(LedgerError::EventKindUnavailable),
            );
        }
        transaction.commit().await.unwrap();
        older.retire().await.unwrap();

        let mut transaction = begin(pool).await.unwrap();
        for kind in delivery {
            assert_eq!(require_active(&mut transaction, kind, 1).await, Ok(()));
        }
        transaction.commit().await.unwrap();
        assert!(matches!(
            advertise(pool, &old_capabilities, |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }

    #[tokio::test]
    async fn old_readers_block_fenced_reservations_until_they_retire() {
        let storage = Storage::connect("sqlite://:memory:").await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let Pool::Sqlite(pool) = &storage.pool else {
            unreachable!();
        };
        let legacy_kind = GatedEventKind::DeliveryOfferReserved.name();
        let fenced_kind = GatedEventKind::DeliveryFencedOfferReserved.name();
        let legacy = advertise(pool, &[(legacy_kind, SCHEMA_VERSION)], |_| {})
            .await
            .unwrap();
        let _current = storage.register_ledger_reader().await.unwrap();

        let mut transaction = begin(pool).await.unwrap();
        assert_eq!(
            require_active(&mut transaction, legacy_kind, SCHEMA_VERSION).await,
            Ok(())
        );
        assert_eq!(
            require_active(
                &mut transaction,
                fenced_kind,
                super::super::FENCED_OFFER_VERSION
            )
            .await,
            Err(LedgerError::EventKindUnavailable)
        );
        transaction.commit().await.unwrap();

        legacy.retire().await.unwrap();
        let mut transaction = begin(pool).await.unwrap();
        assert_eq!(
            require_active(
                &mut transaction,
                fenced_kind,
                super::super::FENCED_OFFER_VERSION
            )
            .await,
            Ok(())
        );
        transaction.commit().await.unwrap();
        assert!(matches!(
            advertise(pool, &[(legacy_kind, SCHEMA_VERSION)], |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
    }

    #[tokio::test]
    async fn an_old_delivery_reader_allows_binding_but_blocks_input_admission() {
        let storage = Storage::connect("sqlite://:memory:").await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let Pool::Sqlite(pool) = &storage.pool else {
            unreachable!();
        };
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
        let _old = advertise(pool, &readable, |_| {}).await.unwrap();
        let _current = storage.register_ledger_reader().await.unwrap();
        let mut transaction = begin(pool).await.unwrap();
        assert_eq!(
            require_active(
                &mut transaction,
                GatedEventKind::DeliverySessionBound.name(),
                SCHEMA_VERSION,
            )
            .await,
            Ok(())
        );
        assert_eq!(
            require_active(
                &mut transaction,
                GatedEventKind::DeliveryInputAdmitted.name(),
                SCHEMA_VERSION,
            )
            .await,
            Err(LedgerError::EventKindUnavailable)
        );
        transaction.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn activates_only_the_versions_every_live_reader_can_read() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("registry.sqlite");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let Pool::Sqlite(pool) = &storage.pool else {
            unreachable!();
        };
        let kind = report_content::KIND;
        let older = advertise(pool, &[(kind, 1)], |_| {}).await.unwrap();
        let newer = advertise(pool, &[(kind, 1), (kind, 2)], |_| {})
            .await
            .unwrap();
        let mut transaction = begin(pool).await.unwrap();
        assert_eq!(require_active(&mut transaction, kind, 1).await, Ok(()));
        assert_eq!(
            require_active(&mut transaction, kind, 2).await,
            Err(LedgerError::EventKindUnavailable),
        );
        transaction.commit().await.unwrap();

        // An expired instance no longer blocks activation, and its original
        // registration cannot be reused by a resumed process.
        sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = ?")
            .bind(&older.id)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(older.renew().await, Err(LedgerError::ReaderLeaseExpired));
        newer.renew().await.unwrap();
        newer.retire().await.unwrap();

        let mut transaction = begin(pool).await.unwrap();
        assert_eq!(require_active(&mut transaction, kind, 2).await, Ok(()));
        transaction.commit().await.unwrap();
        assert!(matches!(
            advertise(pool, &[(kind, 1)], |_| {}).await,
            Err(LedgerError::ReaderIncompatible)
        ));
        assert!(
            advertise(pool, &[(kind, 1), (kind, 2)], |_| {})
                .await
                .is_ok()
        );
    }
}
