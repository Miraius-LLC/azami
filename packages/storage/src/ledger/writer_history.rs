use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::*;

#[cfg(test)]
tokio::task_local! {
    pub(in crate::ledger) static TEST_EVENT_COPIES: std::cell::Cell<(u64, u64)>;
}

#[cfg(test)]
fn record_shared_copy(history: &Arc<TeamHistory>) {
    if Arc::strong_count(history) > 1 {
        let _ = TEST_EVENT_COPIES.try_with(|sample| {
            let (copies, events) = sample.get();
            sample.set((copies + 1, events));
        });
    }
}

const MAX_WEIGHT: usize = 256 * 1024 * 1024;

/// Recent committed histories, scoped to a single Storage instance.
#[derive(Clone, Default)]
pub(crate) struct WriterHistories(Arc<Mutex<VecDeque<Arc<TeamHistory>>>>);

impl WriterHistories {
    fn take(&self, id: &RunId) -> Option<Arc<TeamHistory>> {
        let mut entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = entries.iter().position(|history| history.is_for(id))?;
        entries.remove(index)
    }

    fn remember(&self, history: Arc<TeamHistory>) {
        let Some(id) = history.run.as_ref().map(Run::id) else {
            return;
        };
        if history.weight > MAX_WEIGHT {
            return;
        }
        let mut discarded = Vec::new();
        let mut entries = self
            .0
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
        while weight > MAX_WEIGHT {
            // Rebuilding a larger history costs more. Break ties by dropping the oldest.
            let victim = entries
                .iter()
                .enumerate()
                .rev()
                .min_by_key(|(_, entry)| entry.weight);
            let Some((index, entry)) = victim else { break };
            weight -= entry.weight;
            discarded.extend(entries.remove(index));
        }
        drop(entries);
        drop(discarded);
    }

    #[cfg(test)]
    pub(super) fn retained_weight(&self) -> (usize, usize) {
        let entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            entries.len(),
            entries.iter().map(|entry| entry.weight).sum(),
        )
    }
}

#[derive(Clone)]
pub(super) struct TeamHistory {
    pub(super) run: Option<Run>,
    pub(super) rows: Vec<LedgerEvent>,
    weight: usize,
}

impl TeamHistory {
    fn is_for(&self, id: &RunId) -> bool {
        self.run.as_ref().is_some_and(|run| run.id() == id)
    }

    pub(super) fn projection(&self) -> Result<&Run, LedgerError> {
        self.run.as_ref().ok_or(LedgerError::InvalidEvent)
    }

    fn sequence(&self) -> i64 {
        self.rows.last().map_or(i64::MIN, |row| row.sequence)
    }
}

pub(super) struct WriterHistory {
    cache: WriterHistories,
    pending: Option<PendingHistory>,
}

impl WriterHistories {
    fn prefix_sequence(&self, id: &RunId, through: i64) -> Option<i64> {
        let entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries
            .iter()
            .find(|history| history.is_for(id))
            .map(|history| history.sequence())
            .filter(|sequence| *sequence <= through)
    }

    fn prefix_at(&self, id: &RunId, sequence: i64) -> Option<Arc<TeamHistory>> {
        let entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries
            .iter()
            .find(|history| history.is_for(id) && history.sequence() == sequence)
            .cloned()
    }

    /// Inspect one snapshot without acquiring its writer fence. Keep only a
    /// sequence across SQL awaits, so a reader waiting for I/O does not pin a
    /// prefix while a writer needs to extend it.
    pub(super) async fn read_snapshot<T>(
        &self,
        transaction: &mut LedgerTransaction,
        id: &RunId,
        through: Option<i64>,
        inspect: impl FnOnce(&Run, [&[LedgerEvent]; 2]) -> Result<T, LedgerError> + Send,
    ) -> Result<T, LedgerError> {
        let last = through.unwrap_or(i64::MAX);
        if let Some(sequence) = self.prefix_sequence(id, last) {
            let suffix = match through {
                Some(last) if sequence == last => Vec::new(),
                Some(last) => {
                    read_run_events_range(transaction.connection(), id, sequence + 1, last).await?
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
                        return self.inspect_complete_snapshot(rows, inspect);
                    }
                    rows.remove(0);
                    decode_history(rows)?
                }
            };
            #[cfg(test)]
            member_discovery_tests::directory_trial::count_rows(suffix.len());
            if let Some(prefix) = self.prefix_at(id, sequence) {
                let run = prefix.projection()?;
                if suffix.is_empty() {
                    return inspect(run, [&prefix.rows, &[]]);
                }
                let mut run = run.clone();
                run.replay_suffix(&formation_events(&suffix))
                    .map_err(|_| LedgerError::InvalidEvent)?;
                return inspect(&run, [&prefix.rows, &suffix]);
            }
        }

        // A newer prefix (or one a writer took while SQL was in flight)
        // cannot supply this snapshot. Publish only complete validated reads
        // and let the cache's sequence check keep any newer committed value.
        let rows = fetch_run_event_rows(transaction.connection(), id, i64::MIN, last).await?;
        self.inspect_complete_snapshot(rows, inspect)
    }

    fn inspect_complete_snapshot<T>(
        &self,
        rows: Vec<EventRow>,
        inspect: impl FnOnce(&Run, [&[LedgerEvent]; 2]) -> Result<T, LedgerError>,
    ) -> Result<T, LedgerError> {
        let weight = rows.iter().map(event_weight).fold(0, usize::saturating_add);
        let rows = decode_history(rows)?;
        #[cfg(test)]
        member_discovery_tests::directory_trial::count_rows(rows.len());
        let run = Run::replay(&formation_events(&rows)).map_err(|_| LedgerError::InvalidEvent)?;
        let result = inspect(&run, [&rows, &[]]);
        self.remember(Arc::new(TeamHistory {
            run: Some(run),
            rows,
            weight,
        }));
        result
    }
}

fn formation_events(rows: &[LedgerEvent]) -> Vec<RunEvent> {
    rows.iter().map(|row| row.entry.event.clone()).collect()
}

struct PendingHistory {
    id: RunId,
    history: Arc<TeamHistory>,
    committed: CommittedPrefix,
}

enum CommittedPrefix {
    Empty,
    Unchanged,
    Extended {
        run: Box<Run>,
        rows: usize,
        weight: usize,
    },
}

impl PendingHistory {
    fn extend(&mut self, rows: Vec<LedgerEvent>, weight: usize) -> Result<(), LedgerError> {
        #[cfg(test)]
        record_shared_copy(&self.history);
        let history = Arc::make_mut(&mut self.history);
        if matches!(self.committed, CommittedPrefix::Unchanged)
            && let Some(run) = &history.run
        {
            // Keep the old projection and row boundary without copying the history.
            self.committed = CommittedPrefix::Extended {
                run: Box::new(run.clone()),
                rows: history.rows.len(),
                weight: history.weight,
            };
        }
        let events = rows
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>();
        #[cfg(test)]
        messages::tests::record_replay(rows.len());
        if let Some(run) = &mut history.run {
            run.replay_suffix(&events)
                .map_err(|_| LedgerError::InvalidEvent)?;
        } else {
            history.run = Some(Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?);
        }
        history.weight = history.weight.saturating_add(weight);
        history.rows.extend(rows);
        #[cfg(test)]
        if history.rows.len() >= 40_000 && std::env::var_os("AZAMI_EXPECT_WRITER_SUFFIX").is_some()
        {
            println!(
                "writer_cache rows={} weight_bytes={}",
                history.rows.len(),
                history.weight
            );
        }
        Ok(())
    }

    fn committed(mut self) -> Option<Arc<TeamHistory>> {
        match self.committed {
            CommittedPrefix::Empty => return None,
            CommittedPrefix::Unchanged => {}
            CommittedPrefix::Extended { run, rows, weight } => {
                #[cfg(test)]
                record_shared_copy(&self.history);
                let history = Arc::make_mut(&mut self.history);
                history.run = Some(*run);
                history.rows.truncate(rows);
                // Release excess capacity if a large canceled suffix forced the vector to grow.
                if history.rows.capacity() > rows.saturating_mul(2) {
                    history.rows.shrink_to_fit();
                }
                history.weight = weight;
            }
        }
        Some(self.history)
    }
}

impl WriterHistory {
    pub(super) fn new(cache: WriterHistories) -> Self {
        Self {
            cache,
            pending: None,
        }
    }

    fn open(&mut self, id: &RunId) -> i64 {
        if !self
            .pending
            .as_ref()
            .is_some_and(|pending| &pending.id == id)
        {
            self.restore();
            let (history, committed) = match self.cache.take(id) {
                Some(history) => (history, CommittedPrefix::Unchanged),
                None => (
                    Arc::new(TeamHistory {
                        run: None,
                        rows: Vec::new(),
                        weight: 0,
                    }),
                    CommittedPrefix::Empty,
                ),
            };
            self.pending = Some(PendingHistory {
                id: id.clone(),
                history,
                committed,
            });
        }
        self.pending
            .as_ref()
            .expect("opened writer history")
            .history
            .sequence()
    }

    fn restore(&mut self) {
        if let Some(history) = self.pending.take().and_then(PendingHistory::committed) {
            self.cache.remember(history);
        }
    }

    pub(super) fn publish(mut self) {
        if let Some(pending) = self.pending.take() {
            if pending.history.weight <= MAX_WEIGHT {
                self.cache.remember(pending.history);
            } else if let Some(prefix) = pending.committed() {
                self.cache.remember(prefix);
            }
        }
    }
}

impl Drop for WriterHistory {
    fn drop(&mut self) {
        self.restore();
    }
}

impl LedgerTransaction {
    /// Reuse a read within this writer before staging any new Events.
    pub(super) fn previously_read_writer_history(&self, id: &RunId) -> Option<Arc<TeamHistory>> {
        self.writer_history
            .as_ref()?
            .pending
            .as_ref()
            .filter(|pending| &pending.id == id)
            .map(|pending| pending.history.clone())
    }

    /// Read the current history under the database writer lock. Call on the
    /// command path outside savepoints. The completed transaction publishes
    /// the prefix after COMMIT, allowing other Storage instances to append.
    pub(super) async fn current_writer_history(
        &mut self,
        id: &RunId,
    ) -> Result<Arc<TeamHistory>, LedgerError> {
        let writer = self.writer_history.as_mut().ok_or(LedgerError::Write)?;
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
        if !rows.is_empty() {
            let weight = rows.iter().map(event_weight).fold(0, usize::saturating_add);
            let rows = decode_history(rows)?;
            let update = writer
                .pending
                .as_mut()
                .expect("opened writer history")
                .extend(rows, weight);
            if let Err(error) = update {
                writer.restore();
                return Err(error);
            }
        }
        Ok(writer
            .pending
            .as_ref()
            .expect("opened writer history")
            .history
            .clone())
    }
}

// Budget the fixed decoded row and projection overhead and charge for both
// decoded strings and their projection copies. This is an admission weight,
// independent of database compression and allocator implementation.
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
    (2 * std::mem::size_of::<LedgerEvent>()).saturating_add(text_bytes.saturating_mul(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weight_budget_preserves_the_most_expensive_prefix() {
        let cache = WriterHistories::default();
        let add = |id: &str, weight| {
            let first = include_str!("../../tests/fixtures/ledger-v1.jsonl")
                .lines()
                .next()
                .unwrap();
            let RunTransition::Start(start) = v1::decode(first).unwrap() else {
                panic!("fixture starts a Team");
            };
            cache.remember(Arc::new(TeamHistory {
                run: Some(Run::start(RunId(id.into()), start).unwrap()),
                rows: Vec::new(),
                weight,
            }));
        };
        add("large", 192 * 1024 * 1024);
        add("medium", 48 * 1024 * 1024);
        add("small", 36 * 1024 * 1024);
        assert_eq!(cache.retained_weight(), (2, 240 * 1024 * 1024));
        assert!(cache.take(&RunId("large".into())).is_some());
        assert!(cache.take(&RunId("small".into())).is_none());
    }
}
