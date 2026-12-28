use super::*;
use azami_protocol::azami::v1::DeliveryAction;

#[tokio::test]
async fn sqlite_observed_rebind_replies_while_another_node_dispatches() {
    Fixture::sqlite(exercise_rebind_reply).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_observed_rebind_replies_while_another_node_dispatches() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(exercise_rebind_reply)
        .await;
}

async fn exercise_rebind_reply(fixture: &mut Fixture) {
    const ORIGINAL: &str = r#"["adapter","claude","original"]"#;
    const REBOUND: &str = r#"["adapter","claude","cleared"]"#;
    const CLEARED: &str = r#"["adapter","claude","cleared-again"]"#;
    seed_control(fixture).await;
    let connections = &fixture.transport.connections;
    let control = connections.subscribe(CONTROL, "control").unwrap();
    let (_, dispatch) = connections.direct_gate(CONTROL).unwrap();
    let _held = dispatch.try_lock().unwrap();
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
    let previous = record_message(fixture, "Input may already have started").await;
    fixture.transport.push_direct_node(PRIMARY, None).await;
    assert_eq!(next_offer(&mut stream).await.delivery_id, previous);
    let waiting = record_message(fixture, "Input has not been offered").await;
    let observation = rebind_reply(
        fixture,
        report(fixture, generation, 2, update(REBOUND)),
        REBOUND,
    )
    .await;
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
    let request = ReportObservationsRequestOwnedView::from_owned(&ReportObservationsRequest {
        connection_generation: "reconnected".into(),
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
    })
    .unwrap();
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
