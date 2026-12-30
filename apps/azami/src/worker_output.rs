//! Bounded output for one operational Worker invocation.

use std::{
    collections::VecDeque,
    future::Future,
    io::{self, Write as _},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use azami_cli::{Failure, Language, SuccessReport, write_json};
use azami_worker::diagnostics::Priority;
use tracing_subscriber::{Layer as _, layer::SubscriberExt as _};

pub(crate) const EXIT_BUDGET: Duration = Duration::from_millis(500);
#[cfg(windows)]
pub(super) const OWNED_RESULT_DIAGNOSTIC: &str = "azami::owned_result";

const MAX_RECORDS: usize = 128;
const MAX_BYTES: usize = 128 * 1024;
const FINAL_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stream {
    Stderr,
    Stdout,
}

struct Record {
    priority: Priority,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Queue {
    records: VecDeque<Record>,
    bytes: usize,
    omitted: [u64; 2],
    final_record: Option<(Stream, Vec<u8>)>,
    closed: bool,
    stderr_failed: bool,
}

impl Queue {
    fn omit(&mut self, priority: Priority) {
        let count = &mut self.omitted[usize::from(priority != Priority::Routine)];
        *count = count.saturating_add(1);
    }

    fn push(&mut self, record: Record) {
        let size = record.bytes.len();
        if self.closed || self.stderr_failed {
            return;
        }
        if size > MAX_BYTES {
            self.omit(record.priority);
            return;
        }
        let protected = self
            .records
            .iter()
            .find(|item| item.priority == Priority::Cause);
        if protected.is_some_and(|item| item.bytes.len() + size > MAX_BYTES) {
            self.omit(record.priority);
            return;
        }
        while self.records.len() >= MAX_RECORDS || self.bytes + size > MAX_BYTES {
            let victim = if record.priority == Priority::Routine {
                None
            } else {
                let protected = self
                    .records
                    .iter()
                    .position(|item| item.priority == Priority::Cause);
                self.records
                    .iter()
                    .position(|item| item.priority == Priority::Routine)
                    .or_else(|| {
                        self.records
                            .iter()
                            .enumerate()
                            .find(|(index, _)| Some(*index) != protected)
                            .map(|(index, _)| index)
                    })
            };
            let Some(victim) = victim else {
                self.omit(record.priority);
                return;
            };
            let removed = self.records.remove(victim).expect("queue victim exists");
            self.bytes -= removed.bytes.len();
            self.omit(removed.priority);
        }
        self.bytes += size;
        self.records.push_back(record);
    }

    fn pop(&mut self) -> Option<(Stream, Vec<u8>)> {
        if let Some(record) = self.records.pop_front() {
            self.bytes -= record.bytes.len();
            Some((Stream::Stderr, record.bytes))
        } else {
            self.final_record.take()
        }
    }

    fn stderr_failed(&mut self) {
        self.stderr_failed = true;
        self.records.clear();
        self.bytes = 0;
        self.omitted = [0; 2];
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

#[derive(Default)]
pub(crate) struct WorkerOutput {
    #[cfg(windows)]
    pub(crate) service_log: Option<std::fs::File>,
    writer: Option<Writer>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) writer_finished: bool,
}

struct Writer {
    shared: Arc<Shared>,
    done: mpsc::Receiver<()>,
}

struct WarningWriter<F>(Arc<F>);

impl<F: Fn(Priority, String)> io::Write for WarningWriter<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let line = String::from_utf8_lossy(bytes);
        (self.0)(Priority::Cause, line.trim_end_matches('\n').into());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl WorkerOutput {
    pub(crate) async fn run<T>(
        &mut self,
        notices: &crate::worker_notices::WorkerNotices,
        work: impl Future<Output = T>,
    ) -> T {
        let sink = Arc::new(self.start());
        let warnings = Arc::clone(&sink);
        let layer = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(move || WarningWriter(Arc::clone(&warnings)))
            .with_filter(tracing_subscriber::filter::filter_fn(|meta| {
                let accepted_target =
                    meta.target() == crate::composition::TERMINAL_OBSERVATION_DIAGNOSTIC;
                #[cfg(windows)]
                let accepted_target = accepted_target || meta.target() == OWNED_RESULT_DIAGNOSTIC;
                accepted_target && *meta.level() <= tracing::Level::WARN
            }));
        let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer));
        let emit = move |priority, line| sink(priority, line);
        let (result, deadline) = notices
            .run_until_complete(azami_worker::diagnostics::with_sink(emit, work))
            .await;
        self.deadline = Some(deadline);
        result
    }

    pub(crate) fn start(&mut self) -> impl Fn(Priority, String) + Send + Sync + 'static {
        #[cfg(all(test, unix))]
        process_tests::hold_stderr_if_requested();
        #[cfg(windows)]
        let mut service_log = self.service_log.take();
        self.start_with(move |stream, bytes| {
            #[cfg(windows)]
            if let Some(file) = &mut service_log {
                file.write_all(bytes)?;
                // Publish readiness to log readers while the Worker keeps the
                // append handle open. Windows defers file-change notifications
                // until a flush or close.
                if bytes.starts_with(br#"{"event":"worker_connected","#) {
                    file.sync_data()?;
                }
                return Ok(());
            }
            #[cfg(all(test, unix))]
            process_tests::mark_writer_started();
            #[cfg(all(test, target_os = "macos"))]
            process_tests::delay_managed_writer_if_requested();
            let result = match stream {
                Stream::Stderr => io::stderr().lock().write_all(bytes),
                Stream::Stdout => io::stdout().lock().write_all(bytes),
            };
            #[cfg(all(test, unix))]
            process_tests::mark("after-write");
            result
        })
    }

    fn start_with(
        &mut self,
        write: impl FnMut(Stream, &[u8]) -> io::Result<()> + Send + 'static,
    ) -> impl Fn(Priority, String) + Send + Sync + 'static {
        let shared = Arc::new(Shared::default());
        let writer = shared.clone();
        let (completed, done) = mpsc::channel();
        if thread::Builder::new()
            .name("worker-output".into())
            .spawn(move || {
                drain(&writer, write);
                let _ = completed.send(());
            })
            .is_ok()
        {
            self.writer = Some(Writer {
                shared: shared.clone(),
                done,
            });
        } else {
            shared
                .queue
                .lock()
                .expect("diagnostic queue")
                .stderr_failed();
        }
        move |priority, mut line| {
            line.push('\n');
            shared.queue.lock().expect("diagnostic queue").push(Record {
                priority,
                bytes: line.into_bytes(),
            });
            shared.ready.notify_one();
        }
    }

    pub(crate) fn finish(
        &mut self,
        result: Result<(), Failure>,
        json: bool,
        language: Language,
    ) -> u8 {
        let deadline = self.deadline.expect("operational transport completed");
        let (code, record) = final_report(result, json, language);
        self.writer_finished = self.writer.take().is_none_or(|writer| {
            {
                let mut queue = writer.shared.queue.lock().expect("diagnostic queue");
                queue.closed = true;
                queue.final_record = record;
            }
            writer.shared.ready.notify_one();
            #[cfg(all(test, unix))]
            process_tests::wait_for_writer_if_requested();
            let wait_started = Instant::now();
            let remaining = deadline.saturating_duration_since(wait_started);
            #[cfg(all(test, unix))]
            {
                process_tests::mark_at("writer-wait-started", wait_started);
                process_tests::mark_at("writer-wait-until", wait_started + remaining);
            }
            let finished = !matches!(
                writer.done.recv_timeout(remaining),
                Err(mpsc::RecvTimeoutError::Timeout)
            );
            #[cfg(all(test, unix))]
            if !finished {
                process_tests::mark("writer-wait-expired");
            }
            finished
        });
        code
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.shared.queue.lock().expect("diagnostic queue").closed = true;
        self.shared.ready.notify_one();
    }
}

fn drain(shared: &Shared, mut write: impl FnMut(Stream, &[u8]) -> io::Result<()>) {
    loop {
        let (omitted, record) = {
            let queue = shared.queue.lock().expect("diagnostic queue");
            let mut queue = shared
                .ready
                .wait_while(queue, |queue| {
                    !queue.closed && queue.records.is_empty() && queue.omitted == [0; 2]
                })
                .expect("diagnostic queue");
            if queue.closed
                && queue.records.is_empty()
                && queue.omitted == [0; 2]
                && queue.final_record.is_none()
            {
                return;
            }
            let record = queue
                .pop()
                .filter(|(stream, _)| *stream != Stream::Stderr || !queue.stderr_failed);
            (std::mem::take(&mut queue.omitted), record)
        };
        let [routine, priority] = omitted;
        let outcome = if routine != 0 || priority != 0 {
            let total = routine.saturating_add(priority);
            let marker = format!(
                "{{\"event\":\"worker_diagnostics_omitted\",\"count\":{total},\"routine_count\":{routine},\"priority_count\":{priority}}}\n"
            );
            write(Stream::Stderr, marker.as_bytes())
        } else {
            Ok(())
        };
        if outcome.is_err()
            || record.as_ref().is_some_and(|(stream, bytes)| {
                *stream == Stream::Stderr && write(Stream::Stderr, bytes).is_err()
            })
        {
            shared
                .queue
                .lock()
                .expect("diagnostic queue")
                .stderr_failed();
        }
        if let Some((Stream::Stdout, bytes)) = record {
            let _ = write(Stream::Stdout, &bytes);
        }
    }
}

fn final_report(
    result: Result<(), Failure>,
    json: bool,
    language: Language,
) -> (u8, Option<(Stream, Vec<u8>)>) {
    let mut bytes = Vec::new();
    let Err(failure) = result else {
        if json {
            let _ = write_json(&mut bytes, &SuccessReport { result: () });
            return (0, Some((Stream::Stdout, bytes)));
        }
        return (0, None);
    };
    let report = if json {
        failure.report()
    } else {
        failure.terminal_report(language)
    };
    if json {
        let _ = write_json(&mut bytes, &report);
    } else {
        let _ = writeln!(bytes, "{report}");
    }
    if bytes.len() > FINAL_BYTES {
        bytes.clear();
        let message = "Worker failure details omitted";
        if json {
            let _ = write_json(
                &mut bytes,
                &serde_json::json!({
                    "code": report.code, "message": message, "exit_code": report.exit_code,
                    "retry_safe": report.retry_safe, "next_commands": []
                }),
            );
        } else {
            let _ = writeln!(bytes, "{}: {message}", report.code);
        }
    }
    (report.exit_code, Some((Stream::Stderr, bytes)))
}

#[cfg(all(test, unix))]
pub(crate) mod process_tests;
#[cfg(test)]
mod tests;
