//! A per-operation sink for Worker diagnostics.

use std::{fmt, future::Future, sync::Arc};

/// Queue retention class for an operational diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Routine,
    Important,
    Cause,
}

type Sink = Arc<dyn Fn(Priority, String) + Send + Sync>;

tokio::task_local! {
    static SINK: Sink;
}

/// Run Worker operations with a caller-owned diagnostic sink.
/// The sink runs inline and must not wait for output or queue capacity.
pub async fn with_sink<T>(
    sink: impl Fn(Priority, String) + Send + Sync + 'static,
    work: impl Future<Output = T>,
) -> T {
    SINK.scope(Arc::new(sink), work).await
}

/// Capture the current diagnostic sink for work that will run in another task.
pub fn inherit_sink<T>(work: impl Future<Output = T>) -> impl Future<Output = T> {
    let sink = SINK.try_with(Arc::clone).ok();
    async move {
        match sink {
            Some(sink) => SINK.scope(sink, work).await,
            None => work.await,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn spawned_receipt_work_keeps_the_worker_sink() {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        with_sink(
            move |priority, message| sender.send((priority, message)).unwrap(),
            async {
                tokio::spawn(inherit_sink(async {
                    emit(Priority::Cause, format_args!("receipt storage unavailable"));
                }))
                .await
                .unwrap();
            },
        )
        .await;
        assert_eq!(
            receiver.try_recv().unwrap(),
            (Priority::Cause, "receipt storage unavailable".to_owned())
        );
    }
}
