use std::{
    env,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use azami_plugin::{
    HostFuture, HostUnavailable, NonSubmissionReason, ObservationSubscription, ProviderSettings,
    Submission, SubmissionOutcome, WorkerHost, WorkerProvider,
};

/// The bundled Worker provider for a configured local Herdr socket.
#[derive(Default)]
pub struct HerdrWorkerProvider {
    socket: Option<Arc<PathBuf>>,
}

impl HerdrWorkerProvider {
    /// Use the socket selected by the Worker for its local Herdr session.
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket: Some(Arc::new(socket)),
        }
    }
}

impl WorkerProvider for HerdrWorkerProvider {
    fn activate(&self, settings: ProviderSettings) -> Result<Box<dyn WorkerHost>, HostUnavailable> {
        let socket = settings
            .socket_path()
            .map(|path| Arc::new(path.to_owned()))
            .or_else(|| self.socket.clone())
            .or_else(|| {
                let explicit = env::var_os("HERDR_SOCKET_PATH");
                let xdg = env::var_os("XDG_CONFIG_HOME");
                let home = env::var_os("HOME");
                herdr_socket_path(
                    explicit.as_deref().map(Path::new),
                    xdg.as_deref().map(Path::new),
                    home.as_deref().map(Path::new),
                )
                .map(Arc::new)
            })
            .ok_or(HostUnavailable)?;
        Ok(Box::new(HerdrWorkerHost { socket }))
    }
}

fn herdr_socket_path(
    explicit: Option<&Path>,
    xdg: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    explicit
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| {
            xdg.filter(|path| path.is_absolute())
                .map(Path::to_path_buf)
                .or_else(|| {
                    home.filter(|path| path.is_absolute())
                        .map(|path| path.join(".config"))
                })
                .map(|base| base.join("herdr/herdr.sock"))
        })
}

struct HerdrWorkerHost {
    socket: Arc<PathBuf>,
}

impl WorkerHost for HerdrWorkerHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        Box::pin(crate::observation::observe(Arc::clone(&self.socket)))
    }

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        // The supported Herdr socket schema provides no atomic expected-session
        // guard. A prior pane lookup or agent.wait cannot substitute for it.
        Box::pin(submit_guarded(None, submission))
    }
}

/// A native operation that enforces the expected binding and deadline at the
/// input boundary. The implementation reports uncertainty after possible input.
trait GuardedInput: Send + Sync {
    fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;
}

async fn submit_guarded(
    guarded: Option<&dyn GuardedInput>,
    request: Submission<'_>,
) -> SubmissionOutcome {
    if Instant::now() >= request.deadline {
        return SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired);
    }
    match guarded {
        Some(host) => host.submit(request).await,
        None => SubmissionOutcome::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    use azami_plugin::{HandoffEvidence, SessionId, TargetId};

    use super::*;

    #[test]
    fn socket_discovery_prefers_the_herdr_environment_and_falls_back_to_config_home() {
        let explicit = Path::new("/runtime/session.sock");
        let xdg = Path::new("/settings");
        let home = Path::new("/home/worker");
        assert_eq!(
            herdr_socket_path(Some(explicit), Some(xdg), Some(home)),
            Some(explicit.into())
        );
        assert_eq!(
            herdr_socket_path(None, Some(xdg), Some(home)),
            Some(xdg.join("herdr/herdr.sock"))
        );
        assert_eq!(
            herdr_socket_path(None, Some(Path::new("relative")), Some(home)),
            Some(home.join(".config/herdr/herdr.sock"))
        );
        assert_eq!(herdr_socket_path(None, None, None), None);
    }

    struct FakeGuard {
        live_session: SessionId,
        calls: AtomicUsize,
        input_actions: AtomicUsize,
        lose_receipt: bool,
    }

    impl GuardedInput for FakeGuard {
        fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::Relaxed);
                if &self.live_session != request.expected_session {
                    return SubmissionOutcome::DefinitiveNonSubmission(
                        NonSubmissionReason::SessionMismatch,
                    );
                }
                self.input_actions.fetch_add(2, Ordering::Relaxed);
                if self.lose_receipt {
                    SubmissionOutcome::Uncertain
                } else {
                    SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                        receipt_id: Some("accepted".into()),
                        observed_at: None,
                    })
                }
            })
        }
    }

    #[tokio::test]
    async fn unsupported_and_expired_submissions_do_not_reach_the_input_boundary() {
        let host = FakeGuard {
            live_session: SessionId("bound".into()),
            calls: AtomicUsize::new(0),
            input_actions: AtomicUsize::new(0),
            lose_receipt: false,
        };
        let target = TargetId("pane".into());
        let request = |deadline| Submission {
            target: &target,
            expected_session: &host.live_session,
            text: "text",
            deadline,
        };

        assert_eq!(
            submit_guarded(None, request(Instant::now() + Duration::from_secs(5))).await,
            SubmissionOutcome::Unavailable
        );
        assert_eq!(
            submit_guarded(Some(&host), request(Instant::now())).await,
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
        );
        assert_eq!(host.calls.load(Ordering::Relaxed), 0);
        assert_eq!(host.input_actions.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn native_guard_rejects_a_replacement_before_input() {
        let host = FakeGuard {
            live_session: SessionId("replacement".into()),
            calls: AtomicUsize::new(0),
            input_actions: AtomicUsize::new(0),
            lose_receipt: false,
        };
        let result = submit_guarded(
            Some(&host),
            Submission {
                target: &TargetId("pane".into()),
                expected_session: &SessionId("original".into()),
                text: "text",
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .await;

        assert_eq!(
            result,
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::SessionMismatch)
        );
        assert_eq!(host.calls.load(Ordering::Relaxed), 1);
        assert_eq!(host.input_actions.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn confirmed_and_uncertain_handoffs_each_attempt_input_once() {
        for lose_receipt in [false, true] {
            let host = FakeGuard {
                live_session: SessionId("bound".into()),
                calls: AtomicUsize::new(0),
                input_actions: AtomicUsize::new(0),
                lose_receipt,
            };
            let result = submit_guarded(
                Some(&host),
                Submission {
                    target: &TargetId("pane".into()),
                    expected_session: &host.live_session,
                    text: "text",
                    deadline: Instant::now() + Duration::from_secs(5),
                },
            )
            .await;

            if lose_receipt {
                assert_eq!(result, SubmissionOutcome::Uncertain);
            } else {
                assert!(matches!(result, SubmissionOutcome::ConfirmedHandoff(_)));
            }
            assert_eq!(host.calls.load(Ordering::Relaxed), 1);
            assert_eq!(host.input_actions.load(Ordering::Relaxed), 2);
        }
    }

    #[tokio::test]
    #[ignore = "manual latency reference with an in-process fake guard"]
    async fn measure_provider_guarded_submission() {
        let host = FakeGuard {
            live_session: SessionId("bound".into()),
            calls: AtomicUsize::new(0),
            input_actions: AtomicUsize::new(0),
            lose_receipt: false,
        };
        let target = TargetId("pane".into());
        let mut samples = Vec::with_capacity(200);
        for iteration in 0..220 {
            let request = Submission {
                target: &target,
                expected_session: &host.live_session,
                text: "text",
                deadline: Instant::now() + Duration::from_secs(5),
            };
            let started = Instant::now();
            let result = submit_guarded(Some(std::hint::black_box(&host)), request).await;
            let elapsed = started.elapsed();
            assert!(matches!(result, SubmissionOutcome::ConfirmedHandoff(_)));
            if iteration >= 20 {
                samples.push(elapsed.as_nanos());
            }
        }
        assert_eq!(host.calls.load(Ordering::Relaxed), 220);
        assert_eq!(host.input_actions.load(Ordering::Relaxed), 440);
        crate::report_latency("provider fake guarded submission", samples);
    }
}
