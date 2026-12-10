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
        Box::pin(async move {
            if Instant::now() >= submission.deadline {
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
            } else {
                SubmissionOutcome::Unavailable
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{num::NonZeroU64, time::Duration};

    use azami_plugin::{SessionId, TargetId};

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

    #[tokio::test]
    async fn host_reports_unavailable_and_preserves_deadline_expiry() {
        let host = HerdrWorkerProvider::new(PathBuf::from("unused.sock"))
            .activate(ProviderSettings::new(NonZeroU64::new(5_000).unwrap()))
            .unwrap();
        let target = TargetId("pane".into());
        let session = SessionId("bound".into());
        let request = |deadline| Submission {
            target: &target,
            expected_session: &session,
            text: "text",
            deadline,
        };

        assert_eq!(
            host.submit(request(Instant::now() + Duration::from_secs(5)))
                .await,
            SubmissionOutcome::Unavailable
        );
        assert_eq!(
            host.submit(request(Instant::now())).await,
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
        );
    }
}
