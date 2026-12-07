use azami_formation::{AssignmentId, MemberId, RoleId, Run, RunEvent, RunId, RunTransition};
use sqlx::sqlite::SqliteRow;
use sqlx::{FromRow, Row, Sqlite, SqliteExecutor, SqlitePool, Transaction};

use crate::{Backend, Pool, Storage};

mod v1;
mod write_secrets;

const SCHEMA_VERSION: i64 = 1;

/// Actor identity captured independently of the transition facts.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LedgerActor {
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEvent {
    pub sequence: i64,
    pub schema_version: i64,
    pub entry: NewLedgerEvent,
}

/// Event sequences and Run state at the end of a committed command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerCommandResult {
    pub sequences: Vec<i64>,
    pub projection: Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerError {
    UnsupportedBackend(Backend),
    UnsupportedSchemaVersion(i64),
    InvalidEvent,
    InvalidCommand,
    CommandConflict,
    ContainsSecret,
    Read,
    Write,
}

impl LedgerError {
    /// Returns a stable machine-readable identifier.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnsupportedBackend(_) => "ledger_unsupported_backend",
            Self::UnsupportedSchemaVersion(_) => "ledger_unsupported_schema_version",
            Self::InvalidEvent => "ledger_invalid_event",
            Self::InvalidCommand => "ledger_invalid_command",
            Self::CommandConflict => "ledger_command_conflict",
            Self::ContainsSecret => "ledger_contains_secret",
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
            Self::InvalidEvent => f.write_str("Invalid lifecycle event in the ledger."),
            Self::InvalidCommand => f.write_str("Invalid lifecycle command."),
            Self::CommandConflict => {
                f.write_str("The command ID already identifies different or ambiguous work.")
            }
            Self::ContainsSecret => {
                f.write_str("Remove the credential from the ledger input and retry.")
            }
            Self::Read => f.write_str("Could not read lifecycle events from the ledger."),
            Self::Write => f.write_str("Could not append the lifecycle event to the ledger."),
        }
    }
}

impl std::error::Error for LedgerError {}

impl Storage {
    /// Appends a lifecycle event and returns its global sequence.
    ///
    /// Events with a command ID use the single-event command path. The caller
    /// validates events that carry no command ID.
    ///
    /// # Errors
    ///
    /// Returns an error if the backend does not support the ledger, or if the
    /// event cannot be written, including input containing a recognized
    /// credential. Matching command retries return the original sequence.
    pub async fn append_run_event(&self, entry: &NewLedgerEvent) -> Result<i64, LedgerError> {
        match &self.pool {
            Pool::Sqlite(_) if entry.command_id.is_some() => {
                let result = self.append_run_command(std::slice::from_ref(entry)).await?;
                Ok(result.sequences[0])
            }
            Pool::Sqlite(pool) => append(pool, entry).await,
            Pool::Postgres(_) => Err(LedgerError::UnsupportedBackend(Backend::Postgres)),
        }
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
        match &self.pool {
            Pool::Sqlite(pool) => append_command(pool, entries).await,
            Pool::Postgres(_) => Err(LedgerError::UnsupportedBackend(Backend::Postgres)),
        }
    }

    /// Loads the events of one Run in ascending ledger sequence.
    ///
    /// # Errors
    ///
    /// Returns an error if reading is unsupported or fails, or if a stored
    /// event has unsupported or invalid lifecycle data.
    pub async fn read_run_events(&self, run: &RunId) -> Result<Vec<LedgerEvent>, LedgerError> {
        match &self.pool {
            Pool::Sqlite(pool) => read(pool, run, i64::MAX).await,
            Pool::Postgres(_) => Err(LedgerError::UnsupportedBackend(Backend::Postgres)),
        }
    }
}

fn transition_fields(transition: &RunTransition) -> (&'static str, Option<&AssignmentId>) {
    match transition {
        RunTransition::Start(_) => ("run_started", None),
        RunTransition::SeatMember { .. } => ("member_seated", None),
        RunTransition::IssueAssignment { assignment, .. } => {
            ("assignment_issued", Some(&assignment.id))
        }
        RunTransition::HandoverAssignment { assignment, .. } => {
            ("assignment_handed_over", Some(assignment))
        }
        RunTransition::AcknowledgeAssignment { assignment, .. } => {
            ("assignment_acknowledged", Some(assignment))
        }
        RunTransition::RecordReport { assignment, .. } => ("assignment_reported", Some(assignment)),
        RunTransition::CloseAssignment { assignment, .. } => {
            ("assignment_closed", Some(assignment))
        }
    }
}

fn member_attribution_conflicts(transition: &RunTransition, recorded: Option<&str>) -> bool {
    transition
        .acting_member()
        .zip(recorded)
        .is_some_and(|(acting_member, recorded)| acting_member.0 != recorded)
}

async fn append<'c>(
    executor: impl SqliteExecutor<'c>,
    entry: &NewLedgerEvent,
) -> Result<i64, LedgerError> {
    let transition = &entry.event.transition;
    let (kind, assignment) = transition_fields(transition);
    let data = v1::encode(transition).map_err(|_| LedgerError::Write)?;
    write_secrets::validate(entry, &data)?;
    sqlx::query_scalar(
        "INSERT INTO azami_ledger_events (
            event_id, run_id, assignment_id, event_type, schema_version, occurred_at, source_at,
            actor_member_id, actor_role_id, actor_session_id, node_id, command_id, causation_id, transition
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        RETURNING sequence",
    )
    .bind(&entry.event_id)
    .bind(&entry.event.run.0)
    .bind(assignment.map(|id| id.0.as_str()))
    .bind(kind)
    .bind(SCHEMA_VERSION)
    .bind(entry.occurred_at)
    .bind(entry.source_at)
    .bind(entry.actor.member.as_ref().map(|id| id.0.as_str()))
    .bind(entry.actor.role.as_ref().map(|id| id.0.as_str()))
    .bind(entry.actor.session_id.as_deref())
    .bind(entry.node_id.as_deref())
    .bind(entry.command_id.as_deref())
    .bind(entry.causation_id.as_deref())
    .bind(data)
    .fetch_one(executor)
    .await
    .map_err(|_| LedgerError::Write)
}

#[derive(FromRow)]
struct CommandRange {
    run_id: String,
    first_sequence: i64,
    last_sequence: i64,
}

async fn recorded_range(
    transaction: &mut Transaction<'_, Sqlite>,
    command: &str,
) -> Result<Option<CommandRange>, LedgerError> {
    let recorded = sqlx::query_as(
        "SELECT run_id, first_sequence, last_sequence FROM azami_ledger_command_results
         WHERE command_id = ?",
    )
    .bind(command)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| LedgerError::Read)?;
    if recorded.is_some() {
        return Ok(recorded);
    }

    // Older ledgers recorded command IDs on events without batch boundaries.
    let legacy: Vec<CommandRange> = sqlx::query_as(
        "SELECT run_id, sequence AS first_sequence, sequence AS last_sequence
         FROM azami_ledger_events WHERE command_id = ? LIMIT 2",
    )
    .bind(command)
    .fetch_all(&mut **transaction)
    .await
    .map_err(|_| LedgerError::Read)?;
    if legacy.len() > 1 {
        return Err(LedgerError::CommandConflict);
    }
    Ok(legacy.into_iter().next())
}

async fn append_command(
    pool: &SqlitePool,
    entries: &[NewLedgerEvent],
) -> Result<LedgerCommandResult, LedgerError> {
    let first = entries.first().ok_or(LedgerError::InvalidCommand)?;
    let command = first
        .command_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .ok_or(LedgerError::InvalidCommand)?;
    let run = &first.event.run;
    if entries
        .iter()
        .any(|entry| entry.command_id.as_deref() != Some(command) || &entry.event.run != run)
    {
        return Err(LedgerError::InvalidCommand);
    }

    // Serialize command lookup, validation, and insertion with every ledger writer.
    let mut transaction = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| LedgerError::Write)?;
    if let Some(range) = recorded_range(&mut transaction, command).await? {
        let result = replay_result(&mut transaction, run, command, entries, range).await?;
        transaction.commit().await.map_err(|_| LedgerError::Write)?;
        return Ok(result);
    }

    if entries.iter().any(|entry| {
        member_attribution_conflicts(
            &entry.event.transition,
            entry.actor.member.as_ref().map(|member| member.0.as_str()),
        )
    }) {
        return Err(LedgerError::InvalidEvent);
    }

    let mut history: Vec<_> = read(&mut *transaction, run, i64::MAX)
        .await?
        .into_iter()
        .map(|row| row.entry.event)
        .collect();
    history.extend(entries.iter().map(|entry| entry.event.clone()));
    let projection = Run::replay(&history).map_err(|_| LedgerError::InvalidEvent)?;

    let mut sequences = Vec::with_capacity(entries.len());
    for entry in entries {
        sequences.push(append(&mut *transaction, entry).await?);
    }
    sqlx::query(
        "INSERT INTO azami_ledger_command_results
         (command_id, run_id, first_sequence, last_sequence) VALUES (?, ?, ?, ?)",
    )
    .bind(command)
    .bind(&run.0)
    .bind(sequences.first())
    .bind(sequences.last())
    .execute(&mut *transaction)
    .await
    .map_err(|_| LedgerError::Write)?;
    transaction.commit().await.map_err(|_| LedgerError::Write)?;
    Ok(LedgerCommandResult {
        sequences,
        projection,
    })
}

async fn replay_result(
    transaction: &mut Transaction<'_, Sqlite>,
    run: &RunId,
    command: &str,
    entries: &[NewLedgerEvent],
    range: CommandRange,
) -> Result<LedgerCommandResult, LedgerError> {
    if range.run_id != run.0 {
        return Err(LedgerError::CommandConflict);
    }
    let history = read(&mut **transaction, run, range.last_sequence).await?;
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
    if recorded.len() != entries.len()
        || recorded.iter().zip(entries).any(|(row, entry)| {
            row.entry.event != entry.event
                || row.entry.actor.member != entry.actor.member
                || row.entry.actor.role != entry.actor.role
        })
    {
        return Err(LedgerError::CommandConflict);
    }

    let sequences = recorded.iter().map(|row| row.sequence).collect();
    let events: Vec<_> = history.into_iter().map(|row| row.entry.event).collect();
    let projection = Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?;
    Ok(LedgerCommandResult {
        sequences,
        projection,
    })
}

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
}

impl FromRow<'_, SqliteRow> for EventRow {
    fn from_row(row: &SqliteRow) -> Result<Self, sqlx::Error> {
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
        })
    }
}

impl EventRow {
    fn decode(self) -> Result<LedgerEvent, LedgerError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(LedgerError::UnsupportedSchemaVersion(self.schema_version));
        }
        let transition = v1::decode(&self.transition).map_err(|_| LedgerError::InvalidEvent)?;
        let (kind, assignment) = transition_fields(&transition);
        if kind != self.event_type
            || assignment.map(|id| id.0.as_str()) != self.assignment_id.as_deref()
            || member_attribution_conflicts(&transition, self.actor_member_id.as_deref())
        {
            return Err(LedgerError::InvalidEvent);
        }
        Ok(LedgerEvent {
            sequence: self.sequence,
            schema_version: self.schema_version,
            entry: NewLedgerEvent {
                event_id: self.event_id,
                occurred_at: self.occurred_at,
                source_at: self.source_at,
                actor: LedgerActor {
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

async fn read<'c>(
    executor: impl SqliteExecutor<'c>,
    run: &RunId,
    last_sequence: i64,
) -> Result<Vec<LedgerEvent>, LedgerError> {
    // Keep this projection in the order used by EventRow::from_row.
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT sequence, event_id, run_id, assignment_id, event_type, schema_version,
            occurred_at, source_at, actor_member_id, actor_role_id, actor_session_id, node_id,
            command_id, causation_id, transition
         FROM azami_ledger_events
         WHERE run_id = ? AND sequence <= ?
         ORDER BY sequence",
    )
    .bind(&run.0)
    .bind(last_sequence)
    .fetch_all(executor)
    .await
    .map_err(|_| LedgerError::Read)?;
    rows.into_iter().map(EventRow::decode).collect()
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
