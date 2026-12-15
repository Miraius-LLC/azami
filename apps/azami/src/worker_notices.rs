//! Wire value-free Worker lifecycle events to optional terminal presentation.

use std::{
    cell::{Cell, RefCell},
    future::Future,
    io::{self, IsTerminal as _},
};

use azami_cli::{Language, WorkerDisplay, WorkerDisplayEvent, WorkerNotice, write_worker_notice};
use azami_worker::WorkerLifecycle;
use tokio::{sync::Notify, time::Instant};

mod sink;
use sink::{NoticeSink, TerminalSink};

const STOP_NOTICE_BUDGET: std::time::Duration = std::time::Duration::from_millis(100);

pub(crate) struct WorkerNotices<W = TerminalSink> {
    enabled: bool,
    language: Language,
    start: Instant,
    display: RefCell<WorkerDisplay>,
    output: tokio::sync::Mutex<W>,
    changed: Notify,
    output_changed: Notify,
    pending: Cell<Option<WorkerNotice>>,
    stopping: Cell<bool>,
}

impl WorkerNotices {
    pub(crate) fn new(json: bool, language: Language) -> Self {
        let enabled = azami_cli::worker_notices_enabled(
            json,
            io::stdout().is_terminal(),
            io::stderr().is_terminal(),
        );
        let output = enabled.then(TerminalSink::open).transpose().ok().flatten();
        Self::with_output(output.is_some(), language, output.unwrap_or_default())
    }
}

impl<W: NoticeSink> WorkerNotices<W> {
    fn with_output(enabled: bool, language: Language, output: W) -> Self {
        Self {
            enabled,
            language,
            start: Instant::now(),
            display: RefCell::new(WorkerDisplay::default()),
            output: tokio::sync::Mutex::new(output),
            changed: Notify::new(),
            output_changed: Notify::new(),
            pending: Cell::new(None),
            stopping: Cell::new(false),
        }
    }

    pub(crate) fn observe(&self, event: WorkerLifecycle) {
        if !self.enabled {
            return;
        }
        if matches!(event, WorkerLifecycle::Stopping | WorkerLifecycle::Failed) {
            self.stopping
                .set(matches!(event, WorkerLifecycle::Stopping));
        }
        let failed = matches!(event, WorkerLifecycle::Failed);
        let event = match event {
            WorkerLifecycle::InitialWaiting => WorkerDisplayEvent::Waiting,
            WorkerLifecycle::Connected | WorkerLifecycle::Restored => WorkerDisplayEvent::Connected,
            WorkerLifecycle::Interrupted => WorkerDisplayEvent::Disconnected,
            WorkerLifecycle::Subscribed
            | WorkerLifecycle::SnapshotAccepted
            | WorkerLifecycle::ReceiptRecorded => return,
            WorkerLifecycle::Stopping => WorkerDisplayEvent::Stopping,
            WorkerLifecycle::Failed => WorkerDisplayEvent::Failed,
        };
        let notice = self
            .display
            .borrow_mut()
            .observe(event, self.start.elapsed());
        if notice.is_some() || failed {
            self.pending.set(notice);
            self.output_changed.notify_one();
        }
        self.changed.notify_one();
    }

    /// Transport always polls first. Output is a separate cancellable future;
    /// neither a blocked terminal nor shutdown requires joining a writer thread.
    #[cfg(test)]
    async fn run<T>(&self, work: impl Future<Output = T>) -> T {
        self.run_until_complete(work).await.0
    }

    pub(crate) async fn run_until_complete<T>(
        &self,
        work: impl Future<Output = T>,
    ) -> (T, std::time::Instant) {
        let result = if self.enabled {
            tokio::select! {
                biased;
                result = work => result,
                never = self.recoveries() => match never {},
                never = self.output() => match never {},
            }
        } else {
            work.await
        };
        let completed = std::time::Instant::now();
        let deadline = completed + crate::worker_output::EXIT_BUDGET;
        #[cfg(all(test, unix))]
        crate::worker_output::process_tests::mark_at("transport-cleaned", completed);
        // Only the stopping notice may survive transport completion.
        let pending = self.pending.take();
        if self.stopping.get()
            && let Some(notice) = pending
        {
            let budget = STOP_NOTICE_BUDGET
                .min(deadline.saturating_duration_since(std::time::Instant::now()));
            let _ = tokio::time::timeout(budget, self.write(notice)).await;
        }
        (result, deadline)
    }

    async fn write(&self, notice: WorkerNotice) {
        let mut bytes = Vec::new();
        write_worker_notice(&mut bytes, self.language, notice);
        let _ = self.output.lock().await.write_notice(&bytes).await;
    }

    async fn output(&self) -> std::convert::Infallible {
        loop {
            self.output_changed.notified().await;
            while let Some(notice) = self.pending.get() {
                tokio::select! {
                    biased;
                    () = self.output_changed.notified() => continue,
                    () = self.write(notice) => { self.pending.set(None); }
                }
            }
        }
    }

    async fn recoveries(&self) -> std::convert::Infallible {
        loop {
            let deadline = self.display.borrow().deadline();
            if let Some(deadline) = deadline {
                tokio::select! {
                    biased;
                    () = self.changed.notified() => continue,
                    () = tokio::time::sleep_until(self.start + deadline) => {}
                }
                let notice = self.display.borrow_mut().expire(self.start.elapsed());
                if let Some(notice) = notice {
                    self.pending.set(Some(notice));
                    self.output_changed.notify_one();
                }
            } else {
                self.changed.notified().await;
            }
        }
    }
}

#[cfg(test)]
mod tests;
