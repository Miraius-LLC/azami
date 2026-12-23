// Test-only fixture. Append to plugins/herdr/src/observation.rs in a disposable checkout.
#[cfg(test)]
#[tokio::test]
async fn measure_claude_start_gap() {
    use std::{io::Write as _, sync::atomic::{AtomicBool, Ordering}};

    struct Signal {
        socket: Arc<PathBuf>,
        pane: TargetId,
        expected: String,
        enabled: AtomicBool,
    }

    impl PaneQualifier for Signal {
        fn reconcile<'a>(
            &'a mut self,
            _panes: &'a mut BTreeMap<String, PaneObservation>,
            _previous: &'a BTreeMap<String, PaneObservation>,
            _deadline: std::time::Instant,
        ) -> HostFuture<'a, BTreeMap<String, PaneQualification>> {
            Box::pin(std::future::ready(BTreeMap::new()))
        }

        fn changed(&self) -> HostFuture<'_, ()> {
            Box::pin(async {
                if self.enabled.swap(false, Ordering::Relaxed) {
                    // Confirm the early read missed before letting the reporter proceed.
                    let mut wire = Wire::connect(&self.socket).await.unwrap();
                    wire.request("before", "pane.get", json!({"pane_id": self.pane.0})).await.unwrap();
                    let pane = wire.response("before", "pane_info").await.unwrap();
                    assert!(pane["pane"].get("agent_session").is_none_or(Value::is_null));
                    println!("GAP_CHECKING");
                    std::io::stdout().flush().unwrap();
                    if wait_for_session(&self.socket, &self.pane, "claude", &self.expected).await {
                        return;
                    }
                }
                std::future::pending().await
            })
        }
    }

    let Some(socket) = std::env::var_os("AZAMI_HERDR_GAP_SOCKET") else {
        return;
    };
    let socket = Arc::new(PathBuf::from(socket));
    let target = TargetId(std::env::var("AZAMI_HERDR_GAP_PANE").unwrap());
    let expected = std::env::var("AZAMI_HERDR_GAP_EXPECTED").unwrap();
    let signal = Signal {
        socket: Arc::clone(&socket),
        pane: target.clone(),
        expected: expected.clone(),
        enabled: AtomicBool::new(std::env::var("AZAMI_HERDR_GAP_COHORT").unwrap() != "quiet"),
    };
    let mut observation = observe_qualified(socket, (Some(Box::new(signal)), None)).await.unwrap();
    assert!(observation.initial.panes.iter().any(|pane| pane.target == target && pane.session.is_none()));
    println!("GAP_READY");
    std::io::stdout().flush().unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if let ObservationChange::PaneUpdated(pane) = observation.updates.next().await.unwrap()
                && pane.target == target
                && pane.session.is_some_and(|reported| {
                    serde_json::from_str::<[String; 3]>(&reported.id.0)
                        .is_ok_and(|[_, agent, session]| agent == "claude" && session == expected)
                })
            {
                println!("GAP_OBSERVED");
                std::io::stdout().flush().unwrap();
                return;
            }
        }
    }).await.unwrap();
}
