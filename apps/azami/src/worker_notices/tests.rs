use super::*;
use WorkerLifecycle::*;
use std::{
    io::{self, Write},
    time::Duration,
};

async fn advance(ms: u64) {
    tokio::time::advance(Duration::from_millis(ms)).await;
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
}

fn lines(notices: &WorkerNotices<Vec<u8>>) -> Vec<String> {
    String::from_utf8(notices.output.try_lock().unwrap().clone())
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[tokio::test(start_paused = true)]
async fn three_cycles_render_the_design_example_in_both_languages_without_delaying_work() {
    for (language, expected) in [
        (
            Language::English,
            [
                "Worker connected and running. Keep this terminal open. Press Ctrl+C to stop.",
                "Worker connection interrupted. Waiting for a stable connection.",
                "Worker connection restored and running.",
            ],
        ),
        (
            Language::Japanese,
            [
                "Worker が接続し、稼働しています。この端末を開いたままにしてください。停止するには Ctrl+C を押してください。",
                "Worker の接続が途切れました。安定した接続を待っています。",
                "Worker の接続が復旧しました。稼働中です。",
            ],
        ),
    ] {
        let notices = WorkerNotices::with_output(true, language, Vec::new());
        notices
            .run(async {
                notices.observe(Connected);
                advance(0).await;
                for _ in 0..3 {
                    advance(200).await;
                    notices.observe(Interrupted);
                    advance(200).await;
                    notices.observe(Restored);
                }
                advance(1999).await;
                assert_eq!(lines(&notices).len(), 2);
                advance(1).await;
                assert_eq!(lines(&notices), expected);
                advance(5000).await;
                assert_eq!(lines(&notices), expected);
            })
            .await;
    }
}

#[tokio::test(start_paused = true)]
async fn flapping_stays_bounded_and_latest_disconnected_state_never_recovers() {
    let notices = WorkerNotices::with_output(true, Language::English, Vec::new());
    notices
        .run(async {
            notices.observe(Connected);
            advance(0).await;
            for _ in 0..100 {
                notices.observe(Interrupted);
                notices.observe(Restored);
                advance(1999).await;
                assert_eq!(lines(&notices).len(), 2);
            }
            notices.observe(Interrupted);
            advance(10_000).await;
            assert_eq!(lines(&notices).len(), 2);
            notices.observe(Restored);
            advance(2000).await;
            assert_eq!(lines(&notices).len(), 3);
            notices.observe(Interrupted);
            advance(0).await;
            assert_eq!(lines(&notices).len(), 4);
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn observed_loss_shutdown_or_failure_wins_exactly_at_recovery_expiry() {
    for event in [Interrupted, Stopping, Failed] {
        let notices = WorkerNotices::with_output(true, Language::English, Vec::new());
        notices
            .run(async {
                notices.observe(Connected);
                advance(0).await;
                notices.observe(Interrupted);
                notices.observe(Restored);
                // This transport wake and the presentation deadline are both ready.
                tokio::time::sleep(Duration::from_secs(2)).await;
                notices.observe(event);
                advance(10_000).await;
                let output = lines(&notices);
                assert!(!output.iter().any(|line| line.contains("restored")));
                assert_eq!(output.len(), if event == Stopping { 3 } else { 2 });
                if event != Interrupted {
                    notices.observe(Restored);
                    notices.observe(Connected);
                    advance(0).await;
                    advance(3000).await;
                    assert_eq!(lines(&notices), output);
                }
            })
            .await;
    }
}

#[tokio::test(start_paused = true)]
async fn initial_wait_guidance_is_once_and_shutdown_drain_never_says_stopped() {
    let notices = WorkerNotices::with_output(true, Language::English, Vec::new());
    let result = notices
        .run(async {
            notices.observe(InitialWaiting);
            notices.observe(InitialWaiting);
            advance(60_000).await;
            notices.observe(Connected);
            advance(0).await;
            assert_eq!(lines(&notices).len(), 2);
            notices.observe(Interrupted);
            notices.observe(Restored);
            notices.observe(Stopping);
            advance(0).await;
            advance(60_000).await; // A failed drain still has no completion notice.
            notices.observe(Failed);
            Err::<(), _>(azami_client::ClientError::OutcomeUnknown)
        })
        .await;
    assert_eq!(result, Err(azami_client::ClientError::OutcomeUnknown));
    let output = lines(&notices).join("\n");
    assert_eq!(output.matches("Keep this terminal open").count(), 1);
    assert_eq!(output.matches("Stopping Worker...").count(), 1);
    assert!(!output.contains("restored") && !output.contains("stopped"));
}

struct Broken;
impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

#[tokio::test(start_paused = true)]
async fn optional_write_failure_and_disabled_output_preserve_work_result() {
    let broken = WorkerNotices::with_output(true, Language::English, Broken);
    assert_eq!(
        broken
            .run(async {
                broken.observe(Connected);
                broken.observe(Interrupted);
                broken.observe(Restored);
                advance(2000).await;
                broken.observe(Stopping);
                7
            })
            .await,
        7
    );
    for json in [true, false] {
        for stdout in [true, false] {
            for stderr in [true, false] {
                let enabled = azami_cli::worker_notices_enabled(json, stdout, stderr);
                assert_eq!(enabled, !json && stdout && stderr);
                if enabled {
                    continue;
                }
                let notices = WorkerNotices::with_output(enabled, Language::English, Vec::new());
                assert_eq!(
                    notices
                        .run(async {
                            notices.observe(Connected);
                            advance(0).await;
                            notices.observe(Stopping);
                            advance(0).await;
                            9
                        })
                        .await,
                    9
                );
                assert!(lines(&notices).is_empty());
            }
        }
    }
}

struct StalledWriter {
    entered: std::sync::mpsc::Sender<()>,
}

#[test]
fn stalled_notice_writer_does_not_hold_transport_or_shutdown() {
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let notices = WorkerNotices::with_output(
                    true,
                    Language::English,
                    StalledWriter {
                        entered: entered_tx,
                    },
                );
                let (_, deadline) = notices
                    .run_until_complete(async {
                        notices.observe(Connected);
                        tokio::task::yield_now().await;
                        notices.observe(Interrupted);
                        notices.observe(Restored);
                        notices.observe(Stopping);
                    })
                    .await;
                assert!(
                    deadline.saturating_duration_since(std::time::Instant::now())
                        <= crate::worker_output::EXIT_BUDGET - STOP_NOTICE_BUDGET,
                    "the stopping notice must consume the shared deadline",
                );
                done_tx.send(()).unwrap();
            });
    });
    entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let completed = done_rx.recv_timeout(Duration::from_millis(500)).is_ok();
    assert!(
        completed,
        "stalled presentation prevented transport/shutdown completion"
    );
    thread.join().unwrap();
}

impl NoticeSink for StalledWriter {
    async fn write_notice(&mut self, _: &[u8]) -> io::Result<()> {
        let _ = self.entered.send(());
        std::future::pending().await
    }
}
impl NoticeSink for Broken {
    async fn write_notice(&mut self, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

struct ControlledSink {
    blocked: std::sync::Arc<std::sync::atomic::AtomicBool>,
    changed: std::sync::Arc<Notify>,
    bytes: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}
impl NoticeSink for ControlledSink {
    async fn write_notice(&mut self, bytes: &[u8]) -> io::Result<()> {
        while self.blocked.load(std::sync::atomic::Ordering::SeqCst) {
            self.changed.notified().await;
        }
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn blocked_recovery_is_replaced_by_latest_loss_and_never_replayed_after_stop() {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };
    let blocked = Arc::new(AtomicBool::new(false));
    let changed = Arc::new(Notify::new());
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let notices = WorkerNotices::with_output(
        true,
        Language::English,
        ControlledSink {
            blocked: blocked.clone(),
            changed: changed.clone(),
            bytes: bytes.clone(),
        },
    );
    notices
        .run(async {
            notices.observe(Connected);
            advance(0).await;
            notices.observe(Interrupted);
            advance(0).await;
            blocked.store(true, Ordering::SeqCst);
            notices.observe(Restored);
            advance(2000).await;
            // The recovery write is pending. Work keeps polling across eight lanes,
            // heartbeat ticks, reconnects, and the shutdown request.
            let mut deliveries = [0; 8];
            for _ in 0..3 {
                for lane in &mut deliveries {
                    *lane += 1;
                    tokio::task::yield_now().await;
                }
                advance(100).await;
            }
            assert_eq!(deliveries, [3; 8]);
            notices.observe(Interrupted);
            blocked.store(false, Ordering::SeqCst);
            changed.notify_one();
            advance(0).await;
            assert!(!String::from_utf8_lossy(&bytes.lock().unwrap()).contains("restored"));
            blocked.store(true, Ordering::SeqCst);
            notices.observe(Restored);
            advance(2000).await;
            notices.observe(Stopping);
        })
        .await;
    let snapshot = bytes.lock().unwrap().clone();
    blocked.store(false, Ordering::SeqCst);
    changed.notify_one();
    advance(10_000).await;
    assert_eq!(*bytes.lock().unwrap(), snapshot);
    assert!(!String::from_utf8_lossy(&snapshot).contains("restored"));
}
