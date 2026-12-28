use super::*;
use azami_formation::{Run, message::MessageRoute};
use azami_protocol::{
    WORKER_DIRECT_DELIVERY_CAPABILITY, WORKER_FIRST_INPUT_CAPABILITY,
    azami::v1::{
        DirectDeliveryOutcome, DirectDeliveryRoute, ObservedTargetKind,
        ReportDirectDeliveryOutcomeRequest, ReportObservationsRequestOwnedView,
        WorkerHeartbeatRequest, WorkerHeartbeatRequestOwnedView, WorkerService,
    },
};
use azami_storage::messages::MessageScope;
use connectrpc::{RequestContext, ServiceRequest};
use futures_util::{FutureExt, StreamExt};
use sha2::Sha256;
use tokio::sync::oneshot;

const PRIMARY: &str = "node";
const CONTROL: &str = "control-node";
const PANE: &str = "recipient";
const WINDOW: &str = "recipient-window";
const SESSION: &str = "recipient-session";
const GENERATIONS: [&str; 3] = ["first", "second", "third"];
const SNAPSHOT_BUDGET: Duration = Duration::from_secs(5);
const HEARTBEAT_BUDGET: Duration = Duration::from_secs(10);

#[tokio::test]
async fn worker_observation_replies_while_its_direct_dispatch_is_held() {
    Fixture::sqlite(exercise_observation_reply).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_worker_observation_replies_while_its_direct_dispatch_is_held() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(exercise_observation_reply)
        .await;
}

async fn exercise_observation_reply(fixture: &mut Fixture) {
    seed_control(fixture).await;
    fixture
        .seed_team(PANE, "operator", "", PRIMARY, Some(WINDOW), None)
        .await;
    fixture
        .transport
        .storage
        .remember_direct_window(PRIMARY, PANE, "", WINDOW)
        .await
        .unwrap();
    fixture
        .seed_team("sender", "operator", "sender", CONTROL, None, None)
        .await;
    let deliveries = [
        record_message(fixture, "First Message").await,
        record_message(fixture, "Second Message").await,
    ];

    let mut timed_out = Vec::new();
    let mut previous: Option<(oneshot::Sender<()>, ServiceStream<Delivery>)> = None;
    for generation in GENERATIONS {
        let mut stream = connect_primary(fixture, generation);
        if let Some((resume, mut retired)) = previous.take() {
            let _ = resume.send(());
            assert!(
                retired.next().await.is_none(),
                "the old generation must not receive a pending Message"
            );
        }
        let (responded, resume) = hold_dispatch(
            fixture,
            SNAPSHOT_BUDGET,
            report(
                fixture,
                generation,
                1,
                report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                    panes: vec![pane(Some(SESSION))],
                    ..Default::default()
                })),
            ),
        )
        .await;
        let events = fixture
            .transport
            .storage
            .read_run_events(&RunId(PANE.into()))
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>();
        let team = Run::replay(&events).unwrap();
        let seat = team.seat_binding(&MemberId("leader".into())).unwrap();
        assert_eq!(seat.session_id, SESSION, "attach the seat before dispatch");
        assert!(stream.next().now_or_never().is_none());
        if !responded {
            timed_out.push(generation);
            drop(stream);
            continue;
        }
        if generation == GENERATIONS[0] {
            // Lose the first wake before it can claim a Message. Committed work
            // must still be found by a new generation's initial observation.
            previous = Some((resume, stream));
            continue;
        }

        resume.send(()).unwrap();
        for (delivery_id, body) in deliveries.iter().zip(["First Message", "Second Message"]) {
            let offer = next_offer(&mut stream).await;
            assert_eq!(&offer.delivery_id, delivery_id);
            assert_eq!(offer.message.body, body);
            assert_eq!(offer.expected_session_id, SESSION);
            assert_eq!(offer.window_id.as_deref(), Some(WINDOW));
            assert!(!offer.retransmission);
            acknowledge(fixture, generation, offer).await;
        }
        // Check both the current stream and a fresh stream with no offer memory.
        fixture.transport.push_direct_node(PRIMARY, None).await;
        assert!(stream.next().now_or_never().is_none());
        let mut reopened = connect_primary(fixture, "settled");
        project(fixture, "settled", vec![pane(Some(SESSION))]);
        fixture.transport.push_direct_node(PRIMARY, None).await;
        assert!(reopened.next().now_or_never().is_none());
        break;
    }
    assert!(
        timed_out.is_empty(),
        "initial observation exceeded five seconds in generations {timed_out:?}"
    );
}

#[tokio::test]
async fn worker_changed_window_replies_while_its_direct_dispatch_is_held() {
    Fixture::sqlite(async |fixture| {
        seed_control(fixture).await;
        let generation = GENERATIONS[0];
        let _stream = connect_primary(fixture, generation);
        project(fixture, generation, vec![pane(None)]);

        let (responded, resume) = hold_dispatch(
            fixture,
            HEARTBEAT_BUDGET,
            report(
                fixture,
                generation,
                2,
                report_observations_request::Report::PaneUpdated(Box::new(pane(Some(SESSION)))),
            ),
        )
        .await;
        let _ = resume.send(());
        assert!(
            responded,
            "changed-window observation waited for direct dispatch"
        );
    })
    .await;
}

#[tokio::test]
async fn worker_heartbeat_replies_while_its_direct_dispatch_is_held() {
    Fixture::sqlite(async |fixture| {
        seed_control(fixture).await;
        let generation = GENERATIONS[0];
        let _stream = connect_primary(fixture, generation);
        project(fixture, generation, vec![pane(None)]);

        let (responded, resume) = hold_dispatch(
            fixture,
            HEARTBEAT_BUDGET,
            heartbeat(fixture, "directory-worker", generation),
        )
        .await;
        let _ = resume.send(());
        assert!(responded, "heartbeat waited for first-input dispatch");
    })
    .await;
}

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
    let _control = connections.subscribe(CONTROL, "control").unwrap();
    let (_, dispatch) = connections.direct_gate(CONTROL).unwrap();
    let _held = dispatch.try_lock().unwrap();
    let storage = &fixture.transport.storage;
    fixture.seed_at_session(PANE, "operator", ORIGINAL).await;
    storage
        .remember_direct_window(PRIMARY, PANE, ORIGINAL, WINDOW)
        .await
        .unwrap();
    let generation = GENERATIONS[0];
    let _stream = connect_primary(fixture, generation);
    let verified = |session| {
        let mut observation = pane(Some(session));
        let session = observation.session.as_option_mut().unwrap();
        session.window_rebind_verified = true;
        observation
    };
    let update =
        |session| report_observations_request::Report::PaneUpdated(Box::new(verified(session)));
    project(fixture, generation, vec![verified(ORIGINAL)]);
    let observation = rebind_reply(
        fixture,
        report(fixture, generation, 2, update(REBOUND)),
        REBOUND,
    )
    .await;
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

fn connect_primary(fixture: &Fixture, generation: &str) -> ServiceStream<Delivery> {
    fixture.transport.connections.connect(
        PRIMARY,
        generation,
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            WORKER_FIRST_INPUT_CAPABILITY.into(),
        ],
    );
    fixture
        .transport
        .connections
        .subscribe(PRIMARY, generation)
        .unwrap()
}

async fn seed_control(fixture: &Fixture) {
    azami_storage::test_fixtures::seed_enrolled_worker(
        &fixture.transport.storage,
        CONTROL,
        &fixture.origin,
        &digest("control-worker"),
    )
    .await
    .unwrap();
    fixture.transport.connections.connect(
        CONTROL,
        "control",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
        ],
    );
    assert!(heartbeat(fixture, "control-worker", "control").await);
}

fn pane(session: Option<&str>) -> ObservedPane {
    ObservedPane {
        pane_id: PANE.into(),
        window_id: Some(WINDOW.into()),
        target_kind: ObservedTargetKind::Adapter.into(),
        session: session
            .map(|session| ObservedSession {
                session_id: session.into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    }
}

fn project(fixture: &Fixture, generation: &str, panes: Vec<ObservedPane>) {
    fixture
        .transport
        .connections
        .report_observations(
            PRIMARY,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes,
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();
}

fn context(fixture: &Fixture, bearer: &str) -> RequestContext {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {bearer}").parse().unwrap(),
    );
    let mut extensions = axum::http::Extensions::new();
    extensions.insert(crate::workers::RequestOrigin(fixture.origin.clone()));
    RequestContext::new(headers).with_extensions(extensions)
}

async fn report(
    fixture: &Fixture,
    generation: &str,
    sequence: u64,
    observation: report_observations_request::Report,
) -> bool {
    let request = ReportObservationsRequestOwnedView::from_owned(&ReportObservationsRequest {
        connection_generation: generation.into(),
        sequence,
        report: Some(observation),
        ..Default::default()
    })
    .unwrap();
    fixture
        .transport
        .report_observations(
            context(fixture, "directory-worker"),
            ServiceRequest::from_parts(request.view(), request.bytes()),
        )
        .await
        .is_ok()
}

async fn heartbeat(fixture: &Fixture, bearer: &str, generation: &str) -> bool {
    let request = WorkerHeartbeatRequestOwnedView::from_owned(&WorkerHeartbeatRequest {
        connection_generation: generation.into(),
        ..Default::default()
    })
    .unwrap();
    fixture
        .transport
        .worker_heartbeat(
            context(fixture, bearer),
            ServiceRequest::from_parts(request.view(), request.bytes()),
        )
        .await
        .is_ok()
}

async fn hold_dispatch(
    fixture: &Fixture,
    budget: Duration,
    request: impl Future<Output = bool>,
) -> (bool, tokio::sync::oneshot::Sender<()>) {
    let (started, reached) = tokio::sync::oneshot::channel();
    *fixture
        .transport
        .direct_dispatch
        .before_waiting_direct_read
        .lock()
        .unwrap() = Some(started);
    let reply = tokio::time::timeout(budget, request);
    tokio::pin!(reply, reached);
    let (response, resume) = tokio::select! {
        biased;
        response = &mut reply => (Some(response), reached.await.unwrap()),
        resume = &mut reached => (None, resume.unwrap()),
    };
    assert!(heartbeat(fixture, "control-worker", "control").await);
    let response = match response {
        Some(response) => response,
        None => {
            // The dispatch signalled that it owns the gate. Let the same
            // deadline the Worker uses elapse while the gate remains held.
            tokio::time::pause();
            tokio::time::advance(budget).await;
            let response = reply.await;
            tokio::time::resume();
            response
        }
    };
    assert!(
        !matches!(response, Ok(false)),
        "the Server refused the fixture request"
    );
    (response.is_ok(), resume)
}

async fn record_message(fixture: &Fixture, body: &str) -> String {
    let storage = &fixture.transport.storage;
    let credential = digest("control-worker");
    let scope = MessageScope {
        team: &RunId("sender".into()),
        member: &MemberId("leader".into()),
        binding: &SeatBinding {
            node_id: CONTROL.into(),
            pane_id: "sender".into(),
            session_id: "sender".into(),
            window_id: None,
        },
        credential: (&fixture.origin, &credential),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let prepared = storage
        .prepare_message(
            scope,
            MessageRoute::TeamCoordinator(RunId(PANE.into())),
            Sha256::digest(body.as_bytes()).into(),
        )
        .await
        .unwrap();
    let written = storage
        .submit_direct_message(
            scope,
            &prepared.command_id,
            body.as_bytes(),
            || Ok(()),
            &|_| false,
        )
        .await
        .unwrap();
    format!("delivery:{}", written.receipt.id)
}

async fn next_offer(stream: &mut ServiceStream<Delivery>) -> Delivery {
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

async fn acknowledge(fixture: &Fixture, generation: &str, offer: Delivery) {
    fixture
        .rpc(
            "DirectDeliveryService/ReportDirectDeliveryOutcome",
            "directory-worker",
        )
        .body(
            encode_proto(&ReportDirectDeliveryOutcomeRequest {
                delivery_id: offer.delivery_id,
                connection_generation: generation.into(),
                window_id: offer.window_id,
                direct_offer_reference: offer.direct_offer_reference,
                route: DirectDeliveryRoute::Terminal.into(),
                outcome: DirectDeliveryOutcome::HandedOff.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}
