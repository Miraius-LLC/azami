use super::*;
use azami_formation::{DeliveryId, RunTransition};
use azami_protocol::{
    FORMATION_PREPARATION_HEADER, WORKER_DIRECT_DELIVERY_CAPABILITY,
    WORKER_SEATING_NOTICE_CAPABILITY,
    azami::v1::{
        ApplySeatingPlanRequest, CreateAssignmentRequest, CreateAssignmentResponse, DeliveryAction,
        DeliveryDeferralReason as WireDeferralReason, ExecuteFormationEntryRequest,
        ExecuteFormationEntryResponse, ObservationContinuityLost, ObservationContinuityReason,
        PrepareFormationEntryRequest, PrepareFormationEntryResponse, PrepareTeamMessage, SeatAdd,
        SeatTarget, SeatVacate, SeatingChange as WireChange, StartRunRequest, StartRunResponse,
        SubmitTeamMessage, execute_formation_entry_request::Command,
        execute_formation_entry_response, prepare_team_message::Destination, team_message_response,
    },
    formation_entry::Intent,
};

#[tokio::test]
async fn sqlite_window_seating_waits_and_attaches_once() {
    exercise("sqlite://:memory:", Arrival::Immediate).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_window_seating_waits_and_attaches_once() {
    exercise(
        &azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_WINDOW_SEATING_URL").unwrap(),
        Arrival::Immediate,
    )
    .await;
}

#[tokio::test]
async fn sqlite_window_seating_retries_an_unchanged_session_on_heartbeat() {
    exercise("sqlite://:memory:", Arrival::HeartbeatRetry).await;
}

#[tokio::test]
async fn sqlite_window_seating_uses_the_current_session_after_new() {
    exercise("sqlite://:memory:", Arrival::ReplacedBeforeCommit).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrival {
    Immediate,
    HeartbeatRetry,
    ReplacedBeforeCommit,
}

async fn exercise(url: &str, arrival: Arrival) {
    const FORMATION: &str = "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'reader'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'tester'\n";
    let fixture = Fixture::with_database(url).await;
    let connections = &fixture.transport.connections;
    let with_seating_notices = arrival == Arrival::Immediate;
    connections.connect(
        "node",
        "fresh",
        WorkerResources::default(),
        [
            WORKER_OBSERVATIONS_CAPABILITY,
            WORKER_DIRECT_DELIVERY_CAPABILITY,
            WORKER_DELIVERY_OFFERS_CAPABILITY,
            WORKER_DELIVERY_INPUT_CAPABILITY,
        ]
        .into_iter()
        .chain(with_seating_notices.then_some(WORKER_SEATING_NOTICE_CAPABILITY))
        .map(str::to_owned)
        .collect(),
    );
    let mut subscription = connections.subscribe("node", "fresh").unwrap();
    let expect_notice = |offer: Delivery, pane: &str, role: &str| {
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::SeatingNotice));
        assert_eq!(offer.pane_id, pane);
        assert_eq!(
            offer.window_id.as_deref(),
            Some(format!("w-{pane}").as_str())
        );
        assert!(offer.message.as_option().is_none());
        assert!(offer.expected_session_id.is_empty());
        let notice = offer.seating_notice.into_option().unwrap();
        assert_eq!(notice.team_name, "window-first");
        assert_eq!(notice.role_name, role);
        assert_eq!(notice.coordinator_name, "lead");
    };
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
    let create = async |command: &str, name: &str| {
        fixture
            .rpc("FormationService/StartRun", "directory-operator")
            .body(
                encode_proto(&StartRunRequest {
                    command_id: command.into(),
                    team_name: name.into(),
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
    };
    let response = create("window-first-team", "window-first")
        .await
        .error_for_status()
        .unwrap();
    let created: StartRunResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
    let run = RunId(created.run_id);
    if with_seating_notices {
        expect_notice(
            tokio::time::timeout(
                Duration::from_secs(1),
                futures_util::StreamExt::next(&mut subscription),
            )
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
            "reader",
            "reader",
        );
    }
    create("window-first-team", "window-first")
        .await
        .error_for_status()
        .unwrap();
    assert!(
        tokio::time::timeout(
            Duration::from_millis(20),
            futures_util::StreamExt::next(&mut subscription)
        )
        .await
        .is_err()
    );
    assert!(
        !create("duplicate-window-team", "duplicate-window")
            .await
            .status()
            .is_success()
    );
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
    if with_seating_notices {
        expect_notice(
            tokio::time::timeout(
                Duration::from_secs(1),
                futures_util::StreamExt::next(&mut subscription),
            )
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
            "reviewer",
            "reviewer",
        );
    }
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
    if with_seating_notices {
        let target = target("reviewer");
        let outgoing = MemberId("reviewer-member".into());
        let successor = MemberId("replacement-member".into());
        let role = RoleId("reviewer".into());
        let changes = [
            (
                "vacate-reviewer-window",
                SeatingChange::Vacate {
                    role: role.clone(),
                    member: outgoing.clone(),
                },
                azami_protocol::azami::v1::seating_change::Action::Vacate(Box::new(SeatVacate {
                    role_id: role.0.clone(),
                    member_id: outgoing.0,
                    ..Default::default()
                })),
            ),
            (
                "replace-reviewer-window",
                SeatingChange::Add {
                    role: role.clone(),
                    member: successor.clone(),
                    binding: SeatBinding {
                        node_id: target.node_id.clone(),
                        pane_id: target.pane_id.clone(),
                        session_id: target.session_id.clone(),
                        window_id: target.window_id.clone(),
                    },
                },
                azami_protocol::azami::v1::seating_change::Action::Add(Box::new(SeatAdd {
                    role_id: role.0,
                    member_id: successor.0,
                    target: target.into(),
                    ..Default::default()
                })),
            ),
        ];
        for (command, change, action) in changes {
            let response = fixture
                .rpc("FormationService/ApplySeatingPlan", "directory-operator")
                .body(
                    encode_proto(&ApplySeatingPlanRequest {
                        command_id: command.into(),
                        run_id: run.0.clone(),
                        seating_plan_revision: crate::run_commands::seating_revision_token(
                            &read().await.seating_revision(&[change]),
                        ),
                        changes: vec![WireChange {
                            action: Some(action),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap();
            assert!(
                response.status().is_success(),
                "{command}: {}",
                response.text().await.unwrap()
            );
        }
        let mut next_notice = async || {
            tokio::time::timeout(
                Duration::from_secs(1),
                futures_util::StreamExt::next(&mut subscription),
            )
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        };
        let withdrawal = next_notice().await;
        assert_eq!(
            withdrawal.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        assert_eq!(withdrawal.delivery_id, "seating:seat-reviewer-window:1");
        let replacement = next_notice().await;
        assert_eq!(replacement.delivery_id, "seating:replace-reviewer-window:1");
        assert_eq!(replacement.member_id, "replacement-member");
        expect_notice(replacement, "reviewer", "reviewer");
    }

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
    let message = waiting_message(&fixture, &run, &original_reader).await;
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

    let first = "session-a";
    let current = if arrival == Arrival::ReplacedBeforeCommit {
        "session-b"
    } else {
        first
    };
    let observing = |session| {
        let mut panes = fresh();
        panes[1] = pane("reader", "w-reader", Some(session));
        snapshot(panes)
    };
    if arrival != Arrival::Immediate {
        azami_storage::test_fixtures::reject_window_session_attachment(store, true)
            .await
            .unwrap();
    }
    observe(7, observing(first)).await;
    if arrival != Arrival::Immediate {
        assert!(
            read()
                .await
                .seat_binding(&original_reader)
                .unwrap()
                .awaiting_session()
        );
        assert!(
            tokio::time::timeout(
                Duration::from_millis(20),
                futures_util::StreamExt::next(&mut subscription)
            )
            .await
            .is_err()
        );
        azami_storage::test_fixtures::reject_window_session_attachment(store, false)
            .await
            .unwrap();
    }
    if arrival == Arrival::HeartbeatRetry {
        // A second Operator Team can seat the known conversation while the
        // original Team still has the pending window placement.
        create("second-while-pending", "second-while-pending")
            .await
            .error_for_status()
            .unwrap();
        fixture
            .rpc("WorkerService/WorkerHeartbeat", "directory-worker")
            .body(
                encode_proto(&WorkerHeartbeatRequest {
                    connection_generation: "fresh".into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    } else {
        observe(8, observing(current)).await;
    }
    assert_eq!(
        read()
            .await
            .seat_binding(&original_reader)
            .unwrap()
            .session_id,
        current
    );

    let mut task_seen = false;
    let mut message_seen = false;
    for _ in 0..2 {
        let offer = tokio::time::timeout(
            Duration::from_secs(1),
            futures_util::StreamExt::next(&mut subscription),
        )
        .await
        .unwrap()
        .unwrap()
        .unwrap();
        assert_eq!(offer.pane_id, "reader");
        if offer.delivery_id == delivery.0 {
            assert_eq!(offer.expected_session_id, current);
            task_seen = true;
        } else {
            assert_eq!(offer.delivery_id, format!("delivery:{message}"));
            assert_eq!(offer.window_id.as_deref(), Some("w-reader"));
            assert_eq!(offer.message.body, "Wait with the original body");
            message_seen = true;
        }
    }
    assert!(task_seen && message_seen);
    if arrival == Arrival::ReplacedBeforeCommit {
        let rejected = fixture
            .rpc("WorkerService/PrepareMemberCredential", "directory-worker")
            .body(
                encode_proto(&MemberCredentialBinding {
                    run_id: run.0.clone(),
                    member_id: original_reader.0.clone(),
                    pane_id: "reader".into(),
                    session_id: first.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert!(rejected.status().is_client_error());
        fixture
            .credential_for(&run.0, &original_reader.0, "reader", current)
            .await;
    }
    observe(9, observing(current)).await;
    assert!(
        tokio::time::timeout(
            Duration::from_millis(20),
            futures_util::StreamExt::next(&mut subscription)
        )
        .await
        .is_err()
    );
    if arrival == Arrival::Immediate {
        // Ordinary resolved Operator seats also allow the same conversation
        // in two Teams, matching the pending-window scenario above.
        create("second-resolved-team", "second-resolved")
            .await
            .error_for_status()
            .unwrap();
    }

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

async fn waiting_message(fixture: &Fixture, run: &RunId, member: &MemberId) -> String {
    let body = b"Wait with the original body";
    let digest = digest("Wait with the original body");
    let intent = Intent::MessageWrite(digest);
    let prepared = fixture
        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
        .body(
            encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: run.0.clone(),
                pane_id: "lead".into(),
                session_id: "lead-session".into(),
                payload_digest: intent.payload_digest().to_vec(),
                message_write: PrepareTeamMessage {
                    destination: Some(Destination::OwnMemberId(member.0.clone())),
                    body_sha256: digest.to_vec(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let proof = prepared.headers()[FORMATION_PREPARATION_HEADER].clone();
    let prepared: PrepareFormationEntryResponse =
        decode_proto(&prepared.bytes().await.unwrap()).unwrap();
    let response = fixture
        .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
        .header(FORMATION_PREPARATION_HEADER, proof)
        .body(
            encode_proto(&ExecuteFormationEntryRequest {
                command: Some(Command::SubmitMessage(Box::new(SubmitTeamMessage {
                    command_id: prepared.message_command_id,
                    body: body.to_vec(),
                    ..Default::default()
                }))),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let response: ExecuteFormationEntryResponse =
        decode_proto(&response.bytes().await.unwrap()).unwrap();
    let Some(execute_formation_entry_response::Result::Message(message)) = response.result else {
        panic!("expected a Message");
    };
    let Some(team_message_response::Result::Recorded(receipt)) = message.result else {
        panic!("expected a recorded Message");
    };
    assert_eq!(receipt.notice_state, "awaiting_first_turn");
    receipt.message_id
}
