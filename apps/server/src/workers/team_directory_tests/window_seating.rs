use super::*;
use azami_formation::{DeliveryId, RunTransition};
use azami_protocol::{
    WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{
        ApplySeatingPlanRequest, CreateAssignmentRequest, CreateAssignmentResponse,
        DeliveryDeferralReason as WireDeferralReason, ObservationContinuityLost,
        ObservationContinuityReason, SeatAdd, SeatTarget, SeatingChange as WireChange,
        StartRunRequest, StartRunResponse,
    },
};

#[tokio::test]
async fn sqlite_window_seating_waits_and_attaches_once() {
    exercise("sqlite://:memory:").await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_window_seating_waits_and_attaches_once() {
    exercise(&azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap()).await;
}

async fn exercise(url: &str) {
    const FORMATION: &str = "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'reader'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'tester'\n";
    let fixture = Fixture::with_database(url).await;
    let connections = &fixture.transport.connections;
    connections.connect(
        "node",
        "fresh",
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
            WORKER_DELIVERY_INPUT_CAPABILITY.into(),
        ],
    );
    let mut subscription = connections.subscribe("node", "fresh").unwrap();
    let pane = |pane: &str, window: &str, session: Option<&str>| ObservedPane {
        pane_id: pane.into(),
        window_id: Some(window.into()),
        session: session
            .map(|id| ObservedSession {
                session_id: id.into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    let observe = async |sequence, report| {
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "fresh".into(),
                    sequence,
                    report: Some(report),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    };
    let snapshot = |panes| {
        report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
            panes,
            ..Default::default()
        }))
    };
    let lead = pane("lead", "w-lead", Some("lead-session"));
    let reader = pane("reader", "w-reader", None);
    let reviewer = pane("reviewer", "w-reviewer", None);
    let tester = pane("tester", "w-tester", None);
    let fresh = || {
        vec![
            lead.clone(),
            reader.clone(),
            reviewer.clone(),
            tester.clone(),
        ]
    };
    observe(1, snapshot(fresh())).await;

    let target = |id: &str| {
        let found = connections
            .picker_observations()
            .into_iter()
            .find(|entry| entry.pane.pane_id == id)
            .unwrap();
        let pane = found.pane.into_option().unwrap();
        let (session_id, window_id) = if let Some(session) = pane.session.into_option() {
            (session.session_id, None)
        } else {
            (String::new(), pane.window_id)
        };
        SeatTarget {
            node_id: "node".into(),
            pane_id: id.into(),
            session_id,
            window_id,
            binding_revision: found.binding_revision.unwrap(),
            ..Default::default()
        }
    };
    let seat = |role: &str, target: SeatTarget| SeatAdd {
        role_id: role.into(),
        member_id: format!("{role}-member"),
        target: target.into(),
        ..Default::default()
    };
    let create = fixture
        .rpc("FormationService/StartRun", "directory-operator")
        .body(
            encode_proto(&StartRunRequest {
                command_id: "window-first-team".into(),
                team_name: "window-first".into(),
                formation_toml: FORMATION.into(),
                initial_seats: vec![
                    seat("lead", target("lead")),
                    seat("reader", target("reader")),
                ],
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let created: StartRunResponse = decode_proto(&create.bytes().await.unwrap()).unwrap();
    let run = RunId(created.run_id);
    let duplicate_team = fixture
        .rpc("FormationService/StartRun", "directory-operator")
        .body(
            encode_proto(&StartRunRequest {
                command_id: "duplicate-window-team".into(),
                team_name: "duplicate-window".into(),
                formation_toml: FORMATION.into(),
                initial_seats: vec![
                    seat("lead", target("lead")),
                    seat("reader", target("reader")),
                ],
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert!(!duplicate_team.status().is_success());
    let store = &fixture.transport.storage;
    assert!(
        store
            .read_run_events(&RunId(azami_protocol::start_run_id(
                "duplicate-window-team"
            )))
            .await
            .unwrap()
            .is_empty()
    );
    let original_reader = MemberId("reader-member".into());
    let read = async || {
        let rows = store.read_run_events(&run).await.unwrap();
        let events = rows
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>();
        Run::replay(&events).unwrap()
    };
    assert!(
        read()
            .await
            .seat_binding(&original_reader)
            .unwrap()
            .awaiting_session()
    );

    let add = async |command: &str, role: &str, target: SeatTarget| {
        let change = SeatingChange::Add {
            role: RoleId(role.into()),
            member: MemberId(format!("{role}-member")),
            binding: SeatBinding {
                node_id: target.node_id.clone(),
                pane_id: target.pane_id.clone(),
                session_id: target.session_id.clone(),
                window_id: target.window_id.clone(),
            },
        };
        fixture
            .rpc("FormationService/ApplySeatingPlan", "directory-operator")
            .body(
                encode_proto(&ApplySeatingPlanRequest {
                    command_id: command.into(),
                    run_id: run.0.clone(),
                    seating_plan_revision: crate::run_commands::seating_revision_token(
                        &read().await.seating_revision(&[change]),
                    ),
                    changes: vec![WireChange {
                        action: seat(role, target).into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let prior_tester = target("tester");
    add("seat-reviewer-window", "reviewer", target("reviewer"))
        .await
        .error_for_status()
        .unwrap();
    assert!(
        read()
            .await
            .seat_binding(&MemberId("reviewer-member".into()))
            .unwrap()
            .awaiting_session()
    );
    assert!(
        add("duplicate-window", "tester", target("reviewer"))
            .await
            .status()
            .is_client_error()
    );

    observe(
        2,
        snapshot(vec![lead.clone(), reader.clone(), reviewer.clone()]),
    )
    .await;
    assert!(
        add("closed-window", "tester", prior_tester.clone())
            .await
            .status()
            .is_client_error()
    );
    let mut panes = fresh();
    panes[3] = pane("tester", "w-tester-new", None);
    observe(3, snapshot(panes)).await;
    assert!(
        add("reused-pane", "tester", prior_tester)
            .await
            .status()
            .is_client_error()
    );
    let current_tester = target("tester");
    observe(
        4,
        report_observations_request::Report::ContinuityLost(Box::new(ObservationContinuityLost {
            reason: ObservationContinuityReason::Gap.into(),
            ..Default::default()
        })),
    )
    .await;
    assert!(
        add("stale-window", "tester", current_tester)
            .await
            .status()
            .is_client_error()
    );
    observe(5, snapshot(fresh())).await;

    let credential = fixture
        .credential_for(&run.0, "lead-member", "lead", "lead-session")
        .await;
    let task = fixture
        .rpc("FormationService/CreateAssignment", &credential)
        .body(
            encode_proto(&CreateAssignmentRequest {
                command_id: "waiting-task".into(),
                run_id: run.0.clone(),
                member_id: original_reader.0.clone(),
                summary: "Wait for the first turn".into(),
                acceptance_criteria: vec!["Read the task".into()],
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let task: CreateAssignmentResponse = decode_proto(&task.bytes().await.unwrap()).unwrap();
    assert_eq!(
        task.delivery_deferral_reason.as_known(),
        Some(WireDeferralReason::AwaitingFirstTurn)
    );
    let delivery = DeliveryId("delivery:waiting-task".into());
    assert!(read().await.delivery_receipts(&delivery).is_empty());
    assert!(!read().await.has_unresolved_delivery_input(&delivery));
    assert!(
        tokio::time::timeout(
            Duration::from_millis(20),
            futures_util::StreamExt::next(&mut subscription)
        )
        .await
        .is_err()
    );

    let mut panes = fresh();
    panes[1] = pane("reader", "w-different-reader", Some("different-session"));
    observe(6, snapshot(panes)).await;
    assert!(
        read()
            .await
            .seat_binding(&original_reader)
            .unwrap()
            .awaiting_session()
    );

    let mut panes = fresh();
    panes[1] = pane("reader", "w-reader", Some("first-session"));
    observe(7, snapshot(panes.clone())).await;
    observe(8, snapshot(panes)).await;
    assert_eq!(
        read()
            .await
            .seat_binding(&original_reader)
            .unwrap()
            .session_id,
        "first-session"
    );
    let offer = tokio::time::timeout(
        Duration::from_secs(1),
        futures_util::StreamExt::next(&mut subscription),
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    assert_eq!(offer.expected_session_id, "first-session");
    assert_eq!(offer.delivery_id, delivery.0);
    let events = store.read_run_events(&run).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::MemberSessionAttached { .. }
            ))
            .count(),
        1
    );
    assert!(events.iter().all(|row| !matches!(
        row.entry.event.transition,
        RunTransition::AdmitDeliveryInput { .. } | RunTransition::RecordDeliveryReceipt { .. }
    )));
}
