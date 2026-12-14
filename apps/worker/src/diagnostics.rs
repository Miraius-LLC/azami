//! A per-operation sink for Worker diagnostics.

use std::{fmt, future::Future};

/// Queue retention class for an operational diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Routine,
    Important,
    Cause,
}

type Sink = Box<dyn Fn(Priority, String) + Send + Sync>;

tokio::task_local! {
    static SINK: Sink;
}

/// Run Worker operations with a caller-owned diagnostic sink.
/// The sink runs inline and must not wait for output or queue capacity.
pub async fn with_sink<T>(
    sink: impl Fn(Priority, String) + Send + Sync + 'static,
    work: impl Future<Output = T>,
) -> T {
    SINK.scope(Box::new(sink), work).await
}

/// Emit one complete operational diagnostic, without its trailing newline.
/// Standalone library callers without a sink retain stderr diagnostics.
pub fn emit(priority: Priority, message: fmt::Arguments<'_>) {
    if SINK
        .try_with(|sink| sink(priority, message.to_string()))
        .is_err()
    {
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr().lock(), "{message}");
    }
}
