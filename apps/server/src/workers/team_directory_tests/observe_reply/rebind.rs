use super::*;
use azami_protocol::azami::v1::DeliveryAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SameWindowChange {
    Resume,
    Clear,
    Herdr,
    Codex,
}

const SAME_WINDOW_CHANGES: [SameWindowChange; 4] = [
    SameWindowChange::Resume,
    SameWindowChange::Clear,
    SameWindowChange::Herdr,
    SameWindowChange::Codex,
];

#[tokio::test]
async fn sqlite_same_window_rebind_notifies_only_an_unconfirmed_resume() {
    for change in SAME_WINDOW_CHANGES {
        Fixture::sqlite(async |fixture| exercise_same_window_claim(fixture, change).await).await;
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_same_window_rebind_notifies_only_an_unconfirmed_resume() {
    for change in SAME_WINDOW_CHANGES {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_database(database.url())
            .await
            .run(async |fixture| exercise_same_window_claim(fixture, change).await)
            .await;
    }
}

async fn exercise_same_window_claim(fixture: &mut Fixture, change: SameWindowChange) {
    use azami_protocol::azami::v1::ContinuationBinding;
    use azami_storage::messages::DirectMessageOutcome;

    let (old, current, kind) = match change {
        SameWindowChange::Resume => (
            "claude:tty:42:123:conversation",
            "claude:tty:43:124:conversation",
            ObservedTargetKind::NativeTerminal,
        ),
        SameWindowChange::Clear => (
            "claude:tty:42:123:conversation",
            "claude:tty:42:123:cleared",
            ObservedTargetKind::NativeTerminal,
        ),
        SameWindowChange::Herdr => (
            r#"["adapter","claude","conversation"]"#,
            r#"["adapter","claude","conversation"]"#,
            ObservedTargetKind::Adapter,
        ),
        SameWindowChange::Codex => (
            r#"["adapter","codex","thread"]"#,
            r#"["adapter","codex","new-thread"]"#,
            ObservedTargetKind::Adapter,
        ),
    };
    let observed = |session| ObservedPane {
        target_kind: kind.into(),
        ..pane(session)
    };
    seed_control(fixture).await;
    fixture.seed_at_session(PANE, "operator", old).await;
    fixture
        .seed_team("sender", "operator", "sender", CONTROL, None, None)
        .await;
    let storage = &fixture.transport.storage;
    storage
        .remember_direct_window(PRIMARY, PANE, old, WINDOW)
        .await
        .unwrap();
    let generation = GENERATIONS[0];
    let _stream = connect_primary(fixture, generation);
    // Only the rebind transaction should decide the claim's outcome in this test.
    let (_, dispatch) = fixture.transport.connections.direct_gate(PRIMARY).unwrap();
    let _held = dispatch.try_lock().unwrap();
    project(fixture, generation, vec![observed(Some(old))]);
    let delivery = record_message(fixture, "Input may already have started").await;
    let team = RunId(PANE.into());
    let member = MemberId("leader".into());
    let authority = azami_storage::RebindAuthority::Owner("operator");
    let (_, placement) = storage
        .read_rebind_placement(&team, &authority, &member)
        .await
        .unwrap();
    assert!(
        storage
            .claim_direct_offer(&delivery, PRIMARY, WINDOW, old, &member, "original-claim")
            .await
            .unwrap()
            .is_some()
    );
    if change == SameWindowChange::Codex {
        assert!(
            storage
                .record_direct_message_outcome(
                    &delivery,
                    PRIMARY,
                    (WINDOW, Some(&placement)),
                    (&fixture.origin, &digest("directory-worker")),
                    DirectMessageOutcome::CodexQueued,
                )
                .await
                .unwrap()
                .0
        );
    }
    let mut next = observed(Some(current));
    let session = next.session.as_option_mut().unwrap();
    session.window_rebind_verified = true;
    if change == SameWindowChange::Resume {
        session.ended_predecessor = Some(ContinuationBinding {
            pane_id: PANE.into(),
            window_id: WINDOW.into(),
            session_id: old.into(),
            ..Default::default()
        })
        .into();
    }
    assert!(
        report(
            fixture,
            generation,
            2,
            report_observations_request::Report::PaneUpdated(Box::new(observed(None))),
        )
        .await
    );
    for sequence in 3..=4 {
        assert!(
            report(
                fixture,
                generation,
                sequence,
                report_observations_request::Report::PaneUpdated(Box::new(next.clone())),
            )
            .await
        );
    }
    let (run, current_placement) = storage
        .read_rebind_placement(&team, &authority, &member)
        .await
        .unwrap();
    assert_eq!(run.seat_binding(&member).unwrap().session_id, current);
    assert_eq!(
        placement == current_placement,
        change == SameWindowChange::Herdr
    );

    let notices = storage
        .waiting_direct_messages(CONTROL, Some("sender"))
        .await
        .unwrap();
    let notice_id = format!("non-delivery:{delivery}");
    let matching: Vec<_> = notices
        .iter()
        .filter(|entry| entry.delivery_id == notice_id)
        .collect();
    assert_eq!(
        matching.len(),
        usize::from(change == SameWindowChange::Resume),
        "{change:?}"
    );
    if change == SameWindowChange::Resume {
        let notice = matching[0].notice.as_ref().unwrap();
        assert!(notice.input_unknown && !notice.delivered && !notice.report);
        assert!(
            storage
                .claim_direct_offer(&delivery, PRIMARY, WINDOW, current, &member, "new-claim")
                .await
                .unwrap()
                .is_none(),
            "the reopened conversation must not get the old body"
        );
    }
}

#[tokio::test]
async fn sqlite_observed_rebind_replies_while_another_node_dispatches() {
    Fixture::sqlite(async |fixture| exercise_rebind_reply(fixture, false).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_observed_rebind_replies_while_another_node_dispatches() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_rebind_reply(fixture, false).await)
        .await;
}

#[tokio::test]
async fn sqlite_rebind_notice_survives_moved_sender_read_failure() {
    Fixture::sqlite(async |fixture| exercise_rebind_reply(fixture, true).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_rebind_notice_survives_moved_sender_read_failure() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_rebind_reply(fixture, true).await)
        .await;
}

async fn exercise_rebind_reply(fixture: &mut Fixture, fail_sender_read: bool) {
    const ORIGINAL: &str = r#"["adapter","claude","original"]"#;
    const REBOUND: &str = r#"["adapter","claude","cleared"]"#;
    const CLEARED: &str = r#"["adapter","claude","cleared-again"]"#;
    seed_control(fixture).await;
    let connections = &fixture.transport.connections;
    let mut control = connections.subscribe(CONTROL, "control").unwrap();
    let (_, dispatch) = connections.direct_gate(CONTROL).unwrap();
    let held = dispatch.try_lock().unwrap();
    let storage = &fixture.transport.storage;
    fixture.seed_at_session(PANE, "operator", ORIGINAL).await;
    storage
        .remember_direct_window(PRIMARY, PANE, ORIGINAL, WINDOW)
        .await
        .unwrap();
    let generation = GENERATIONS[0];
    let mut stream = connect_primary(fixture, generation);
    let verified = |session| {
        let mut observation = pane(Some(session));
        let session = observation.session.as_option_mut().unwrap();
        session.window_rebind_verified = true;
        observation
    };
    let update =
        |session| report_observations_request::Report::PaneUpdated(Box::new(verified(session)));
    project(fixture, generation, vec![verified(ORIGINAL)]);
    fixture
        .seed_team("sender", "operator", "sender", CONTROL, None, None)
        .await;
    if fail_sender_read {
        connections
            .report_observations(CONTROL, sender_snapshot("control"))
            .unwrap();
        storage
            .remember_direct_window(CONTROL, "sender", "sender", "sender-window")
            .await
            .unwrap();
        azami_storage::test_fixtures::fail_next_moved_sender_read(storage);
    }
    let previous = record_message(fixture, "Input may already have started").await;
    fixture.transport.push_direct_node(PRIMARY, None).await;
    assert_eq!(next_offer(&mut stream).await.delivery_id, previous);
    let waiting = record_message(fixture, "Input has not been offered").await;
    let stopped_dispatch = fail_sender_read.then(|| {
        let (reached, wait) = oneshot::channel();
        *fixture
            .transport
            .direct_dispatch
            .before_waiting_direct_read
            .lock()
            .unwrap() = Some(reached);
        wait
    });
    let (update_report, observed_session) = if fail_sender_read {
        let mut relocated = verified(ORIGINAL);
        relocated.pane_id = "relocated-pane".into();
        relocated.window_id = Some("relocated-window".into());
        relocated.session.as_option_mut().unwrap().ended_predecessor =
            Some(azami_protocol::azami::v1::ContinuationBinding {
                pane_id: PANE.into(),
                window_id: WINDOW.into(),
                session_id: ORIGINAL.into(),
                ..Default::default()
            })
            .into();
        (
            report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![relocated],
                ..Default::default()
            })),
            ORIGINAL,
        )
    } else {
        (update(REBOUND), REBOUND)
    };
    let observation = rebind_reply(
        fixture,
        report(fixture, generation, 2, update_report),
        observed_session,
    )
    .await;
    if let Some(stopped_dispatch) = stopped_dispatch {
        assert_eq!(observation, Some(true));
        let seats = storage
            .direct_seats_for_team(&RunId(PANE.into()))
            .await
            .unwrap();
        assert_eq!(seats["leader"].1, "relocated-pane");
        let notice = format!("non-delivery:{previous}");
        assert!(
            storage
                .waiting_direct_messages(CONTROL, Some("sender"))
                .await
                .unwrap()
                .iter()
                .any(|entry| entry.delivery_id == notice),
            "the rebind committed the notice"
        );
        let resume = tokio::time::timeout(Duration::from_secs(3), stopped_dispatch)
            .await
            .expect("the source runner reached its delivery read")
            .unwrap();
        drop(held);
        let delivery = tokio::time::timeout(Duration::from_secs(3), control.next()).await;
        resume.send(()).unwrap();
        let offer = delivery
            .expect(
                "the committed move notice must reach the same subscription after one read failure",
            )
            .unwrap()
            .unwrap();
        assert_eq!(offer.delivery_id, notice);
        assert!(
            matches!(
                storage
                    .pending_moved_message_senders(&RunId(PANE.into()))
                    .await,
                Err(azami_storage::messages::MessageError::Storage)
            ),
            "the standalone read failure must still be armed"
        );
        return;
    }
    // The previous offer must be withdrawn before the next input is offered.
    if observation == Some(true) {
        let withdrawal = next_offer(&mut stream).await;
        assert_eq!(withdrawal.delivery_id, previous);
        assert_eq!(
            withdrawal.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        let offer = next_offer(&mut stream).await;
        assert_eq!(offer.delivery_id, waiting);
        assert_eq!(offer.expected_session_id, REBOUND);
        acknowledge(fixture, generation, offer).await;
    }
    // Simulate an observation whose caller left before the seat write.
    connections
        .report_observations(
            PRIMARY,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 3,
                report: Some(update(CLEARED)),
                ..Default::default()
            },
        )
        .unwrap();
    let heartbeat = rebind_reply(
        fixture,
        heartbeat(fixture, "directory-worker", generation),
        CLEARED,
    )
    .await;
    assert_eq!(
        (observation, heartbeat),
        (Some(true), Some(true)),
        "committed rebinds must answer without the other Node's dispatch gate"
    );

    // Lose the remote notice wake while the old gate is still held. A new
    // subscription has no old offers to withdraw and recovers the durable notice.
    drop(control);
    connections.connect(
        CONTROL,
        "reconnected",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    let mut control = connections.subscribe(CONTROL, "reconnected").unwrap();
    let request =
        ReportObservationsRequestOwnedView::from_owned(&sender_snapshot("reconnected")).unwrap();
    fixture
        .transport
        .report_observations(
            context(fixture, "control-worker"),
            ServiceRequest::from_parts(request.view(), request.bytes()),
        )
        .await
        .unwrap();
    assert_eq!(
        next_offer(&mut control).await.delivery_id,
        format!("non-delivery:{previous}")
    );
}

fn sender_snapshot(generation: &str) -> ReportObservationsRequest {
    ReportObservationsRequest {
        connection_generation: generation.into(),
        sequence: 1,
        report: Some(report_observations_request::Report::Snapshot(Box::new(
            ObservationSnapshot {
                panes: vec![ObservedPane {
                    pane_id: "sender".into(),
                    window_id: Some("sender-window".into()),
                    session: Some(ObservedSession {
                        session_id: "sender".into(),
                        ..Default::default()
                    })
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ))),
        ..Default::default()
    }
}

async fn rebind_reply(
    fixture: &Fixture,
    request: impl Future<Output = bool>,
    expected: &str,
) -> Option<bool> {
    let budget = Duration::from_secs(3);
    let (reply, committed) = tokio::join!(
        tokio::time::timeout(budget, request),
        tokio::time::timeout(budget, async {
            let run = RunId(PANE.into());
            let member = MemberId("leader".into());
            let authority = azami_storage::RebindAuthority::Owner("operator");
            loop {
                let (run, _) = fixture
                    .transport
                    .storage
                    .read_rebind_placement(&run, &authority, &member)
                    .await
                    .unwrap();
                if run.seat_binding(&member).unwrap().session_id == expected {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
    );
    assert!(
        committed.is_ok(),
        "the rebind to {expected} must commit while the other Node holds its gate"
    );
    reply.ok()
}

#[tokio::test]
async fn sqlite_remote_failure_notice_does_not_hold_the_source_dispatch_runner() {
    Fixture::sqlite(async |fixture| {
        seed_control(fixture).await;
        let connections = &fixture.transport.connections;
        let _control = connections.subscribe(CONTROL, "control").unwrap();
        let (_, gate) = connections.direct_gate(CONTROL).unwrap();
        let _held = gate.try_lock().unwrap();
        fixture
            .seed_team("sender", "operator", "sender", CONTROL, None, None)
            .await;
        fixture.seed_at_session(PANE, "operator", SESSION).await;
        let storage = &fixture.transport.storage;
        storage
            .remember_direct_window(PRIMARY, PANE, SESSION, WINDOW)
            .await
            .unwrap();
        let generation = GENERATIONS[0];
        let mut stream = connect_primary(fixture, generation);
        let waiting = record_message(fixture, "Waiting for its window").await;
        assert!(
            report(
                fixture,
                generation,
                1,
                report_observations_request::Report::Snapshot(Box::default(),)
            )
            .await
        );
        let notice = format!("non-delivery:{waiting}");
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let notices = storage
                    .waiting_direct_messages(CONTROL, Some("sender"))
                    .await
                    .unwrap();
                if notices.iter().any(|message| message.delivery_id == notice) {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the source dispatch records its notice before the other Node can deliver it");

        let next = record_message(fixture, "Waiting behind the first Message").await;
        assert!(
            report(
                fixture,
                generation,
                2,
                report_observations_request::Report::PaneUpdated(Box::new(pane(Some(SESSION))),)
            )
            .await
        );
        for expected in [waiting, next] {
            assert_eq!(next_offer(&mut stream).await.delivery_id, expected);
        }
    })
    .await;
}
