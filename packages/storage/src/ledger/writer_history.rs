use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::*;

#[cfg(test)]
tokio::task_local! {
    pub(in crate::ledger) static TEST_EVENT_COPIES: std::cell::Cell<(u64, u64)>;
}

const MAX_WEIGHT: usize = 256 * 1024 * 1024;
const COMPACT_CHUNKS: usize = 32;
const SMALL_CHUNK: usize = 32;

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
        let Some(id) = history.run.as_deref().map(Run::id) else {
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

/// Ordered Event slices borrowed from a single validated Ledger snapshot.
#[derive(Clone, Copy)]
pub struct HistoryEvents<'a> {
    chunks: &'a [Arc<Vec<LedgerEvent>>],
    tail: &'a [LedgerEvent],
}

impl<'a> HistoryEvents<'a> {
    pub(super) fn from_slice(rows: &'a [LedgerEvent]) -> Self {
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
        self.with_suffix(&[])
    }

    fn with_suffix<'a>(&'a self, suffix: &'a [LedgerEvent]) -> HistoryEvents<'a> {
        HistoryEvents {
            chunks: &self.chunks,
            tail: suffix,
        }
    }

    fn sequence(&self) -> i64 {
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
        let mut rows = Vec::new();
        for chunk in self.chunks.drain(start..) {
            rows.append(&mut Arc::unwrap_or_clone(chunk));
        }
        self.chunks.push(Arc::new(rows));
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
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<T, LedgerError> + Send,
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
                    return inspect(run, prefix.events());
                }
                let mut run = run.clone();
                run.replay_suffix(&formation_events(&suffix))
                    .map_err(|_| LedgerError::InvalidEvent)?;
                return inspect(&run, prefix.with_suffix(&suffix));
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
        inspect: impl FnOnce(&Run, HistoryEvents<'_>) -> Result<T, LedgerError>,
    ) -> Result<T, LedgerError> {
        let weight = rows.iter().map(event_weight).fold(0, usize::saturating_add);
        let rows = decode_history(rows)?;
        #[cfg(test)]
        member_discovery_tests::directory_trial::count_rows(rows.len());
        let run = Run::replay(&formation_events(&rows)).map_err(|_| LedgerError::InvalidEvent)?;
        let result = inspect(&run, HistoryEvents::from_slice(&rows));
        self.remember(Arc::new(TeamHistory {
            run: Some(Arc::new(run)),
            chunks: vec![Arc::new(rows)],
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
    committed: Option<Arc<TeamHistory>>,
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
            let committed = self.cache.take(id);
            let history = committed.clone().unwrap_or_else(|| {
                Arc::new(TeamHistory {
                    run: None,
                    chunks: Vec::new(),
                    weight: 0,
                })
            });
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
        if let Some(history) = self.pending.take().and_then(|pending| pending.committed) {
            self.cache.remember(history);
        }
    }

    pub(super) fn publish(mut self) {
        if let Some(PendingHistory {
            mut history,
            committed,
            ..
        }) = self.pending.take()
        {
            if history.weight <= MAX_WEIGHT {
                drop(committed);
                if let Some(history) = Arc::get_mut(&mut history) {
                    history.compact_tail();
                }
                self.cache.remember(history);
            } else if let Some(prefix) = committed {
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

    fn history(id: &str, weight: usize, ended: bool) -> TeamHistory {
        let first = include_str!("../../tests/fixtures/ledger-v1.jsonl")
            .lines()
            .next()
            .unwrap();
        let RunTransition::Start(start) = v1::decode(first).unwrap() else {
            panic!("fixture starts a Team");
        };
        let id = RunId(id.into());
        let mut run = Run::start(id.clone(), start).unwrap();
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
        for (id, weight) in [("large", 192), ("medium", 48), ("small", 36)] {
            cache.remember(Arc::new(history(id, weight * 1024 * 1024, false)));
        }
        assert_eq!(cache.retained_weight(), (2, 240 * 1024 * 1024));
        assert!(cache.take(&RunId("large".into())).is_some());
        assert!(cache.take(&RunId("small".into())).is_none());
    }

    #[test]
    fn the_weight_budget_evicts_ended_teams_first() {
        let cache = WriterHistories::default();
        for (id, weight, ended) in [
            ("closed", 192, true),
            ("medium", 48, false),
            ("small", 36, false),
        ] {
            cache.remember(Arc::new(history(id, weight * 1024 * 1024, ended)));
        }
        assert_eq!(cache.retained_weight(), (2, 84 * 1024 * 1024));
        assert!(cache.take(&RunId("closed".into())).is_none());
        assert!(cache.take(&RunId("medium".into())).is_some());
        assert!(cache.take(&RunId("small".into())).is_some());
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
        let last = 40 + i64::try_from(COMPACT_CHUNKS).unwrap();
        for sequence in 41..=last {
            history.chunks.push(Arc::new(vec![row(sequence)]));
        }
        let reader = history.clone();
        history.compact_tail();
        assert_eq!(history.chunks.len(), 2);
        assert!(Arc::ptr_eq(&prefix, &history.chunks[0]));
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
