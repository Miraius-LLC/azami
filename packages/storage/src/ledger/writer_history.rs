use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::*;

#[cfg(test)]
tokio::task_local! {
    pub(in crate::ledger) static TEST_EVENT_COPIES: std::cell::Cell<(u64, u64)>;
    // Runs on the blocking thread immediately before one replay starts.
    static TEST_REPLAY_PAUSE: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>>;
}

const MAX_WEIGHT: usize = 512 * 1024 * 1024;
const COMPACT_CHUNKS: usize = 32;
const SMALL_CHUNK: usize = 32;

/// Recent committed histories, scoped to a single Storage instance.
#[derive(Clone)]
pub(crate) struct WriterHistories {
    entries: Arc<Mutex<VecDeque<Arc<TeamHistory>>>>,
    unreadable: Arc<Mutex<Vec<UnreadableTeam>>>,
    replay_slots: Arc<Semaphore>,
}

impl Default for WriterHistories {
    fn default() -> Self {
        Self {
            entries: Arc::default(),
            unreadable: Arc::default(),
            replay_slots: Arc::new(Semaphore::new(2)),
        }
    }
}

/// A Team whose stored Events a writer could not read through `latest`.
#[derive(Clone)]
struct UnreadableTeam {
    id: RunId,
    latest: i64,
    error: LedgerError,
    reported: bool,
}

fn warn_active_eviction() {
    static WARNED: std::sync::Once = std::sync::Once::new();
    WARNED.call_once(|| {
        tracing::warn!(
            event = "ledger_history_active_eviction",
            budget_bytes = MAX_WEIGHT,
            "Evicted an active Team history"
        );
    });
}

impl WriterHistories {
    fn remember(&self, history: Arc<TeamHistory>) {
        let Some(run) = history.run.as_deref() else {
            return;
        };
        let id = run.id();
        if history.weight > MAX_WEIGHT {
            if !run.is_ended() {
                warn_active_eviction();
            }
            return;
        }
        let mut discarded = Vec::new();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = entries.iter().position(|entry| entry.is_for(id)) {
            if entries[index].sequence() >= history.sequence() {
                return;
            }
            discarded.extend(entries.remove(index));
        }
        let mut weight = history.weight + entries.iter().map(|entry| entry.weight).sum::<usize>();
        entries.push_front(history);
        let mut evicted_active = false;
        while weight > MAX_WEIGHT {
            // Evict ended Teams first, then preserve costlier active histories.
            // Break ties by dropping the oldest.
            let victim = entries.iter().enumerate().rev().min_by_key(|(_, entry)| {
                (
                    !entry.run.as_deref().is_some_and(Run::is_ended),
                    entry.weight,
                )
            });
            let Some((index, entry)) = victim else { break };
            weight -= entry.weight;
            evicted_active |= entry.run.as_deref().is_some_and(|run| !run.is_ended());
            discarded.extend(entries.remove(index));
        }
        drop(entries);
        drop(discarded);
        if evicted_active {
            warn_active_eviction();
        }
    }

    fn known_unreadable(&self, id: &RunId) -> Option<UnreadableTeam> {
        self.unreadable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|team| &team.id == id)
            .cloned()
    }

    fn remember_unreadable(&self, id: &RunId, team: Option<UnreadableTeam>) {
        let mut unreadable = self
            .unreadable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        unreadable.retain(|known| &known.id != id);
        unreadable.extend(team);
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub(crate) fn forget_fixture_prefixes(&self) {
        self.entries.lock().unwrap().clear();
        self.unreadable.lock().unwrap().clear();
    }

    #[cfg(test)]
    pub(super) fn retained_weight(&self) -> (usize, usize) {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            entries.len(),
            entries.iter().map(|entry| entry.weight).sum(),
        )
    }
}

/// Ordered Event slices borrowed from a single validated Ledger snapshot.
#[derive(Clone, Copy)]
pub struct HistoryEvents<'a> {
    chunks: &'a [Arc<Vec<LedgerEvent>>],
    tail: &'a [LedgerEvent],
}

impl<'a> HistoryEvents<'a> {
    /// Borrow existing, contiguous Event rows.
    pub fn from_slice(rows: &'a [LedgerEvent]) -> Self {
        Self {
            chunks: &[],
            tail: rows,
        }
    }

    fn slices(self) -> impl DoubleEndedIterator<Item = &'a [LedgerEvent]> {
        self.chunks
            .iter()
            .map(|chunk| chunk.as_slice())
            .chain(std::iter::once(self.tail))
    }

    /// Iterate in Ledger order, or reverse the iterator to find the latest Event.
    pub fn iter(self) -> impl DoubleEndedIterator<Item = &'a LedgerEvent> {
        self.slices().flatten()
    }

    /// Iterate Events after a previously read position.
    pub fn after(self, sequence: i64) -> impl Iterator<Item = &'a LedgerEvent> {
        self.slices()
            .filter(move |rows| rows.last().is_some_and(|row| row.sequence > sequence))
            .flat_map(move |rows| &rows[rows.partition_point(|row| row.sequence <= sequence)..])
    }
}

#[derive(Clone)]
pub(super) struct TeamHistory {
    pub(super) run: Option<Arc<Run>>,
    chunks: Vec<Arc<Vec<LedgerEvent>>>,
    weight: usize,
}

impl TeamHistory {
    fn is_for(&self, id: &RunId) -> bool {
        self.run.as_ref().is_some_and(|run| run.id() == id)
    }

    pub(super) fn projection(&self) -> Result<&Run, LedgerError> {
        self.run.as_deref().ok_or(LedgerError::InvalidEvent)
    }

    pub(super) fn events(&self) -> HistoryEvents<'_> {
        HistoryEvents {
            chunks: &self.chunks,
            tail: &[],
        }
    }

    /// The Events a command could see and the state they produced. Only a
    /// command older than the latest Event needs another replay.
    pub(super) fn through(&self, last: i64) -> Result<(Run, Vec<&LedgerEvent>), LedgerError> {
        let rows: Vec<_> = self
            .events()
            .iter()
            .take_while(|row| row.sequence <= last)
            .collect();
        let run = if self.sequence() <= last {
            self.projection()?.clone()
        } else {
            let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
            Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?
        };
        Ok((run, rows))
    }

    pub(super) fn sequence(&self) -> i64 {
        self.chunks
            .last()
            .and_then(|chunk| chunk.last())
            .map_or(i64::MIN, |row| row.sequence)
    }

    fn compact_tail(&mut self) {
        let Some(start) = self.chunks.len().checked_sub(COMPACT_CHUNKS) else {
            return;
        };
        if self.chunks[start..]
            .iter()
            .any(|chunk| chunk.len() > SMALL_CHUNK)
        {
            return;
        }
        // Leave the large initial prefix untouched. The caller has released
        // the writer fence before compacting this bounded tail.
        let row_count = self.chunks[start..].iter().map(|chunk| chunk.len()).sum();
        let mut rows = Vec::with_capacity(row_count);
        for chunk in self.chunks.drain(start..) {
            rows.append(&mut Arc::unwrap_or_clone(chunk));
        }
        self.chunks.push(Arc::new(rows));
    }
}

/// Teams that one writer has read. They reach the cache only after COMMIT.
pub(super) struct WriterHistory {
    cache: WriterHistories,
    /// The Team read last is at the end.
    pending: Vec<PendingHistory>,
    unreadable: Vec<UnreadableTeam>,
}

impl WriterHistories {
    fn prefix(&self, id: &RunId, through: i64) -> Option<Arc<TeamHistory>> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries
            .iter()
            .find(|history| history.is_for(id) && history.sequence() <= through)
            .cloned()
    }

    /// Whether the selected Team already has a kept history. Only newer Events
    /// need a replay then, so its reader can skip the foreground replay slot.
    pub(super) fn keeps(&self, team: Option<&RunId>, name: Option<&TeamName>) -> bool {
        (team.is_some() || name.is_some())
            && self
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .filter_map(|history| history.run.as_deref())
                .any(|run| {
                    team.is_none_or(|team| run.id() == team)
                        && name.is_none_or(|name| name.matches_selector(run.id(), run.name()))
                })
    }

    /// Inspect one snapshot without taking the Ledger writer fence. The
    /// selected prefix stays immutable while the next writer is in flight.
    pub(super) async fn read_snapshot<T>(
        &self,
        transaction: &mut LedgerTransaction,
        id: &RunId,
        through: Option<i64>,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<T, LedgerError> + Send,
    ) -> Result<T, LedgerError> {
        self.read_optional_snapshot(transaction, id, through, inspect)
            .await?
            .ok_or(LedgerError::InvalidEvent)
    }

    pub(super) async fn read_optional_snapshot<T>(
        &self,
        transaction: &mut LedgerTransaction,
        id: &RunId,
        through: Option<i64>,
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<T, LedgerError> + Send,
    ) -> Result<Option<T>, LedgerError> {
        let Some(history) = self.snapshot(transaction, id, through).await? else {
            return Ok(None);
        };
        inspect(history.projection()?, history.events()).map(Some)
    }

    pub(super) async fn snapshot(
        &self,
        transaction: &mut LedgerTransaction,
        id: &RunId,
        through: Option<i64>,
    ) -> Result<Option<Arc<TeamHistory>>, LedgerError> {
        if transaction.writer.is_none() && transaction.replay_slot.is_none() {
            return Err(LedgerError::Read);
        }
        self.snapshot_with_optional_replay_slot(transaction, id, through)
            .await
    }

    /// Reuse committed history even when a scan or directory holds no foreground permit.
    pub(super) async fn snapshot_with_optional_replay_slot(
        &self,
        transaction: &mut LedgerTransaction,
        id: &RunId,
        through: Option<i64>,
    ) -> Result<Option<Arc<TeamHistory>>, LedgerError> {
        let last = through.unwrap_or(i64::MAX);
        if let Some(prefix) = self.prefix(id, last) {
            let sequence = prefix.sequence();
            let suffix = match through {
                Some(last) if sequence == last => Vec::new(),
                Some(last) => {
                    fetch_run_event_rows(transaction.connection(), id, sequence + 1, last).await?
                }
                None => {
                    let mut rows = fetch_history_rows(
                        transaction.connection(),
                        READ_VISIBLE_SUFFIX,
                        id,
                        sequence,
                        i64::MIN,
                    )
                    .await?;
                    if rows.first().is_none_or(|row| row.sequence != sequence) {
                        return self.complete_snapshot(rows, transaction).await;
                    }
                    rows.remove(0);
                    rows
                }
            };
            if suffix.is_empty() {
                return Ok(Some(prefix));
            }
            return self
                .replay_read_snapshot(Some(prefix), suffix, transaction)
                .await
                .map(Some);
        }

        // A missing or newer prefix cannot supply this snapshot.
        // Publish only complete validated reads
        // and let the cache's sequence check keep any newer committed value.
        let rows = fetch_run_event_rows(transaction.connection(), id, i64::MIN, last).await?;
        self.complete_snapshot(rows, transaction).await
    }

    async fn complete_snapshot(
        &self,
        rows: Vec<EventRow>,
        transaction: &mut LedgerTransaction,
    ) -> Result<Option<Arc<TeamHistory>>, LedgerError> {
        if rows.is_empty() {
            return Ok(None);
        }
        #[cfg(any(test, feature = "test-fixtures"))]
        let row_count = rows.len();
        let history = self.replay_read_snapshot(None, rows, transaction).await?;
        #[cfg(any(test, feature = "test-fixtures"))]
        crate::test_fixtures::record_cold_snapshot_replay(row_count);
        Ok(Some(history))
    }

    async fn replay_read_snapshot(
        &self,
        prefix: Option<Arc<TeamHistory>>,
        rows: Vec<EventRow>,
        transaction: &mut LedgerTransaction,
    ) -> Result<Arc<TeamHistory>, LedgerError> {
        #[cfg(test)]
        let row_count = rows.len();
        #[cfg(test)]
        let pause = TEST_REPLAY_PAUSE
            .try_with(|pause| pause.borrow_mut().take())
            .ok()
            .flatten();
        let replay = move || {
            #[cfg(test)]
            if let Some(pause) = pause {
                pause();
            }
            replay_snapshot_rows(prefix, rows)
        };
        let outcome = if transaction.writer.is_none() {
            let cache = self.clone();
            Self::run_blocking_replay(transaction.replay_slot.clone(), move || {
                let mut history = replay()?;
                history.compact_tail();
                let history = Arc::new(history);
                // Retain the finished replay even if its caller has timed out.
                cache.remember(history.clone());
                Ok(history)
            })
            .await?
        } else {
            // Do not wait for replay capacity while holding the Ledger writer.
            replay().map(Arc::new)
        };
        #[cfg(test)]
        member_discovery_tests::count_history_rows(row_count);
        let history = outcome?;
        #[cfg(test)]
        member_discovery_tests::directory_trial::count_rows(row_count);
        Ok(history)
    }

    pub(super) async fn acquire_replay_slot(
        &self,
    ) -> Result<Arc<OwnedSemaphorePermit>, LedgerError> {
        self.replay_slots
            .clone()
            .acquire_owned()
            .await
            .map(Arc::new)
            .map_err(|_| LedgerError::Read)
    }

    async fn run_blocking_replay<T: Send + 'static>(
        permit: Option<Arc<OwnedSemaphorePermit>>,
        replay: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, LedgerError> {
        let job = tokio::task::spawn_blocking(move || {
            // A started job keeps its permit even after its caller is cancelled.
            let _permit = permit;
            replay()
        });
        let _abort_queued = AbortQueuedReplay(job.abort_handle());
        job.await.map_err(|_| LedgerError::Read)
    }
}

struct AbortQueuedReplay(tokio::task::AbortHandle);

impl Drop for AbortQueuedReplay {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn replay_snapshot_rows(
    prefix: Option<Arc<TeamHistory>>,
    rows: Vec<EventRow>,
) -> Result<TeamHistory, LedgerError> {
    let weight = rows.iter().map(event_weight).fold(0, usize::saturating_add);
    let rows = decode_history_rows(rows)?;
    let events = formation_events(&rows);
    let mut history = match prefix {
        Some(prefix) => (*prefix).clone(),
        None => TeamHistory {
            run: None,
            chunks: Vec::new(),
            weight: 0,
        },
    };
    if let Some(run) = &mut history.run {
        Arc::make_mut(run)
            .replay_suffix(&events)
            .map_err(|_| LedgerError::InvalidEvent)?;
    } else {
        history.run = Some(Arc::new(
            Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?,
        ));
    }
    history.weight = history.weight.saturating_add(weight);
    history.chunks.push(Arc::new(rows));
    Ok(history)
}

fn formation_events(rows: &[LedgerEvent]) -> Vec<RunEvent> {
    rows.iter().map(|row| row.entry.event.clone()).collect()
}

struct PendingHistory {
    id: RunId,
    history: Arc<TeamHistory>,
}

impl PendingHistory {
    fn extend(&mut self, rows: Vec<LedgerEvent>, weight: usize) -> Result<(), LedgerError> {
        // Clone only the chunk handles and projection handle when the old
        // snapshot still has readers. Its decoded Events remain shared.
        let history = Arc::make_mut(&mut self.history);
        let events = formation_events(&rows);
        #[cfg(test)]
        messages::tests::record_replay(rows.len());
        if let Some(run) = &mut history.run {
            Arc::make_mut(run)
                .replay_suffix(&events)
                .map_err(|_| LedgerError::InvalidEvent)?;
        } else {
            history.run = Some(Arc::new(
                Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?,
            ));
        }
        history.weight = history.weight.saturating_add(weight);
        history.chunks.push(Arc::new(rows));
        #[cfg(test)]
        if std::env::var_os("AZAMI_EXPECT_WRITER_SUFFIX").is_some() {
            let rows = history.events().iter().count();
            if rows >= 40_000 {
                println!("writer_cache rows={rows} weight_bytes={}", history.weight);
            }
        }
        Ok(())
    }
}

impl WriterHistory {
    pub(super) fn new(cache: WriterHistories) -> Self {
        Self {
            cache,
            pending: Vec::new(),
            unreadable: Vec::new(),
        }
    }

    fn open(&mut self, id: &RunId) -> i64 {
        let pending = match self.pending.iter().position(|pending| &pending.id == id) {
            Some(index) => self.pending.remove(index),
            None => PendingHistory {
                id: id.clone(),
                history: self.cache.prefix(id, i64::MAX).unwrap_or_else(|| {
                    Arc::new(TeamHistory {
                        run: None,
                        chunks: Vec::new(),
                        weight: 0,
                    })
                }),
            },
        };
        let sequence = pending.history.sequence();
        self.pending.push(pending);
        sequence
    }

    /// The failure of an earlier read, unless the Team has changed since.
    fn known_unreadable(&mut self, id: &RunId) -> Option<&mut UnreadableTeam> {
        if !self.unreadable.iter().any(|team| &team.id == id) {
            self.unreadable.extend(self.cache.known_unreadable(id));
        }
        self.unreadable.iter_mut().find(|team| &team.id == id)
    }

    pub(super) fn publish(self) {
        for PendingHistory { id, mut history } in self.pending {
            if let Some(history) = Arc::get_mut(&mut history) {
                history.compact_tail();
            }
            if history.run.is_some() {
                self.cache.remember_unreadable(&id, None);
            }
            self.cache.remember(history);
        }
        for team in self.unreadable {
            let id = team.id.clone();
            self.cache.remember_unreadable(&id, Some(team));
        }
    }
}

impl Storage {
    /// The Team as of the last Event this process read, without a query.
    pub fn last_read_team(&self, team: &RunId) -> Option<Arc<Run>> {
        self.writer_histories.prefix(team, i64::MAX)?.run.clone()
    }

    /// Whether a writer would have to read this Team from its first Event.
    pub(super) fn must_replay(&self, team: &RunId) -> bool {
        !self.writer_histories.keeps(Some(team), None)
            && self.writer_histories.known_unreadable(team).is_none()
    }

    /// Keep these histories before taking the writer. The first read of a long
    /// Team can take seconds, and no other write can proceed while it holds the
    /// writer. The writer still reads newer Events and reports a failed read.
    pub(super) async fn replay_before_writer(&self, teams: &[RunId]) {
        for team in teams {
            if self.must_replay(team)
                && let Err(error) = self.with_run_history(team, |_, _| ()).await
            {
                tracing::debug!(team_id = %team.0, reason = error.code(), "Could not read a Team before taking the writer");
            }
        }
    }
}

impl LedgerTransaction {
    /// Reuse a read within this writer before staging any new Events.
    pub(super) fn previously_read_writer_history(&self, id: &RunId) -> Option<Arc<TeamHistory>> {
        self.writer_history
            .as_ref()?
            .pending
            .last()
            .filter(|pending| &pending.id == id)
            .map(|pending| pending.history.clone())
    }

    /// Roll back to a savepoint and drop this writer's reads, which may include
    /// Events that the rollback removes.
    pub(super) async fn rollback_to_savepoint(
        &mut self,
        sql: &'static str,
    ) -> Result<(), sqlx::Error> {
        if let Some(writer) = &mut self.writer_history {
            writer.pending.clear();
            writer.unreadable.clear();
        }
        match self.connection() {
            LedgerConnection::Sqlite(conn) => sqlx::query(sql).execute(conn).await.map(|_| ()),
            LedgerConnection::Postgres(conn) => sqlx::query(sql).execute(conn).await.map(|_| ()),
        }
    }

    /// Whether this unreadable Team still needs its one log entry.
    pub(super) fn report_unreadable(&mut self, id: &RunId) -> bool {
        self.writer_history
            .as_mut()
            .and_then(|writer| writer.known_unreadable(id))
            .is_none_or(|team| !std::mem::replace(&mut team.reported, true))
    }

    /// Read one Team from its kept history plus any newer Events, or return
    /// nothing for a Team without Events. A writer
    /// checks for those Events while it holds the lock.
    pub(super) async fn team_history(
        &mut self,
        id: &RunId,
    ) -> Result<Option<Arc<TeamHistory>>, LedgerError> {
        if self.writer_history.is_some() {
            let history = self.current_writer_history(id).await?;
            return Ok(history.run.is_some().then_some(history));
        }
        self.committed_histories
            .clone()
            .snapshot_with_optional_replay_slot(self, id, None)
            .await
    }

    /// Read one Team whose latest sequence came from this transaction. A kept
    /// history that reaches it needs no further query outside a writer.
    pub(super) async fn team_history_at(
        &mut self,
        id: &RunId,
        latest: Option<i64>,
    ) -> Result<Option<Arc<TeamHistory>>, LedgerError> {
        if self.writer_history.is_some() || latest.is_none() {
            return self.team_history(id).await;
        }
        self.committed_histories
            .clone()
            .snapshot_with_optional_replay_slot(self, id, latest)
            .await
    }

    /// Read a Team that holds a recorded command. An unreadable later Event
    /// must not hide the result, so this needs only the Events through it.
    pub(super) async fn recorded_history(
        &mut self,
        id: &RunId,
        last: i64,
    ) -> Result<Arc<TeamHistory>, LedgerError> {
        if let Some(history) = self.committed_histories.prefix(id, i64::MAX)
            && history.sequence() >= last
        {
            return Ok(history);
        }
        match self.team_history(id).await {
            Ok(Some(history)) => return Ok(history),
            Ok(None)
            | Err(LedgerError::InvalidEvent | LedgerError::UnsupportedSchemaVersion(_)) => {}
            Err(error) => return Err(error),
        }
        let rows = read_run_events_through(self.connection(), id, last).await?;
        let run = Run::replay(&formation_events(&rows)).map_err(|_| LedgerError::InvalidEvent)?;
        Ok(Arc::new(TeamHistory {
            run: Some(Arc::new(run)),
            chunks: vec![Arc::new(rows)],
            weight: 0,
        }))
    }

    /// Read the current history under the database writer lock. Call on the
    /// command path outside savepoints. The completed transaction publishes
    /// the prefix after COMMIT, allowing other Storage instances to append.
    pub(super) async fn current_writer_history(
        &mut self,
        id: &RunId,
    ) -> Result<Arc<TeamHistory>, LedgerError> {
        let writer = self.writer_history.as_mut().ok_or(LedgerError::Write)?;
        if let Some(known) = writer.known_unreadable(id) {
            let (latest, error) = (known.latest, known.error.clone());
            if latest_run_sequence(self.connection(), id).await? == Some(latest) {
                return Err(error);
            }
            let writer = self.writer_history.as_mut().expect("writer history");
            writer.unreadable.retain(|team| &team.id != id);
        }
        let writer = self.writer_history.as_mut().expect("writer history");
        let first = writer.open(id).saturating_add(1);
        let connection = self.connection();
        macro_rules! fetch {
            ($conn:expr) => {
                sqlx::query_as::<_, EventRow>(READ_RANGE)
                    .bind(&id.0)
                    .bind(first)
                    .bind(i64::MAX)
                    .fetch_all($conn)
                    .await
            };
        }
        #[cfg(test)]
        member_discovery_tests::count_history_statement();
        let rows = match connection {
            LedgerConnection::Sqlite(conn) => fetch!(conn),
            LedgerConnection::Postgres(conn) => fetch!(conn),
        }
        .map_err(|_| LedgerError::Read)?;
        let writer = self.writer_history.as_mut().expect("writer history");
        if let Some(latest) = rows.last().map(|row| row.sequence) {
            let weight = rows.iter().map(event_weight).fold(0, usize::saturating_add);
            let pending = writer.pending.last_mut().expect("opened writer history");
            if let Err(error) = decode_history(rows).and_then(|rows| pending.extend(rows, weight)) {
                writer.pending.pop();
                writer.unreadable.push(UnreadableTeam {
                    id: id.clone(),
                    latest,
                    error: error.clone(),
                    reported: false,
                });
                return Err(error);
            }
        }
        let pending = writer.pending.last().expect("opened writer history");
        Ok(pending.history.clone())
    }
}

// Retain one decoded slot per Event. Allow for decoded strings, projection
// copies, and allocation overhead using the measured encoded text proxy in
// docs/experiments/server/history-weight.md.
fn event_weight(row: &EventRow) -> usize {
    let text_bytes = [
        Some(&row.event_id),
        Some(&row.run_id),
        row.assignment_id.as_ref(),
        Some(&row.event_type),
        row.actor_member_id.as_ref(),
        row.actor_role_id.as_ref(),
        row.actor_session_id.as_ref(),
        row.node_id.as_ref(),
        row.command_id.as_ref(),
        row.causation_id.as_ref(),
        Some(&row.transition),
        row.actor_kind.as_ref(),
        row.actor_operator_id.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(String::len)
    .sum::<usize>();
    std::mem::size_of::<LedgerEvent>().saturating_add(text_bytes.saturating_mul(2))
}

#[cfg(test)]
mod tests {
    use std::future::{Future, poll_fn};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::Poll;
    use std::time::Duration;

    use super::*;

    const TEST_DEADLINE: Duration = Duration::from_secs(5);

    fn one_replay_slot() -> WriterHistories {
        WriterHistories {
            replay_slots: Arc::new(Semaphore::new(1)),
            ..WriterHistories::default()
        }
    }

    async fn assert_waiting(mut future: std::pin::Pin<&mut impl Future>) {
        poll_fn(|context| {
            assert!(future.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;
    }

    async fn replay<T: Send + 'static>(
        cache: &WriterHistories,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, LedgerError> {
        WriterHistories::run_blocking_replay(Some(cache.acquire_replay_slot().await?), work).await
    }

    #[test]
    fn cancelling_a_queued_replay_aborts_it_before_start() {
        tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let cache = one_replay_slot();
                let (busy, started) = tokio::sync::oneshot::channel();
                let (release, blocked) = std::sync::mpsc::channel();
                let blocker = tokio::task::spawn_blocking(move || {
                    busy.send(()).unwrap();
                    blocked.recv().unwrap();
                });
                tokio::time::timeout(TEST_DEADLINE, started)
                    .await
                    .unwrap()
                    .unwrap();

                let executed = Arc::new(AtomicBool::new(false));
                let marker = executed.clone();
                let mut queued = Box::pin(replay(&cache, move || {
                    marker.store(true, Ordering::Relaxed);
                }));
                assert_waiting(queued.as_mut()).await;
                assert_eq!(cache.replay_slots.available_permits(), 0);
                drop(queued);

                release.send(()).unwrap();
                blocker.await.unwrap();
                tokio::time::timeout(TEST_DEADLINE, replay(&cache, || ()))
                    .await
                    .unwrap()
                    .unwrap();
                assert!(!executed.load(Ordering::Relaxed));
            });
    }

    #[tokio::test]
    async fn cancelling_a_running_replay_keeps_its_slot_until_completion() {
        let cache = one_replay_slot();
        let running_cache = cache.clone();
        let (busy, started) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let running = tokio::spawn(async move {
            replay(&running_cache, move || {
                busy.send(()).unwrap();
                blocked.recv().unwrap();
            })
            .await
        });
        tokio::time::timeout(TEST_DEADLINE, started)
            .await
            .unwrap()
            .unwrap();
        running.abort();
        assert!(running.await.unwrap_err().is_cancelled());

        let executed = Arc::new(AtomicBool::new(false));
        let marker = executed.clone();
        let mut waiting = Box::pin(replay(&cache, move || {
            marker.store(true, Ordering::Relaxed);
        }));
        assert_waiting(waiting.as_mut()).await;
        drop(waiting);
        assert_eq!(cache.replay_slots.available_permits(), 0);

        release.send(()).unwrap();
        tokio::time::timeout(TEST_DEADLINE, replay(&cache, || ()))
            .await
            .unwrap()
            .unwrap();
        assert!(!executed.load(Ordering::Relaxed));
        assert_eq!(cache.replay_slots.available_permits(), 1);
    }

    #[tokio::test]
    async fn an_abandoned_history_read_leaves_its_replay_for_the_next_attempt() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let mut storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        storage.writer_histories = one_replay_slot();
        let id = RunId("abandoned-replay".into());
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        member_discovery_tests::seed(&storage, &id.0, &binding, false).await;
        storage.writer_histories.forget_fixture_prefixes();

        let (busy, started) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let pause: Box<dyn FnOnce() + Send> = Box::new(move || {
            busy.send(()).unwrap();
            blocked.recv().unwrap();
        });
        let read = TEST_REPLAY_PAUSE.scope(
            std::cell::RefCell::new(Some(pause)),
            storage.with_run_history(&id, |run, _| run.id().clone()),
        );
        // The maintenance deadline drops its read in the same way.
        tokio::time::timeout(TEST_DEADLINE, async {
            tokio::select! {
                started = started => started.unwrap(),
                _ = read => panic!("the read must wait for its paused replay"),
            }
        })
        .await
        .unwrap();
        release.send(()).unwrap();

        // The only replay slot is free again once the abandoned job completes.
        let (retried, _, replayed) = tokio::time::timeout(
            TEST_DEADLINE,
            member_discovery_tests::counted_rows(
                storage.with_run_history(&id, |run, _| run.id().clone()),
            ),
        )
        .await
        .unwrap();
        assert_eq!(retried.unwrap(), Some(id));
        assert_eq!(replayed, 0, "the next attempt must not start over");
    }

    #[tokio::test]
    async fn writer_snapshot_bypasses_replay_slots_and_old_read_preserves_newer_prefix() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let mut storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        storage.writer_histories = one_replay_slot();
        let id = RunId("replay".into());
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        member_discovery_tests::seed(&storage, &id.0, &binding, true).await;
        let latest = storage
            .read_run_latest_sequence(&id)
            .await
            .unwrap()
            .unwrap();
        let cache = storage.writer_histories.clone();
        let occupied = cache.replay_slots.acquire().await.unwrap();

        tokio::time::timeout(TEST_DEADLINE, async {
            let mut writer = storage.begin_ledger_write().await.unwrap();
            let snapshot = cache
                .snapshot(&mut writer.0, &id, None)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(snapshot.sequence(), latest);
            assert!(snapshot.projection().unwrap().is_ended());
            writer.finish(Ok(())).await.unwrap();
        })
        .await
        .expect("writer must proceed while the replay slot is busy");
        assert!(cache.prefix(&id, i64::MAX).is_none());
        drop(occupied);

        let mut unreserved = storage.begin_ledger_read().await.unwrap();
        let missing_permit = cache.snapshot(&mut unreserved.0, &id, None).await;
        assert!(matches!(missing_permit, Err(LedgerError::Read)));
        unreserved.finish(Ok(())).await.unwrap();

        let mut reader = storage.begin_ledger_history_read().await.unwrap();
        let current = cache.snapshot(&mut reader.0, &id, None).await;
        assert_eq!(
            reader.finish(current).await.unwrap().unwrap().sequence(),
            latest
        );
        let mut reader = storage.begin_ledger_history_read().await.unwrap();
        let old = cache.snapshot(&mut reader.0, &id, Some(latest - 1)).await;
        let old = reader.finish(old).await.unwrap().unwrap();
        assert_eq!(old.sequence(), latest - 1);
        assert!(!old.projection().unwrap().is_ended());
        assert_eq!(cache.prefix(&id, i64::MAX).unwrap().sequence(), latest);
    }

    #[tokio::test]
    async fn sqlite_cold_snapshots_wait_without_holding_connections() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        cold_snapshots_wait_without_holding_connections(
            Storage::connect(sqlite_fixture.url()).await.unwrap(),
        )
        .await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_cold_snapshots_wait_without_holding_connections() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url();
        cold_snapshots_wait_without_holding_connections(Storage::connect(url).await.unwrap()).await;
    }

    async fn cold_snapshots_wait_without_holding_connections(storage: Storage) {
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let cold = RunId("replay-pool-read".into());
        let target = RunId("replay-pool-write".into());
        let binding = SeatBinding {
            window_id: None,
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        member_discovery_tests::seed(&storage, &cold.0, &binding, false).await;
        member_discovery_tests::seed(&storage, &target.0, &binding, false).await;
        let actor = SeatingActor::Member {
            member: MemberId("member".into()),
            role: RoleId("lead".into()),
            session_id: binding.session_id.clone(),
        };
        let placement = storage
            .team_rename_placement(&target, &actor, &binding)
            .await
            .unwrap();
        let cache = &storage.writer_histories;
        cache.forget_fixture_prefixes();
        let slots = cache.replay_slots.available_permits() as u32;
        let replay_hold = cache.replay_slots.acquire_many(slots).await.unwrap();

        let connections = match &storage.pool {
            Pool::Sqlite(pool) => pool.options().get_max_connections(),
            Pool::Postgres(pool) => pool.options().get_max_connections(),
        };
        let mut held = Vec::new();
        for _ in 0..connections {
            held.push(storage.begin_ledger_read().await.unwrap());
        }
        let mut readers = Vec::new();
        for _ in 0..connections {
            let mut read = Box::pin(storage.with_run_history(&cold, |run, _| run.id().clone()));
            assert_waiting(read.as_mut()).await;
            readers.push(read);
        }
        let name = azami_formation::TeamName::parse("replay-pool-renamed").unwrap();
        let mut write = Box::pin(storage.rename_team_with_admission(
            team_names::TeamRename {
                run: &target,
                command_id: "replay-pool-rename",
                occurred_at: 2,
                name: &name,
                actor: &actor,
                seat: &binding,
                placement_event_id: &placement,
            },
            || Ok(()),
            None,
        ));
        assert_waiting(write.as_mut()).await;

        // Foreground history readers must wait for replay slots before
        // they can compete with the writer for a connection.
        for transaction in held {
            transaction.finish(Ok(())).await.unwrap();
        }
        let still_waiting = poll_fn(|context| {
            for reader in &mut readers {
                assert!(reader.as_mut().poll(context).is_pending());
            }
            Poll::<()>::Pending
        });
        let recorded = tokio::select! {
            biased;
            () = still_waiting => unreachable!(),
            result = tokio::time::timeout(TEST_DEADLINE, write) => {
                result.expect("writer must get a connection while cold reads wait").unwrap()
            }
        };
        assert_eq!(recorded, name);
        drop(replay_hold);
        for read in readers {
            assert_eq!(read.await.unwrap(), Some(cold.clone()));
        }
    }

    fn history(id: &str, weight: usize, ended: bool) -> TeamHistory {
        let first = include_str!("../../tests/fixtures/ledger-v1.jsonl")
            .lines()
            .next()
            .unwrap();
        let RunTransition::Start(start) = v1::decode(first).unwrap() else {
            panic!("fixture starts a Team");
        };
        let id = RunId(id.into());
        let mut run = Run::start(id.clone(), *start).unwrap();
        if ended {
            run.apply(&RunEvent {
                run: id,
                transition: RunTransition::End,
            })
            .unwrap();
        }
        TeamHistory {
            run: Some(Arc::new(run)),
            chunks: Vec::new(),
            weight,
        }
    }

    #[test]
    fn the_weight_budget_preserves_the_most_expensive_prefix() {
        let cache = WriterHistories::default();
        for (id, weight) in [("large", 384), ("medium", 96), ("small", 72)] {
            cache.remember(Arc::new(history(id, weight * 1024 * 1024, false)));
        }
        assert_eq!(cache.retained_weight(), (2, 480 * 1024 * 1024));
        assert!(cache.prefix(&RunId("large".into()), i64::MAX).is_some());
        assert!(cache.prefix(&RunId("small".into()), i64::MAX).is_none());
    }

    #[test]
    fn the_weight_budget_evicts_ended_teams_first() {
        let cache = WriterHistories::default();
        for (id, weight, ended) in [
            ("closed", 384, true),
            ("medium", 96, false),
            ("small", 72, false),
        ] {
            cache.remember(Arc::new(history(id, weight * 1024 * 1024, ended)));
        }
        assert_eq!(cache.retained_weight(), (2, 168 * 1024 * 1024));
        assert!(cache.prefix(&RunId("closed".into()), i64::MAX).is_none());
        assert!(cache.prefix(&RunId("medium".into()), i64::MAX).is_some());
        assert!(cache.prefix(&RunId("small".into()), i64::MAX).is_some());
    }

    #[test]
    fn compaction_leaves_retained_readers_and_the_large_prefix_intact() {
        let mut history = history("team", 0, false);
        let row = |sequence| LedgerEvent {
            sequence,
            schema_version: 1,
            entry: NewLedgerEvent {
                event_id: format!("event-{sequence}"),
                occurred_at: 0,
                source_at: None,
                node_id: None,
                actor: LedgerActor::default(),
                command_id: None,
                causation_id: None,
                event: RunEvent {
                    run: RunId("team".into()),
                    transition: RunTransition::RecordMessage {
                        by: MemberId("worker".into()),
                    },
                },
            },
            seating_actor: None,
            report_body_digest: None,
            seating_intent_digest: None,
        };
        let prefix = Arc::new((1..=40).map(row).collect::<Vec<_>>());
        history.chunks.push(prefix.clone());
        let last = 41 + i64::try_from(COMPACT_CHUNKS).unwrap();
        for sequence in 41..last - 1 {
            history.chunks.push(Arc::new(vec![row(sequence)]));
        }
        history
            .chunks
            .push(Arc::new(vec![row(last - 1), row(last)]));
        let reader = history.clone();
        history.compact_tail();
        assert_eq!(history.chunks.len(), 2);
        assert!(Arc::ptr_eq(&prefix, &history.chunks[0]));
        let tail = &history.chunks[1];
        assert_eq!(tail.len(), COMPACT_CHUNKS + 1);
        assert_eq!(tail.capacity(), tail.len());
        assert_eq!(history.sequence(), last);
        assert!(history.events().iter().eq(reader.events().iter()));
        assert_eq!(
            history
                .events()
                .after(40)
                .map(|row| row.sequence)
                .collect::<Vec<_>>(),
            (41..=last).collect::<Vec<_>>()
        );
    }
}
