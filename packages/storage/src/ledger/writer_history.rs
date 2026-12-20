use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::*;

const MAX_TEAMS: usize = 4;
const MAX_WEIGHT: usize = 128 * 1024 * 1024;

/// Recent committed histories, scoped to a single Storage instance.
#[derive(Clone, Default)]
pub(crate) struct WriterHistories(Arc<Mutex<VecDeque<Arc<TeamHistory>>>>);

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
    pending: Option<Arc<TeamHistory>>,
}

impl WriterHistory {
    pub(super) fn new(cache: WriterHistories) -> Self {
        Self {
            cache,
            pending: None,
        }
    }

    fn take_prefix(&mut self, id: &RunId) -> Arc<TeamHistory> {
        if self
            .pending
            .as_ref()
            .is_some_and(|history| history.is_for(id))
        {
            return self.pending.take().expect("matching writer history");
        }
        let mut entries = self
            .cache
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = entries.iter().position(|history| history.is_for(id)) {
            return entries.remove(index).expect("matching history index");
        }
        Arc::new(TeamHistory {
            run: None,
            rows: Vec::new(),
            weight: 0,
        })
    }

    pub(super) fn publish(self) {
        let Some(history) = self.pending.filter(|history| history.weight <= MAX_WEIGHT) else {
            return;
        };
        let Some(id) = history.run.as_ref().map(Run::id) else {
            return;
        };
        let mut entries = self
            .cache
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(index) = entries.iter().position(|entry| entry.is_for(id)) {
            if entries[index].sequence() > history.sequence() {
                return;
            }
            entries.remove(index);
        }
        entries.push_front(history);
        while entries.len() > MAX_TEAMS
            || entries.iter().map(|entry| entry.weight).sum::<usize>() > MAX_WEIGHT
        {
            entries.pop_back();
        }
    }
}

impl LedgerTransaction {
    /// Reuse a read within this writer before staging any new Events.
    pub(super) fn previously_read_writer_history(&self, id: &RunId) -> Option<Arc<TeamHistory>> {
        self.writer_history
            .as_ref()?
            .pending
            .as_ref()
            .filter(|history| history.is_for(id))
            .cloned()
    }

    /// Read the current history under the database writer lock. Call on the
    /// command path outside savepoints. The completed transaction publishes
    /// the prefix after COMMIT, allowing other Storage instances to append.
    pub(super) async fn current_writer_history(
        &mut self,
        id: &RunId,
    ) -> Result<Arc<TeamHistory>, LedgerError> {
        let writer = self.writer_history.as_mut().ok_or(LedgerError::Write)?;
        let mut history = writer.take_prefix(id);
        let first = history.sequence().saturating_add(1);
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
        if !rows.is_empty() {
            let weight = rows.iter().map(event_weight).fold(0, usize::saturating_add);
            let rows = decode_history(rows)?;
            let events = rows
                .iter()
                .map(|row| row.entry.event.clone())
                .collect::<Vec<_>>();
            #[cfg(test)]
            messages::tests::record_replay(rows.len());
            let updated = Arc::make_mut(&mut history);
            if let Some(run) = &mut updated.run {
                run.replay_suffix(&events)
                    .map_err(|_| LedgerError::InvalidEvent)?;
            } else {
                updated.run = Some(Run::replay(&events).map_err(|_| LedgerError::InvalidEvent)?);
            }
            updated.weight = updated.weight.saturating_add(weight);
            updated.rows.extend(rows);
            #[cfg(test)]
            if updated.rows.len() >= 40_000
                && std::env::var_os("AZAMI_EXPECT_WRITER_SUFFIX").is_some()
            {
                println!(
                    "writer_cache rows={} weight_bytes={}",
                    updated.rows.len(),
                    updated.weight
                );
            }
        }
        self.writer_history
            .as_mut()
            .expect("writer history")
            .pending = Some(history.clone());
        Ok(history)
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
