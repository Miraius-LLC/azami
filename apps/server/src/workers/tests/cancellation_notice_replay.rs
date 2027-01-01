use super::*;
use azami_application::{InitialSeating, RunCommand, RunLifecycle, SeatingCommand};
use azami_formation::{
    FormationDefinition, MemberId, RoleId, RunStart, RunTransition, SeatingActor, SeatingChange,
    Task, TaskId,
};
use azami_protocol::{
    FORMATION_PREPARATION_HEADER,
    azami::v1::{
        ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, ObservationSnapshot,
        PrepareFormationEntryRequest, ReadRunStatusRequest, execute_formation_entry_response,
    },
    formation_entry::Intent,
};

#[tokio::test]
async fn sqlite_cancellation_notice_replay_preserves_member_show() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("ledger.db");
    cancellation_notice_replay(&format!("sqlite://{}?mode=rwc", file.display())).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_cancellation_notice_replay_preserves_member_show() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    cancellation_notice_replay(url).await;
}

async fn cancellation_notice_replay(url: &str) {
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let reader = storage.register_ledger_reader().await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let bearer = "cancellation-notice-replay-fixture";
    let node = "cancellation-notice-replay-worker";
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, &origin, &digest(bearer))
        .await
        .unwrap();
    let run = RunId("run:cancellation-notice-replay".into());
    let role = RoleId("lead".into());
    let member = MemberId("lead".into());
    let waiting = MemberId("waiting".into());
    let binding = SeatBinding {
        node_id: node.into(),
        pane_id: "lead-pane".into(),
        session_id: "lead-session".into(),
        window_id: None,
    };
    let destination = SeatBinding {
        pane_id: "waiting-pane".into(),
        session_id: String::new(),
        window_id: Some("waiting-window".into()),
        ..binding.clone()
    };
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    lifecycle.start_with_seating(
        &SeatingCommand {
            run: &run,
            actor: &SeatingActor::Operator { operator_id: "operator".into() },
            command_id: "start-replay-team",
            occurred_at: 1,
        },
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'waiting'\n",
                ).unwrap(),
                definition_digest: "fixture".into(),
                azami_version: "0.0.3".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            },
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: vec![
                SeatingChange::Add { role: role.clone(), member: member.clone(), binding: binding.clone() },
                SeatingChange::Add { role: RoleId("waiting".into()), member: waiting.clone(), binding: destination.clone() },
            ],
        },
        |_| true,
    ).await.unwrap();
    let principal = RunPrincipal::Member {
        placement_event: None,
        run: run.clone(),
        role,
        member,
        binding: binding.clone(),
    };
    for index in 0..2 {
        lifecycle
            .create_task(
                &RunCommand {
                    run: &run,
                    command_id: &format!("issue-replay-{index}"),
                    occurred_at: 2,
                },
                &principal,
                Task {
                    id: TaskId(format!("task:replay-{index}")),
                    member: waiting.clone(),
                    summary: "Work for the waiting seat".into(),
                    touching: vec![],
                    acceptance: vec!["Keep the Task record after cancellation".into()],
                },
            )
            .await
            .unwrap();
    }
    let cancel = async |index| {
        lifecycle
            .cancel_task_with_entry(
                &RunCommand {
                    run: &run,
                    command_id: &format!("cancel-replay-{index}"),
                    occurred_at: 3,
                },
                &principal,
                TaskId(format!("task:replay-{index}")),
                "Cancelled before conversation start".into(),
                None,
            )
            .await
    };
    let mut projection = cancel(0).await.unwrap().projection;
    let waiting_notice = projection.cancellation_notice_summaries().remove(0);
    let bind = azami_formation::RunEvent {
        run: run.clone(),
        transition: RunTransition::BindDeliverySession {
            delivery: azami_formation::DeliveryId(waiting_notice.delivery_id),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: String::new(),
                token_digest: [7; 32],
                native_session_id: Some("native".into()),
            },
        },
    };
    assert!(projection.apply(&bind).is_err());
    let second_cancellation = cancel(1).await;
    let events = storage.read_run_events(&run).await.unwrap();
    let notices = events
        .iter()
        .filter_map(|event| match &event.entry.event.transition {
            RunTransition::RegisterCancellationNotice { destination, .. } => Some(destination),
            _ => None,
        })
        .collect::<Vec<_>>();
    reader.retire().await.unwrap();

    // Reopen the database so the commands cannot use the writer's cached projection.
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    let _reader = storage.register_ledger_reader().await.unwrap();
    let transport = Arc::new(WorkerTransport::new(
        storage,
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes {
            client: None,
            worker: None,
        },
    ));
    transport.connections.connect(
        node,
        "replay",
        WorkerResources::default(),
        vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
    );
    transport
        .connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: "replay".into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    ObservationSnapshot {
                        panes: vec![ObservedPane {
                            pane_id: binding.pane_id.clone(),
                            session: ObservedSession {
                                session_id: binding.session_id.clone(),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();
    let router = transport.router(false);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    let unary = |method| {
        client
            .post(format!("{origin}/azami.v1.WorkerService/{method}"))
            .bearer_auth(bearer)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    for team_id in ["", run.0.as_str()] {
        let intent = Intent::MemberShow;
        let prepared = unary("PrepareFormationEntry")
            .body(
                connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team_id.into(),
                    pane_id: binding.pane_id.clone(),
                    session_id: binding.session_id.clone(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        let status = prepared.status();
        if !status.is_success() {
            panic!(
                "Member show Prepare failed: {status} {}",
                prepared.text().await.unwrap()
            );
        }
        let response = unary("ExecuteFormationEntry")
            .header(
                FORMATION_PREPARATION_HEADER,
                prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
            )
            .body(
                connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(
                        ReadRunStatusRequest {
                            run_id: team_id.into(),
                            ..Default::default()
                        }
                        .into(),
                    ),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        let response = response.error_for_status().unwrap();
        let response: ExecuteFormationEntryResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        let Some(execute_formation_entry_response::Result::Statuses(statuses)) = response.result
        else {
            panic!("Member show did not return Team status");
        };
        assert_eq!(statuses.contexts.len(), 1);
        assert_eq!(statuses.contexts[0].run_id, run.0);
    }
    server.abort();
    second_cancellation.unwrap();
    assert_eq!(notices.len(), 2);
    assert!(notices.iter().all(|notice| {
        notice.as_ref()
            == Some(&SeatBinding {
                window_id: None,
                ..destination.clone()
            })
    }));
}
