use std::sync::Arc;
use std::time::Duration;

use axum::{Extension, http::StatusCode};
use azami_application::{InitialSeating, RunCommand, RunLifecycle, RunPrincipal, SeatingCommand};
use azami_formation::{
    Assignment, AssignmentId, FormationDefinition, MemberId, ReportId, ReportKind, RoleId,
    RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
};
use azami_protocol::azami::v1::{
    ListAssignmentReportsRequest, ListAssignmentReportsResponse, ReadInboxRequest,
    ReadInboxResponse, ReadRunStatusRequest, ReadRunStatusResponse,
};
use azami_server::formation_reads;
use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};
use connectrpc::ProtoCodec;
use tokio::net::TcpListener;

#[tokio::test]
async fn serves_committed_formation_reads_at_the_authenticated_boundary() {
    let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
    let lifecycle = Arc::new(RunLifecycle::new(Arc::clone(&storage)));
    let run = RunId("run".into());
    let role = RoleId("lead".into());
    let member = MemberId("member".into());
    let binding = SeatBinding {
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    lifecycle
        .start_with_seating(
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
            |_| true,
        )
        .await
        .unwrap();
    let principal = RunPrincipal::Member {
        run: run.clone(),
        member: member.clone(),
        role,
        binding,
    };
    let assignment_id = AssignmentId("task".into());
    let assign = RunCommand {
        run: &run,
        command_id: "assign-once",
        occurred_at: 1,
    };
    lifecycle
        .assign(
            &assign,
            &principal,
            Assignment {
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
        .report(
            &RunCommand {
                command_id: "legacy",
                occurred_at: 2,
                ..assign
            },
            &principal,
            &assignment_id,
            ReportId("legacy".into()),
            ReportKind::Progress,
        )
        .await
        .unwrap();
    lifecycle
        .report_with_body(
            &RunCommand {
                command_id: "report",
                occurred_at: 3,
                ..assign
            },
            &principal,
            &assignment_id,
            ReportId("result".into()),
            ReportKind::Result,
            "Retained fixture body",
        )
        .await
        .unwrap();

    let router = axum::Router::new()
        .nest(
            "/member",
            formation_reads::router(Arc::clone(&lifecycle)).layer(Extension(principal)),
        )
        .nest(
            "/operator",
            formation_reads::router(Arc::clone(&lifecycle))
                .layer(Extension(RunPrincipal::deployment_operator())),
        )
        .nest(
            "/worker",
            formation_reads::router(Arc::clone(&lifecycle)).layer(Extension(RunPrincipal::Worker)),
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
        .timeout(Duration::from_secs(2))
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
    let status_request = ProtoCodec::encode(&ReadRunStatusRequest {
        run_id: "run".into(),
        ..ReadRunStatusRequest::default()
    })
    .unwrap()
    .to_vec();
    let status = read("operator", "ReadRunStatus", status_request.clone())
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    let status: ReadRunStatusResponse = ProtoCodec::decode(&status.bytes().await.unwrap()).unwrap();
    assert_eq!(status.formation_id, "team");
    assert_eq!(status.open_assignments, 1);
    let inbox_request = |run_id: &str, member_id: &str| {
        ProtoCodec::encode(&ReadInboxRequest {
            run_id: run_id.into(),
            member_id: member_id.into(),
            ..ReadInboxRequest::default()
        })
        .unwrap()
        .to_vec()
    };
    let inbox = read("member", "ReadInbox", inbox_request("run", "member"))
        .await
        .unwrap();
    assert_eq!(inbox.status(), StatusCode::OK);
    let inbox: ReadInboxResponse = ProtoCodec::decode(&inbox.bytes().await.unwrap()).unwrap();
    assert_eq!(inbox.entries[0].command_id.as_deref(), Some("assign-once"));
    assert!(inbox.entries[0].delivery_receipts.is_empty());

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
        "operator",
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
            "worker",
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
            inbox_request("run", "another"),
            StatusCode::FORBIDDEN,
        ),
        (
            "member",
            "ReadInbox",
            inbox_request("elsewhere", "member"),
            StatusCode::FORBIDDEN,
        ),
    ] {
        assert_eq!(read(caller, rpc, payload).await.unwrap().status(), code);
    }
    storage
        .append_run_event(&NewLedgerEvent {
            event_id: "close-task".into(),
            occurred_at: 4,
            source_at: None,
            actor: LedgerActor {
                member: Some(member.clone()),
                ..LedgerActor::default()
            },
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: run.clone(),
                transition: RunTransition::CloseAssignment {
                    by: member,
                    assignment: assignment_id,
                },
            },
        })
        .await
        .unwrap();
    lifecycle
        .end(
            &RunCommand {
                command_id: "end",
                occurred_at: 5,
                ..assign
            },
            &RunPrincipal::deployment_operator(),
        )
        .await
        .unwrap();
    for (rpc, payload) in [
        ("ReadRunStatus", status_request),
        ("ReadInbox", inbox_request("run", "member")),
        ("ListAssignmentReports", report_request(String::new())),
    ] {
        let response = read("member", rpc, payload).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{rpc}");
    }
    let ended = read(
        "operator",
        "ReadRunStatus",
        ProtoCodec::encode(&ReadRunStatusRequest {
            run_id: "run".into(),
            ..ReadRunStatusRequest::default()
        })
        .unwrap()
        .to_vec(),
    )
    .await
    .unwrap();
    assert_eq!(ended.status(), StatusCode::OK);
    let ended: ReadRunStatusResponse = ProtoCodec::decode(&ended.bytes().await.unwrap()).unwrap();
    assert!(ended.ended);
    task.abort();
}
