use std::{
    future::Future,
    sync::mpsc::{self, SyncSender},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const SLOW_WRITER_THRESHOLD: Duration = Duration::from_secs(1);

macro_rules! writer_entry {
    () => {{
        // The local function's type name carries the enclosing operation name.
        fn ledger_writer_entry() {}
        std::any::type_name_of_val(&ledger_writer_entry)
    }};
}
pub(super) use writer_entry;

#[derive(Default, Clone)]
pub(super) struct WriterDiagnostics {
    sender: Option<SyncSender<Record>>,
    #[cfg(test)]
    acquisition_started: Option<tokio::sync::mpsc::UnboundedSender<Instant>>,
}

impl WriterDiagnostics {
    pub(super) fn start() -> Self {
        let (sender, receiver) = mpsc::sync_channel::<Record>(64);
        let dispatcher = tracing::dispatcher::get_default(Clone::clone);
        let worker = std::thread::Builder::new()
            .name("azami-ledger-log".into())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatcher, || {
                    while let Ok(record) = receiver.recv() {
                        tracing::warn!(
                            event = "ledger_writer_slow",
                            entry = record.entry,
                            phase = record.phase.as_str(),
                            elapsed_ms = record.elapsed_ms,
                            outcome = record.outcome.as_str(),
                            elapsed_lower_bound = record.outcome.is_lower_bound(),
                            timestamp_unix_ms = record.timestamp_unix_ms,
                        );
                    }
                });
            });
        Self {
            sender: worker.ok().map(|_| sender),
            #[cfg(test)]
            acquisition_started: None,
        }
    }

    pub(super) async fn acquire<T, E>(
        &self,
        entry: &'static str,
        operation: impl Future<Output = Result<T, E>>,
    ) -> Result<(T, WriterHold), E> {
        let mut timer = Timer::new(self.clone(), entry, Phase::Acquire);
        #[cfg(test)]
        if let Some(started) = &self.acquisition_started {
            let _ = started.send(timer.started_at);
        }
        #[cfg(test)]
        let _ = TEST_WRITER_ACQUIRING.try_with(|acquiring| acquiring.notify_one());
        #[cfg(test)]
        let _ = TEST_WRITER_COUNT.try_with(|count| count.set(count.get() + 1));
        match operation.await {
            Ok(acquired) => {
                let granted_at = Instant::now();
                timer.record(granted_at, Outcome::Acquired);
                timer.started_at = granted_at;
                timer.phase = Some(Phase::Hold);
                Ok((acquired, WriterHold(timer)))
            }
            Err(error) => {
                timer.record(Instant::now(), Outcome::AcquireFailed);
                Err(error)
            }
        }
    }
}

#[cfg(test)]
tokio::task_local! {
    pub(crate) static TEST_WRITER_COUNT: std::cell::Cell<usize>;
    pub(crate) static TEST_WRITER_HOLD: std::cell::Cell<Duration>;
    pub(crate) static TEST_WRITER_ACQUIRING: std::sync::Arc<tokio::sync::Notify>;
}

pub(super) struct WriterHold(Timer);

impl WriterHold {
    pub(super) async fn complete<T, E>(
        mut self,
        commit: bool,
        operation: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let result = operation.await;
        let outcome = match (result.is_ok(), commit) {
            (true, true) => Outcome::Commit,
            (true, false) => Outcome::Rollback,
            (false, _) => Outcome::CompletionUnconfirmed,
        };
        let ended = Instant::now();
        #[cfg(test)]
        let _ = TEST_WRITER_HOLD.try_with(|sample| {
            sample.set(sample.get() + ended.duration_since(self.0.started_at));
        });
        self.0.record(ended, outcome);
        result
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Acquire,
    Hold,
}

impl Phase {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Acquire => "acquire",
            Self::Hold => "hold",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Acquired,
    AcquireFailed,
    Commit,
    Rollback,
    Cancelled,
    CompletionUnconfirmed,
}

impl Outcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Acquired => "acquired",
            Self::AcquireFailed => "acquire_failed",
            Self::Commit => "commit",
            Self::Rollback => "rollback",
            Self::Cancelled => "cancelled",
            Self::CompletionUnconfirmed => "completion_unconfirmed",
        }
    }

    const fn is_lower_bound(self) -> bool {
        matches!(self, Self::Cancelled | Self::CompletionUnconfirmed)
    }
}

struct Timer {
    diagnostics: WriterDiagnostics,
    entry: &'static str,
    phase: Option<Phase>,
    started_at: Instant,
}

impl Timer {
    fn new(diagnostics: WriterDiagnostics, entry: &'static str, phase: Phase) -> Self {
        Self {
            diagnostics,
            entry,
            phase: Some(phase),
            started_at: Instant::now(),
        }
    }

    fn record(&mut self, ended_at: Instant, outcome: Outcome) {
        let Some(phase) = self.phase.take() else {
            return;
        };
        let elapsed = ended_at.duration_since(self.started_at);
        if let Some(sender) = self.diagnostics.sender.as_ref()
            && elapsed >= SLOW_WRITER_THRESHOLD
        {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let entry = self
                .entry
                .strip_suffix("::ledger_writer_entry")
                .unwrap_or(self.entry)
                .trim_end_matches("::{{closure}}");
            let _ = sender.try_send(Record {
                entry,
                phase,
                elapsed_ms: millis(elapsed),
                outcome,
                timestamp_unix_ms: millis(timestamp),
            });
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if self.phase.is_some() {
            self.record(Instant::now(), Outcome::Cancelled);
        }
    }
}

pub(super) struct Record {
    entry: &'static str,
    phase: Phase,
    elapsed_ms: u64,
    outcome: Outcome,
    timestamp_unix_ms: u64,
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Storage, ledger::LedgerWriteTx};

    pub(crate) fn recorder(
        capacity: usize,
    ) -> (
        WriterDiagnostics,
        mpsc::Receiver<Record>,
        tokio::sync::mpsc::UnboundedReceiver<Instant>,
    ) {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        let (notice, acquisition_started) = tokio::sync::mpsc::unbounded_channel();
        (
            WriterDiagnostics {
                sender: Some(sender),
                acquisition_started: Some(notice),
            },
            receiver,
            acquisition_started,
        )
    }

    #[test]
    fn cancelled_writer_acquisition_is_reported_as_a_lower_bound() {
        let (diagnostics, receiver, _) = recorder(1);
        let mut waiting = Timer::new(diagnostics, writer_entry!(), Phase::Acquire);
        waiting.started_at -= SLOW_WRITER_THRESHOLD;
        drop(waiting);

        let cancelled = receiver.try_recv().unwrap();
        assert!(
            cancelled
                .entry
                .ends_with("::cancelled_writer_acquisition_is_reported_as_a_lower_bound")
        );
        assert_eq!(
            (cancelled.phase, cancelled.outcome),
            (Phase::Acquire, Outcome::Cancelled)
        );
        assert!(cancelled.outcome.is_lower_bound());
        assert!(cancelled.elapsed_ms >= 1_000);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn threshold_and_backpressure_do_not_affect_writer_diagnostics() {
        let (diagnostics, receiver, _) = recorder(1);
        let mut short = Timer::new(diagnostics.clone(), writer_entry!(), Phase::Acquire);
        short.record(
            short.started_at + SLOW_WRITER_THRESHOLD - Duration::from_millis(1),
            Outcome::Acquired,
        );
        assert!(receiver.try_recv().is_err());

        for outcome in [Outcome::Rollback, Outcome::Commit] {
            let mut long = Timer::new(diagnostics.clone(), writer_entry!(), Phase::Hold);
            long.record(long.started_at + SLOW_WRITER_THRESHOLD, outcome);
        }
        let record = receiver.try_recv().unwrap();
        assert_eq!(record.phase, Phase::Hold);
        assert_eq!(record.outcome, Outcome::Rollback);
        assert_eq!(record.elapsed_ms, 1_000);
        assert!(
            record
                .entry
                .ends_with("::threshold_and_backpressure_do_not_affect_writer_diagnostics")
        );
        assert!(!record.outcome.is_lower_bound());
        assert!(receiver.try_recv().is_err());

        drop(receiver);
        let mut disconnected = Timer::new(diagnostics, writer_entry!(), Phase::Hold);
        disconnected.record(
            disconnected.started_at + SLOW_WRITER_THRESHOLD,
            Outcome::Commit,
        );
    }

    #[tokio::test]
    async fn cancelled_or_unconfirmed_holds_are_lower_bounds() {
        let (diagnostics, receiver, _) = recorder(4);
        let mut acquired = Timer::new(diagnostics.clone(), writer_entry!(), Phase::Hold);
        acquired.started_at -= SLOW_WRITER_THRESHOLD;
        drop(acquired);
        let cancelled = receiver.try_recv().unwrap();
        assert_eq!(cancelled.phase, Phase::Hold);
        assert_eq!(cancelled.outcome, Outcome::Cancelled);
        assert!(cancelled.outcome.is_lower_bound());
        assert!(cancelled.elapsed_ms >= 1_000);

        let mut acquired = Timer::new(diagnostics.clone(), writer_entry!(), Phase::Hold);
        acquired.started_at -= SLOW_WRITER_THRESHOLD;
        {
            use std::{future::poll_fn, pin::pin, task::Poll};
            let mut finishing =
                pin!(WriterHold(acquired).complete(true, std::future::pending::<Result<(), ()>>()));
            assert!(
                poll_fn(|context| Poll::Ready(finishing.as_mut().poll(context).is_pending())).await
            );
        }
        let interrupted = receiver.try_recv().unwrap();
        assert_eq!(interrupted.outcome, Outcome::Cancelled);
        assert!(interrupted.outcome.is_lower_bound());

        let mut acquired = Timer::new(diagnostics, writer_entry!(), Phase::Hold);
        acquired.started_at -= SLOW_WRITER_THRESHOLD;
        let result = WriterHold(acquired)
            .complete(true, std::future::ready(Err::<(), _>("unconfirmed")))
            .await;
        assert_eq!(result, Err("unconfirmed"));
        let unconfirmed = receiver.try_recv().unwrap();
        assert_eq!(unconfirmed.outcome, Outcome::CompletionUnconfirmed);
        assert!(unconfirmed.outcome.is_lower_bound());
        assert!(receiver.try_recv().is_err());
    }

    async fn hold_writer(storage: &Storage) -> LedgerWriteTx {
        crate::ledger::ledger_write!(storage).await.unwrap()
    }

    async fn acquire_contending_writer(storage: &Storage) -> LedgerWriteTx {
        crate::ledger::ledger_write!(storage).await.unwrap()
    }

    async fn verify_backend(mut storage: Storage) {
        let (diagnostics, receiver, mut started) = recorder(8);
        storage.writer_diagnostics = diagnostics;

        let holder = hold_writer(&storage).await;
        started.try_recv().unwrap();
        let release = async {
            let contender_started = started.recv().await.unwrap();
            tokio::time::sleep_until((contender_started + SLOW_WRITER_THRESHOLD).into()).await;
            holder.commit_confirmed().await.unwrap();
        };
        let ((), waiter) = tokio::join!(release, acquire_contending_writer(&storage));
        let first = receiver.try_recv().unwrap();
        let second = receiver.try_recv().unwrap();
        let (held, waited) = if first.phase == Phase::Hold {
            (first, second)
        } else {
            (second, first)
        };
        assert!(held.entry.ends_with("::hold_writer"));
        assert_eq!((held.phase, held.outcome), (Phase::Hold, Outcome::Commit));
        assert!(waited.entry.ends_with("::acquire_contending_writer"));
        assert_eq!(
            (waited.phase, waited.outcome),
            (Phase::Acquire, Outcome::Acquired)
        );
        assert!(held.elapsed_ms >= 1_000 && waited.elapsed_ms >= 1_000);

        tokio::time::sleep(SLOW_WRITER_THRESHOLD).await;
        assert!(
            waiter
                .finish::<()>(Err(crate::LedgerError::Write))
                .await
                .is_err()
        );
        let rolled_back = receiver.try_recv().unwrap();
        assert_eq!(
            (rolled_back.phase, rolled_back.outcome),
            (Phase::Hold, Outcome::Rollback)
        );
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn sqlite_writer_diagnostics_distinguish_wait_and_hold() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("writer.sqlite");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", database.display()))
            .await
            .unwrap();
        verify_backend(storage).await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_writer_diagnostics_distinguish_wait_and_hold() {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        verify_backend(Storage::connect(&url).await.unwrap()).await;
    }

    #[tokio::test]
    async fn sqlite_reader_lease_shares_writer_diagnostics() {
        let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
        let mut storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        storage
            .migrate(crate::MigrationMode::Explicit)
            .await
            .unwrap();
        let (diagnostics, _, mut started) = recorder(1);
        storage.writer_diagnostics = diagnostics;

        let reader = storage.register_ledger_reader().await.unwrap();
        started.try_recv().unwrap();
        reader.retire().await.unwrap();
        started.try_recv().unwrap();
    }
}
