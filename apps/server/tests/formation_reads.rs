use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{Extension, http::StatusCode};
use azami_application::{
    DeliveryCommand, DeliveryReceiptEvidence, InitialSeating, RunCommand, RunLifecycle,
    RunPrincipal, SeatingCommand,
};
use azami_formation::{
    DeliveryHookEvidence, DeliveryId, FormationDefinition, MemberId, ReportId, ReportKind, RoleId,
    RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange, Task,
    TaskId,
};
use azami_protocol::azami::v1::{
    ListAssignmentReportsRequest, ListAssignmentReportsResponse, ReadInboxRequest,
    ReadInboxResponse, ReadRunStatusRequest, ReadRunStatusResponse, ReceiptSource, ReceiptStage,
};
use azami_server::formation_reads;
use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};
use connectrpc::ProtoCodec;
use tokio::net::TcpListener;

/// Stop a hung test. A correct run finishes long before this. The limit stays below the
/// product's 30-second sweep, which could otherwise stand in for a lost signal.
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(20);

#[tokio::test]
async fn serves_committed_formation_reads_at_the_authenticated_boundary() {
    let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = Arc::new(RunLifecycle::new(Arc::clone(&storage)));
    let run = RunId("run".into());
    let role = RoleId("lead".into());
    let member = MemberId("member".into());
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    lifecycle
        .start_named_with_admission(
            &SeatingCommand {
                run: &run,
                command_id: "start",
                occurred_at: 0,
                actor: &actor,
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                    )
                    .unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding: binding.clone(),
                }],
            },
            azami_formation::TeamName::parse("formation-read-fixture").unwrap(),
            None,
            azami_storage::SeatingAdmission::new(|_| true),
        )
        .await
        .unwrap();
    let principal = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role: role.clone(),
        binding: binding.clone(),
    };
    let stale_member = RunPrincipal {
        placement_event: None,
        run: run.clone(),
        member: member.clone(),
        role,
        binding: SeatBinding {
            window_id: None,
            session_id: "stale-session".into(),
            ..binding.clone()
        },
    };
    let assignment_id = TaskId("task".into());
    let create_task = RunCommand {
        run: &run,
        command_id: "assign-once",
        occurred_at: 1,
    };
    lifecycle
        .create_task(
            &create_task,
            &principal,
            Task {
                id: assignment_id.clone(),
                member: member.clone(),
                summary: "Check the boundary".into(),
                touching: vec![],
                acceptance: vec!["Replays recorded work".into()],
            },
        )
        .await
        .unwrap();
    let legacy = lifecycle
        .report_with_notification(
            &RunCommand {
                command_id: "legacy",
                occurred_at: 2,
                ..create_task
            },
            &principal,
            &assignment_id,
            ReportId("legacy".into()),
            ReportKind::Progress,
            "Fixture report",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();
    lifecycle
        .report_with_notification(
            &RunCommand {
                command_id: "report",
                occurred_at: i64::try_from(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_millis(),
                )
                .unwrap(),
                ..create_task
            },
            &principal,
            &assignment_id,
            ReportId("result".into()),
            ReportKind::Result,
            "Retained fixture body",
        )
        .await
        .map(|(result, _)| result)
        .unwrap();

    let router = axum::Router::new()
        .nest(
            "/member",
            formation_reads::router(Arc::clone(&lifecycle)).layer(Extension(principal.clone())),
        )
        .nest(
            "/stale-member",
            formation_reads::router(Arc::clone(&lifecycle)).layer(Extension(stale_member)),
        )
        .nest(
            "/untrusted",
            formation_reads::router(Arc::clone(&lifecycle)),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(HANG_GUARD)
        .build()
        .unwrap();
    let read = |caller: &str, rpc: &str, body: Vec<u8>| {
        client
            .post(format!("{origin}/{caller}/azami.v1.FormationService/{rpc}"))
            .header("Content-Type", ProtoCodec::content_type())
            .header("Connect-Protocol-Version", "1")
            .body(body)
            .send()
    };
    let directory_request =
        ProtoCodec::encode(&azami_protocol::azami::v1::ListActiveTeamsRequest::default()).unwrap();
    let response = read("member", "ListActiveTeams", directory_request.to_vec())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let page: azami_protocol::azami::v1::ListActiveTeamsResponse =
        ProtoCodec::decode(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(page.teams.len(), 1);
    assert_eq!(page.teams[0].team_id, "run");
    assert_eq!(page.teams[0].coordinator_node_id.as_deref(), Some("node"));
    assert_eq!(
        page.teams[0].team_name.as_deref(),
        Some("formation-read-fixture")
    );
    assert!(page.teams[0].formation_display_name.is_none());
    assert!(page.teams[0].coordinator_node_name.is_none());
    for (caller, status) in [
        ("stale-member", StatusCode::FORBIDDEN),
        ("untrusted", StatusCode::UNAUTHORIZED),
    ] {
        assert_eq!(
            read(caller, "ListActiveTeams", directory_request.to_vec())
                .await
                .unwrap()
                .status(),
            status
        );
    }
    let status_request = ProtoCodec::encode(&ReadRunStatusRequest {
        run_id: "run".into(),
        ..ReadRunStatusRequest::default()
    })
    .unwrap()
    .to_vec();
    let status = read("member", "ReadRunStatus", status_request.clone())
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status: ReadRunStatusResponse = ProtoCodec::decode(&status.bytes().await.unwrap()).unwrap();
    assert_eq!(status.member_overview.scope, "run");
    assert_eq!(status.member_overview.members.len(), 1);
    assert_eq!(status.member_overview.members[0].member_id, "member");
    assert_eq!(status.member_overview.members[0].open_tasks.len(), 1);
    assert_eq!(status.formation_id, "team");
    assert_eq!(status.open_assignments, 1);
    assert!(status.delivery_receipts.is_empty());

    for (request, expected_status, expected_code, expected_message) in [
        (
            ReadRunStatusRequest {
                team_name: Some("formation-read-fixture".into()),
                ..ReadRunStatusRequest::default()
            },
            StatusCode::FORBIDDEN,
            "permission_denied",
            "Formation read is not authorized",
        ),
        (
            ReadRunStatusRequest {
                run_id: "run".into(),
                team_name: Some("formation-read-fixture".into()),
                ..ReadRunStatusRequest::default()
            },
            StatusCode::BAD_REQUEST,
            "invalid_argument",
            "invalid_arguments",
        ),
        (
            ReadRunStatusRequest {
                team_name: Some("INVALID NAME".into()),
                ..ReadRunStatusRequest::default()
            },
            StatusCode::BAD_REQUEST,
            "invalid_argument",
            "invalid_arguments",
        ),
    ] {
        let payload = ProtoCodec::encode(&request).unwrap().to_vec();
        let response = read("member", "ReadRunStatus", payload).await.unwrap();
        assert_eq!(response.status(), expected_status);
        let error: serde_json::Value =
            serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(error["code"], expected_code);
        assert_eq!(error["message"], expected_message);
    }

    let recipient_request = |team: &str| {
        ProtoCodec::encode(&ReadRunStatusRequest {
            run_id: team.into(),
            message_recipients_only: true,
            ..Default::default()
        })
        .unwrap()
        .to_vec()
    };
    let recipients = read("member", "ReadRunStatus", recipient_request("run"))
        .await
        .unwrap();
    assert_eq!(recipients.status(), StatusCode::OK);
    let recipients: ReadRunStatusResponse =
        ProtoCodec::decode(&recipients.bytes().await.unwrap()).unwrap();
    assert_eq!(
        recipients,
        ReadRunStatusResponse {
            run_id: "run".into(),
            message_recipients: Some(azami_protocol::azami::v1::MessageRecipients {
                member_ids: vec!["member".into()],
                recipients: vec![azami_protocol::azami::v1::MessageRecipient {
                    member_id: "member".into(),
                    role_id: "lead".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .into(),
            ..Default::default()
        }
    );
    for (caller, team, code) in [
        ("member", "elsewhere", StatusCode::FORBIDDEN),
        ("stale-member", "run", StatusCode::FORBIDDEN),
        ("untrusted", "run", StatusCode::UNAUTHORIZED),
    ] {
        let response = read(caller, "ReadRunStatus", recipient_request(team))
            .await
            .unwrap();
        assert_eq!(response.status(), code, "{caller} {team}");
    }
    let inbox_request = |run_id: &str, member_id: &str, cursor: Option<String>| {
        ProtoCodec::encode(&ReadInboxRequest {
            run_id: run_id.into(),
            member_id: member_id.into(),
            cursor,
            ..ReadInboxRequest::default()
        })
        .unwrap()
        .to_vec()
    };
    let inbox = read("member", "ReadInbox", inbox_request("run", "member", None))
        .await
        .unwrap();
    assert_eq!(inbox.status(), StatusCode::OK);
    let inbox: ReadInboxResponse = ProtoCodec::decode(&inbox.bytes().await.unwrap()).unwrap();
    assert_eq!(inbox.entries[0].command_id.as_deref(), Some("assign-once"));
    assert_eq!(inbox.entries.len(), 1);
    assert!(inbox.entries[0].delivery_receipts.is_empty());
    assert_eq!(inbox.next_after, None);

    let delivery = DeliveryId("delivery-task".into());
    for (event_id, transition) in [
        (
            delivery.0.as_str(),
            RunTransition::RegisterDelivery {
                delivery: delivery.clone(),
                task: assignment_id.clone(),
                destination: binding.clone(),
            },
        ),
        (
            "offer-task",
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: delivery.clone(),
                generation: "generation".into(),
                previous_generation: None,
            },
        ),
    ] {
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: event_id.into(),
                occurred_at: 4,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(binding.node_id.clone()),
                command_id: Some(event_id.into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition,
                },
            }])
            .await
            .unwrap();
    }
    let read_receipts = async || {
        let status = read("member", "ReadRunStatus", status_request.clone())
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let status: ReadRunStatusResponse =
            ProtoCodec::decode(&status.bytes().await.unwrap()).unwrap();
        let inbox = read("member", "ReadInbox", inbox_request("run", "member", None))
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let inbox: ReadInboxResponse = ProtoCodec::decode(&inbox.bytes().await.unwrap()).unwrap();
        assert_eq!(inbox.entries.len(), 1 + status.pending_deliveries as usize);
        assert_eq!(inbox.entries[0].command_id.as_deref(), Some("assign-once"));
        assert_eq!(inbox.entries[0].delivery_receipts, status.delivery_receipts);
        if status.pending_deliveries == 1 {
            let pending = &inbox.entries[1];
            assert_eq!(
                pending.pending_delivery.delivery_id,
                status.latest_pending_delivery.delivery_id,
            );
            assert!(pending.delivery_receipts.is_empty());
        }
        status
    };
    let pending = read_receipts().await;
    assert!(pending.delivery_receipts.is_empty());
    assert_eq!(pending.pending_deliveries, 1);
    assert_eq!(pending.latest_pending_delivery.delivery_id, delivery.0);

    let receipt_command = |command_id, occurred_at| DeliveryCommand {
        command_id,
        delivery: &delivery,
        occurred_at,
    };
    let hook = DeliveryHookEvidence {
        session_id: binding.session_id.clone(),
        token_digest: [7; 32],
    };
    let bind = lifecycle
        .bind_delivery_session_with_credential(
            (&binding.node_id, None),
            &receipt_command("bind", 1_200),
            azami_formation::DeliveryBindEvidence::native(
                hook.clone(),
                Some("native-session".into()),
            ),
            false,
            Some("generation"),
            || Ok(()),
        )
        .await
        .unwrap();
    storage
        .append_delivery_input_with_credential(
            &delivery,
            &binding.node_id,
            azami_formation::DeliveryInputBinding {
                generation: "generation",
                expected_session_id: &binding.session_id,
                bind_event_id: &bind,
            },
            (500, 500),
            None,
            {
                let confirm = || Ok(());
                move |_| confirm()
            },
        )
        .await
        .map(|admission| admission.map(|admission| admission.event_id))
        .unwrap()
        .unwrap();
    let event_id = lifecycle
        .record_delivery_receipt_with_credential(
            (&binding.node_id, None),
            &receipt_command("worker-received", 1_234),
            Some(1_005),
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    let partial = read_receipts().await;
    assert_eq!(partial.pending_deliveries, 0);
    assert_eq!(partial.deferred_deliveries, 0);
    let [receipt] = partial.delivery_receipts.as_slice() else {
        panic!("only the Worker receipt has been recorded");
    };
    assert_eq!(receipt.delivery_id, delivery.0);
    assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::Received));
    assert_eq!(receipt.source.as_known(), Some(ReceiptSource::Worker));
    assert_eq!(receipt.event_id, event_id);
    assert_eq!(
        (receipt.source_at.seconds, receipt.source_at.nanos),
        (1, 5_000_000)
    );
    assert_eq!(
        (receipt.occurred_at.seconds, receipt.occurred_at.nanos),
        (1, 234_000_000)
    );

    lifecycle
        .record_delivery_receipt_with_credential(
            (&binding.node_id, None),
            &receipt_command("hook-started", 1_400),
            None,
            DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
                session_id: "native-session".into(),
                ..hook
            }),
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    let complete = read_receipts().await;
    assert_eq!(complete.pending_deliveries, 0);
    assert_eq!(complete.deferred_deliveries, 0);
    assert_eq!(complete.delivery_receipts.len(), 2);
    assert_eq!(complete.delivery_receipts[0], *receipt);
    let hook_receipt = &complete.delivery_receipts[1];
    assert_eq!(hook_receipt.delivery_id, delivery.0);
    assert_eq!(
        hook_receipt.stage.as_known(),
        Some(ReceiptStage::TurnStarted)
    );
    assert_eq!(
        hook_receipt.source.as_known(),
        Some(ReceiptSource::AgentHook)
    );
    assert!(hook_receipt.source_at.as_option().is_none());

    let report_request = |token: String| {
        ProtoCodec::encode(&ListAssignmentReportsRequest {
            run_id: "run".into(),
            assignment_id: "task".into(),
            page_size: 1,
            page_token: token,
            ..ListAssignmentReportsRequest::default()
        })
        .unwrap()
        .to_vec()
    };
    let first = read(
        "member",
        "ListAssignmentReports",
        report_request(String::new()),
    )
    .await
    .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let first: ListAssignmentReportsResponse =
        ProtoCodec::decode(&first.bytes().await.unwrap()).unwrap();
    assert_eq!(first.reports[0].report_id, "legacy");
    assert_eq!(first.reports[0].body, None);
    assert_eq!(first.next_page_token, legacy.sequences[0].to_string());
    let second = read(
        "member",
        "ListAssignmentReports",
        report_request(first.next_page_token),
    )
    .await
    .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let second: ListAssignmentReportsResponse =
        ProtoCodec::decode(&second.bytes().await.unwrap()).unwrap();
    assert_eq!(
        second.reports[0].body.as_deref(),
        Some("Retained fixture body")
    );
    assert!(second.next_page_token.is_empty());
    for (caller, rpc, payload, code) in [
        (
            "stale-member",
            "ReadRunStatus",
            status_request.clone(),
            StatusCode::FORBIDDEN,
        ),
        (
            "untrusted",
            "ReadRunStatus",
            status_request.clone(),
            StatusCode::UNAUTHORIZED,
        ),
        (
            "member",
            "ReadInbox",
            inbox_request("run", "another", None),
            StatusCode::FORBIDDEN,
        ),
        (
            "member",
            "ReadInbox",
            inbox_request("elsewhere", "member", None),
            StatusCode::FORBIDDEN,
        ),
    ] {
        assert_eq!(read(caller, rpc, payload).await.unwrap().status(), code);
    }
    const INBOX_PAGE_LIMIT: usize = 50;
    for index in 1..=INBOX_PAGE_LIMIT {
        let id = TaskId(format!("task-{index}"));
        let command = RunCommand {
            command_id: &id.0,
            occurred_at: 1_450,
            ..create_task
        };
        let task = Task {
            id: id.clone(),
            member: member.clone(),
            summary: "Page a committed Assignment".into(),
            touching: vec![],
            acceptance: vec!["Read the inbox".into()],
        };
        lifecycle
            .create_task(&command, &principal, task)
            .await
            .unwrap();
        let result_id = format!("result-{}", id.0);
        lifecycle
            .report_with_notification(
                &RunCommand {
                    command_id: &result_id,
                    ..command
                },
                &principal,
                &id,
                ReportId(result_id.clone()),
                ReportKind::Result,
                "Fixture report",
            )
            .await
            .map(|(result, _)| result)
            .unwrap();
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: format!("close-{}", id.0),
                occurred_at: 1_450,
                source_at: None,
                actor: LedgerActor {
                    member: Some(member.clone()),
                    ..LedgerActor::default()
                },
                node_id: None,
                command_id: Some(format!("close-{}", id.0)),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::CloseTask {
                        by: member.clone(),
                        task: id,
                    },
                },
            }])
            .await
            .unwrap();
    }

    let mut cursor = None;
    let mut previous_sequence = 0;
    for indices in [0..INBOX_PAGE_LIMIT, INBOX_PAGE_LIMIT..INBOX_PAGE_LIMIT + 1] {
        let response = read(
            "member",
            "ReadInbox",
            inbox_request("run", "member", cursor),
        )
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let page: ReadInboxResponse = ProtoCodec::decode(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(page.entries.len(), indices.len());
        for (index, entry) in indices.zip(&page.entries) {
            let expected_id = if index == 0 {
                "task".to_owned()
            } else {
                format!("task-{index}")
            };
            assert_eq!(entry.assignment_id, expected_id);
            if index == 0 {
                assert_eq!(entry.delivery_receipts, complete.delivery_receipts);
            } else {
                assert!(entry.delivery_receipts.is_empty());
            }
            assert!(entry.sequence > previous_sequence);
            previous_sequence = entry.sequence;
        }
        assert_eq!(
            page.next_after,
            (page.entries.len() == INBOX_PAGE_LIMIT).then_some(previous_sequence)
        );
        assert!(page.scoped_cursors);
        if page.next_after.is_some() {
            assert_eq!(page.next_cursor, page.entries.last().unwrap().cursor);
            assert!(page.next_cursor.is_some());
        }
        cursor = page.next_cursor;
    }

    let late_delivery = DeliveryId("delivery-late".into());
    for (event_id, transition) in [
        (
            late_delivery.0.as_str(),
            RunTransition::RegisterDelivery {
                delivery: late_delivery.clone(),
                task: assignment_id.clone(),
                destination: binding.clone(),
            },
        ),
        (
            "offer-late-delivery",
            RunTransition::ReserveFencedDeliveryOffer {
                delivery: late_delivery.clone(),
                generation: "generation".into(),
                previous_generation: None,
            },
        ),
    ] {
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: event_id.into(),
                occurred_at: 1_490,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(binding.node_id.clone()),
                command_id: Some(event_id.into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition,
                },
            }])
            .await
            .unwrap();
    }
    storage
        .append_run_command(&[NewLedgerEvent {
            event_id: "close-task".into(),
            occurred_at: 1_500,
            source_at: None,
            actor: LedgerActor {
                member: Some(member.clone()),
                ..LedgerActor::default()
            },
            node_id: None,
            command_id: Some("close-task".into()),
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::CloseTask {
                    by: member,
                    task: assignment_id,
                },
            },
        }])
        .await
        .unwrap();
    lifecycle
        .end_with_entry(
            &RunCommand {
                command_id: "end",
                occurred_at: 1_600,
                ..create_task
            },
            &principal,
            None,
            None,
        )
        .await
        .unwrap();
    for (rpc, payload) in [
        ("ReadRunStatus", status_request.clone()),
        ("ReadRunStatus", recipient_request("run")),
        ("ReadInbox", inbox_request("run", "member", None)),
        ("ListAssignmentReports", report_request(String::new())),
    ] {
        let response = read("member", rpc, payload).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{rpc}");
    }

    lifecycle
        .record_delivery_receipt_with_credential(
            (&binding.node_id, None),
            &DeliveryCommand {
                command_id: "late-worker-received",
                delivery: &late_delivery,
                occurred_at: 1_700,
            },
            None,
            DeliveryReceiptEvidence::PaneHandoff,
            None,
            || Ok(()),
        )
        .await
        .unwrap();
    let ended = read("member", "ReadRunStatus", status_request)
        .await
        .unwrap();
    assert_eq!(ended.status(), StatusCode::OK);
    let ended: ReadRunStatusResponse = ProtoCodec::decode(&ended.bytes().await.unwrap()).unwrap();
    assert!(ended.ended);
    assert_eq!(ended.member_overview.scope, "none");
    assert_eq!(ended.delivery_receipts.len(), 1);
    assert!(ended.delivery_receipts[0].after_run_end);
    task.abort();
}

#[tokio::test]
async fn team_directory_includes_coordinator_node_names() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    check_team_directory_node_names(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL server"]
async fn postgres_team_directory_includes_coordinator_node_names() {
    let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
    check_team_directory_node_names(fixture.url()).await;
}

async fn check_team_directory_node_names(database_url: &str) {
    use azami_protocol::azami::v1::{ListActiveTeamsRequest, ListActiveTeamsResponse};
    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let lifecycle = Arc::new(RunLifecycle::new(Arc::clone(&storage)));
    let actors = [
        ("first-team", "first-node", Some("First workstation")),
        ("second-team", "second-node", Some("Second workstation")),
        ("third-team", "unnamed-node", None),
    ];
    let origin = "https://server.example";
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    for ((team, node, label), digest) in actors.into_iter().zip([[91; 32], [92; 32], [93; 32]]) {
        azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &digest)
            .await
            .unwrap();
        storage
            .set_worker_display_name(node, origin, &digest, label)
            .await
            .unwrap();
        lifecycle
            .start_named_with_admission(&SeatingCommand {
                    run: &RunId(team.into()),
                    command_id: team,
                    occurred_at: 0,
                    actor: &actor,
                }, InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                        )
                        .unwrap(),
                        definition_digest: "fixture-digest".into(),
                        azami_version: "0.0.2".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: RoleId("lead".into()),
                        member: MemberId("lead".into()),
                        binding: SeatBinding {
                            node_id: node.into(),
                            pane_id: "pane".into(),
                            session_id: "session".into(),
                            window_id: None,
                        },
                    }],
                }, azami_formation::TeamName::parse(team).unwrap(), None, azami_storage::SeatingAdmission::new(|_| true))
            .await
            .unwrap();
    }
    let router = formation_reads::router(lifecycle).layer(Extension(RunPrincipal {
        run: RunId("first-team".into()),
        member: MemberId("lead".into()),
        role: RoleId("lead".into()),
        binding: SeatBinding {
            node_id: "first-node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
            window_id: None,
        },
        placement_event: None,
    }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let response = reqwest::Client::builder()
        .no_proxy()
        .timeout(HANG_GUARD)
        .build()
        .unwrap()
        .post(format!(
            "{origin}/azami.v1.FormationService/ListActiveTeams"
        ))
        .header("Content-Type", ProtoCodec::content_type())
        .header("Connect-Protocol-Version", "1")
        .body(
            ProtoCodec::encode(&ListActiveTeamsRequest::default())
                .unwrap()
                .to_vec(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let page: ListActiveTeamsResponse =
        ProtoCodec::decode(&response.bytes().await.unwrap()).unwrap();
    server.abort();
    assert_eq!(page.teams.len(), actors.len());
    for (team, node, name) in actors {
        let row = page.teams.iter().find(|row| row.team_id == team).unwrap();
        assert_eq!(row.coordinator_node_id.as_deref(), Some(node), "{team}");
        assert_eq!(row.coordinator_node_name.as_deref(), name, "{team}");
    }
}
