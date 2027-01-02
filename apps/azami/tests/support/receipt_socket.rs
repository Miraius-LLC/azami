use std::{io, path::Path, time::Duration};

use tokio::{
    net::UnixStream,
    time::{Instant, sleep, timeout_at},
};

pub(super) async fn wait_for_listener(path: &Path, deadline: Instant) -> io::Result<()> {
    timeout_at(deadline, async {
        loop {
            match UnixStream::connect(path).await {
                Ok(_) => return Ok(()),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    sleep(Duration::from_millis(10)).await
                }
                Err(error) => return Err(error),
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("receipt listener at {}", path.display()),
        )
    })?
}

#[cfg(feature = "bundled-herdr")]
pub(super) struct FixtureTargets(tokio::task::JoinHandle<()>);

#[cfg(feature = "bundled-herdr")]
impl Drop for FixtureTargets {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(feature = "bundled-herdr")]
pub(super) fn serve_fixture_targets(
    listener: azami_worker::hook_receipts::Listener,
    terminal: &Path,
) -> FixtureTargets {
    serve_adopted_fixture_targets(listener, terminal, &[])
}

/// Report each listed Herdr pane under the terminal address that the Worker adopted.
#[cfg(feature = "bundled-herdr")]
pub(super) fn serve_adopted_fixture_targets(
    listener: azami_worker::hook_receipts::Listener,
    terminal: &Path,
    adopted: &'static [(&'static str, &'static str)],
) -> FixtureTargets {
    use azami_plugin::WorkerHost as _;
    use azami_worker::{hook_receipts::LocalHookReport, target_resolution};

    let host = azami_plugin_herdr::HerdrWorkerProvider::new(terminal.to_owned())
        .host(None)
        .unwrap();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let host = host.with_session_probes(
        |socket, readiness| {
            Box::pin(azami_worker::native_input::codex_loaded_conversation(
                socket, None, readiness,
            ))
        },
        azami_worker::foreground_conversation,
        azami_worker::claude::qualify_adapter_foreground,
    );
    let host = std::sync::Arc::new(host);
    let windows = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::<
        String,
        Option<String>,
    >::new()));
    FixtureTargets(tokio::spawn(async move {
        let mut requests = tokio::task::JoinSet::new();
        while let Ok((report, peer)) = listener.receive_hook(target_resolution::BUDGET).await {
            while requests.try_join_next().is_some() {}
            let LocalHookReport::ResolveTargets(request) = report else {
                continue;
            };
            let host = host.clone();
            let windows = windows.clone();
            requests.spawn(async move {
                let mut targets: Vec<target_resolution::Target> = if request.sources.is_empty() {
                    let Ok(subscription) = host.observe().await else {
                        return;
                    };
                    subscription
                        .initial
                        .panes
                        .into_iter()
                        .map(|pane| {
                            let session = pane.session.map(|session| session.id.0);
                            windows
                                .lock()
                                .unwrap()
                                .insert(pane.target.0.clone(), pane.window_id.clone());
                            target_resolution::Target {
                                source: pane.target.0.clone(),
                                source_session: session.clone(),
                                source_window: pane.window_id.clone(),
                                target: pane.target.0,
                                session,
                                window: pane.window_id,
                                shared_terminal: false,
                            }
                        })
                        .collect()
                } else {
                    let mut targets = Vec::new();
                    let mut failed = false;
                    for source in request.sources {
                        let target = azami_plugin::TargetId(source.clone());
                        let session = match host.member_binding_at(&target, None).await {
                            Ok(Some(session)) => session.0,
                            Ok(None) => continue,
                            Err(_) => {
                                failed = true;
                                break;
                            }
                        };
                        let window = windows.lock().unwrap().get(&source).cloned();
                        let window = match window {
                            Some(window) => window,
                            None => match host.window_id_at(&target).await {
                                Ok(window) => window,
                                Err(_) => return,
                            },
                        };
                        targets.push(target_resolution::Target {
                            source: source.clone(),
                            source_session: Some(session.clone()),
                            source_window: window.clone(),
                            target: source,
                            session: Some(session),
                            window,
                            shared_terminal: false,
                        });
                    }
                    if failed {
                        return;
                    }
                    targets
                };
                for target in &mut targets {
                    if let Some((_, address)) =
                        adopted.iter().find(|(source, _)| *source == target.source)
                    {
                        target.target = (*address).into();
                    }
                }
                target_resolution::reply(peer, targets).await;
            });
        }
    }))
}
