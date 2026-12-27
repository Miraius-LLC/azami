use super::*;
use azami_client::{ContinuationBinding, WorkerObservationOutcome};
use azami_plugin::{ObservationChange, PaneObservation, WorkerHost as _};
use azami_worker::claude::{ClaudeHost, ConversationBinding};
use serde_json::{Value, json};

type Windows = Vec<(&'static str, Option<FixtureClaudeProcess>)>;

fn fake_herdr(
    path: &Path,
    windows: tokio::sync::watch::Receiver<Windows>,
    blocked: Arc<tokio::sync::Notify>,
) -> tokio::task::JoinHandle<()> {
    let listener = UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        let mut peers = tokio::task::JoinSet::new();
        while let Ok((stream, _)) = listener.accept().await {
            while peers.try_join_next().is_some() {}
            let mut windows = windows.clone();
            let blocked = blocked.clone();
            peers.spawn(async move {
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let request: Value = serde_json::from_str(&line).unwrap();
                let method = request["method"].as_str().unwrap();
                let result = match method {
                    "events.subscribe" => {
                        windows.borrow_and_update();
                        json!({"type":"subscription_started"})
                    }
                    "session.snapshot" => {
                        let panes: Vec<_> = windows.borrow().iter().map(|(pane, _)| json!({
                            "pane_id":pane, "terminal_id":pane,
                            "agent_session":{"source":"herdr:claude","agent":"claude","kind":"id","value":MANAGED_REVIEW_SESSION},
                        })).collect();
                        json!({"type":"session_snapshot","snapshot":{"panes":panes}})
                    }
                    "pane.process_info" => {
                        let pane = request["params"]["pane_id"].as_str().unwrap();
                        if pane == "C" {
                            blocked.notify_one();
                            line.clear();
                            let _ = stream.read_line(&mut line).await;
                            return;
                        }
                        let process = windows.borrow().iter()
                            .find(|(name, _)| *name == pane).and_then(|(_, process)| process.clone());
                        let processes: Vec<_> = process.into_iter()
                            .map(|process| json!({"pid":process.pid,"name":process.name})).collect();
                        json!({"type":"pane_process_info","process_info":{
                            "pane_id":pane,"foreground_processes":processes
                        }})
                    }
                    _ => panic!("unexpected Herdr request: {request}"),
                };
                let reply = json!({"id":request["id"],"result":result});
                if stream.get_mut().write_all(format!("{reply}\n").as_bytes()).await.is_err() {
                    return;
                }
                while method == "events.subscribe" && windows.changed().await.is_ok() {
                    if stream.get_mut().write_all(b"{\"event\":\"pane_updated\",\"data\":{}}\n").await.is_err() {
                        return;
                    }
                }
            });
        }
    })
}

fn on_wire(pane: &PaneObservation) -> ObservedPane {
    ObservedPane {
        pane_id: pane.target.0.clone(),
        window_id: pane.window_id.clone(),
        session: pane
            .session
            .as_ref()
            .map(|session| ObservedSession {
                agent_runtime_id: session.agent_label.clone(),
                session_id: session.id.0.clone(),
                window_rebind_verified: session.window_rebind_verified,
                ended_predecessor: session
                    .ended_predecessor
                    .as_deref()
                    .map(|old| ContinuationBinding {
                        pane_id: old.pane_id.clone(),
                        session_id: old.session_id.clone(),
                        window_id: old.window_id.clone(),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn claude_seat_waits_for_the_unqualified_duplicate_window_to_close() {
    verify_claude_follow(None).await;
}

#[tokio::test]
#[ignore = "requires the previous Server executable"]
async fn previous_server_ignores_the_destination_alias() {
    let previous = std::env::var_os("AZAMI_E2E_PREVIOUS_SERVER").expect("previous Server path");
    verify_claude_follow(Some(Path::new(&previous))).await;
}

async fn verify_claude_follow(previous: Option<&Path>) {
    let mut fixture = Fixture::start(Path::new(CURRENT), false).await;
    if let Some(previous) = previous {
        fixture.restart(previous).await;
    }
    let peer_bin = fixture.directory.path().join("peer-bin");
    std::fs::create_dir(&peer_bin).unwrap();
    let executable = peer_bin.join("claude");
    let current = std::env::current_exe().unwrap();
    if std::fs::hard_link(&current, &executable).is_err() {
        std::fs::copy(current, &executable).unwrap();
    }
    let mut old =
        managed_fixture_peer_at(&fixture, MANAGED_REVIEW_SESSION, None, &executable).await;
    let (windows, view) = tokio::sync::watch::channel(vec![("A", Some(old.observation()))]);
    let blocked = Arc::new(tokio::sync::Notify::new());
    let herdr = fake_herdr(&fixture.socket, view, blocked.clone());
    let terminal = azami_plugin_herdr::HerdrWorkerProvider::new(fixture.socket.clone())
        .host(None)
        .unwrap()
        .with_session_probes(
            |_, _| Box::pin(std::future::ready(None)),
            // The native qualifier still checks the peer and registration. The
            // fixture processes have no PTY for the separate OS foreground check.
            |_, owner, _| owner.map(|owner| owner.session_id.clone()),
            azami_worker::claude::qualify_adapter_foreground,
        );
    let host = ClaudeHost::with_terminal(
        Arc::new(terminal),
        ConversationBinding {
            encode: azami_plugin_herdr::claude_binding,
            decode: azami_plugin_herdr::parse_claude_binding,
        },
    );
    let mut subscription = host.observe().await.unwrap();
    let a = subscription
        .initial
        .panes
        .iter()
        .find(|pane| pane.target.0 == "A")
        .unwrap_or_else(|| panic!("expected source A in {:?}", subscription.initial.panes));
    let a = on_wire(a);
    assert!(
        a.session.is_set(),
        "A must pass the production Claude qualifier"
    );

    let enrolled = register_worker(&fixture).await;
    let connection = fixture_worker_client(&fixture)
        .with_delivery_offers()
        .with_direct_delivery()
        .connect_input_worker(
            WorkerHandshake {
                heartbeat_interval_ms: 500,
                ..Default::default()
            },
            true,
        )
        .await
        .unwrap();
    let publish = async |sequence, panes| {
        assert_eq!(
            connection
                .report_observations(
                    sequence,
                    WorkerObservationReport::Snapshot(Box::new(ObservationSnapshot {
                        panes,
                        ..Default::default()
                    }))
                )
                .await
                .unwrap(),
            WorkerObservationOutcome::Accepted
        );
    };
    publish(1, vec![a.clone()]).await;
    let team = fixture_operator::seed_retained_team(
        &fixture.database_url,
        StartRunRequest {
            team_name: "claude-follow".into(),
            command_id: "claude-duplicate-follow".into(),
            formation_toml:
                "version = 1\nid = 'claude-follow'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                    .into(),
            initial_seats: vec![SeatAdd {
                role_id: "lead".into(),
                member_id: "lead".into(),
                target: SeatTarget {
                    node_id: enrolled.node_id.clone(),
                    pane_id: "A".into(),
                    session_id: a.session.session_id.clone(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .await;
    let storage = azami_storage::Storage::connect(&fixture.database_url)
        .await
        .unwrap();
    storage
        .remember_direct_window(
            &enrolled.node_id,
            "A",
            &a.session.session_id,
            a.window_id.as_deref().unwrap(),
        )
        .await
        .unwrap();
    let placement = async || {
        storage.direct_seats_for_team(&team).await.unwrap()["lead"]
            .1
            .clone()
    };
    assert_eq!(placement().await, "A");

    let mut successor =
        managed_fixture_peer_at(&fixture, MANAGED_REVIEW_SESSION, None, &executable).await;
    windows.send(vec![("B", None)]).unwrap();
    let mut observations = std::collections::BTreeMap::from([("A".into(), a)]);
    let mut updates = async |removed: &str, size, successor_verified| {
        timeout(Duration::from_secs(8), async {
            while observations.contains_key(removed)
                || observations.len() != size
                || observations["B"].session.window_rebind_verified != successor_verified
                || (removed == "C" && !observations["B"].session.ended_predecessor.is_set())
            {
                match subscription.updates.next().await.unwrap() {
                    ObservationChange::PaneUpdated(pane)
                        if matches!(pane.target.0.as_str(), "A" | "B" | "C") =>
                    {
                        observations.insert(pane.target.0.clone(), on_wire(&pane));
                    }
                    ObservationChange::PaneRemoved(pane) => {
                        observations.remove(&pane.0);
                    }
                    _ => {}
                }
            }
            observations.values().cloned().collect::<Vec<_>>()
        })
        .await
        .unwrap()
    };
    let missing = updates("A", 1, false).await;
    assert!(!missing[0].session.is_set());
    publish(2, missing).await;
    assert_eq!(placement().await, "A", "B's first foreground read is empty");

    windows
        .send(vec![("B", Some(successor.observation()))])
        .unwrap();
    let first = updates("A", 1, true).await;
    assert!(!first[0].session.ended_predecessor.is_set());
    publish(3, first).await;
    assert_eq!(placement().await, "A", "A's foreground has not ended");

    old.process.kill().await.unwrap();
    // C reports the same session, but its foreground request gets no response.
    let mut duplicate =
        managed_fixture_peer_at(&fixture, MANAGED_REVIEW_SESSION, None, &executable).await;
    windows
        .send(vec![
            ("B", Some(successor.observation())),
            ("C", Some(duplicate.observation())),
        ])
        .unwrap();
    let competing = updates("A", 2, true).await;
    timeout(Duration::from_secs(1), blocked.notified())
        .await
        .expect("C's foreground query must reach the gate");
    assert!(
        competing
            .iter()
            .any(|pane| pane.pane_id == "B" && pane.session.window_rebind_verified)
    );
    assert!(
        competing
            .iter()
            .any(|pane| pane.pane_id == "C" && !pane.session.is_set())
    );
    publish(4, competing).await;
    assert_eq!(
        placement().await,
        "A",
        "C is still open with the same reported conversation"
    );

    duplicate.process.kill().await.unwrap();
    windows
        .send(vec![("B", Some(successor.observation()))])
        .unwrap();
    let mut remaining = updates("C", 1, true).await;
    if previous.is_some() {
        assert_eq!(remaining.len(), 1);
        remaining[0].target_kind = azami_client::ObservedTargetKind::NativeTerminal.into();
        let session = remaining[0].session.as_option_mut().unwrap();
        let ended = session.ended_predecessor.as_option_mut().unwrap();
        ended.destination_alias = Some(session.session_id.clone());
        let live = successor.observation();
        session.session_id = azami_formation::PlainClaudeSession::binding(
            live.pid,
            std::num::NonZeroU64::MIN,
            MANAGED_REVIEW_SESSION,
        )
        .unwrap();
        publish(5, remaining).await;
        assert_eq!(placement().await, "A");
        successor.process.kill().await.unwrap();
        stop(&mut fixture.server).await;
        herdr.abort();
        return;
    }
    publish(5, remaining.clone()).await;
    publish(6, remaining).await;
    assert_eq!(placement().await, "B");
    let recorded = storage.read_run_events(&team).await.unwrap();
    assert_eq!(
        recorded
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                azami_formation::RunTransition::MemberRebound { .. }
            ))
            .count(),
        1
    );
    successor.process.kill().await.unwrap();
    stop(&mut fixture.server).await;
    herdr.abort();
}
