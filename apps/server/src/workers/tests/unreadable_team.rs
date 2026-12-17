use super::*;
use azami_application::{InitialSeating, RunCommand, SeatingCommand};
use azami_formation::{
    FormationDefinition, ReportId, ReportKind, RunStart, SeatingActor, SeatingChange, Task, TaskId,
};
use azami_protocol::azami::v1::{CloseAssignmentRequest, ObservationSnapshot};

#[tokio::test]
async fn unreadable_team_does_not_interrupt_worker_delivery_or_close() {
    isolate_unreadable_team("sqlite://:memory:").await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_unreadable_team_does_not_interrupt_worker_delivery_or_close() {
    let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    isolate_unreadable_team(&url).await;
}

async fn isolate_unreadable_team(database_url: &str) {
    let storage = Arc::new(Storage::connect(database_url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let hashes = crate::config::TokenHashes {
        client: None,
        worker: None,
    };
    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None, None).unwrap(),
        hashes,
    ));
    let node = "unreadable-team-worker";
    let origin = "https://worker.example";
    let credential = digest("unreadable-team-fixture");
    assert!(
        storage
            .create_worker_pairing(node, origin, &[37; 32], Duration::from_secs(30))
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(origin, &[37; 32], &credential)
            .await
            .unwrap(),
        WorkerPairingOutcome::Enrolled(node.into())
    );
    let broken = RunId("run:unreadable-aaa".into());
    let healthy = RunId("run:unreadable-zzz".into());
    let role = RoleId("lead".into());
    let member = MemberId("lead".into());
    let binding = SeatBinding {
        node_id: node.into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    for (run, id, pane) in [
        (&broken, "broken", "other-pane"),
        (&healthy, "healthy", "pane"),
    ] {
        let binding = SeatBinding {
            pane_id: pane.into(),
            ..binding.clone()
        };
        transport.lifecycle.start_with_seating(
            &SeatingCommand { run, actor: &SeatingActor::Operator { operator_id: "operator".into() }, command_id: id, occurred_at: 1 },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml("version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n").unwrap(),
                    definition_digest: "fixture".into(), azami_version: "0.0.3".into(), policy_version: "1".into(), enrolled_create: None,
                },
                operator_id: "operator".into(), communication_tag: None, source_run: None,
                seats: vec![SeatingChange::Add { role: role.clone(), member: member.clone(), binding: binding.clone() }],
            },
            |_| true,
        ).await.unwrap();
        let principal = RunPrincipal::Member {
            placement_event: None,
            run: run.clone(),
            member: member.clone(),
            role: role.clone(),
            binding,
        };
        let task = TaskId(format!("task:{id}"));
        transport
            .lifecycle
            .create_task_with_fenced_delivery(
                &RunCommand {
                    run,
                    command_id: &format!("deliver-{id}"),
                    occurred_at: 2,
                },
                &principal,
                Task {
                    id: task.clone(),
                    member: member.clone(),
                    summary: "Recover a pending delivery".into(),
                    touching: vec![],
                    acceptance: vec!["Recover the fixture once".into()],
                },
                |_, _| Ok(("previous".into(), true)),
            )
            .await
            .unwrap();
        if run == &healthy {
            transport
                .lifecycle
                .report(
                    &RunCommand {
                        run,
                        command_id: "write-result",
                        occurred_at: 3,
                    },
                    &principal,
                    &task,
                    ReportId("report:result".into()),
                    ReportKind::Result,
                )
                .await
                .unwrap();
        }
    }
    // The first scan includes both pending Deliveries, with the unreadable Team first.
    let prior = azami_storage::test_fixtures::replace_first_event_schema(&storage, &broken, 999)
        .await
        .unwrap();
    assert!(matches!(
        transport.lifecycle.load_run(&broken).await,
        Err(azami_application::LoadRunError::Ledger(
            LedgerError::UnsupportedSchemaVersion(999)
        ))
    ));
    let generation = "current";
    transport.connections.connect(
        node,
        generation,
        WorkerResources::default(),
        [
            WORKER_OBSERVATIONS_CAPABILITY,
            WORKER_DELIVERY_OFFERS_CAPABILITY,
            WORKER_DELIVERY_INPUT_CAPABILITY,
            WORKER_DELIVERY_REOFFER_CAPABILITY,
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    transport
        .connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: generation.into(),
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
    let mut stream = transport
        .subscribe_node_deliveries(
            node,
            generation,
            (origin, credential),
            Duration::from_secs(1),
        )
        .unwrap();
    let delivery = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .expect("an unreadable Team must not interrupt another Team's delivery");
    assert_eq!(delivery.run_id, healthy.0);
    assert_eq!(delivery.delivery_id, "delivery:deliver-healthy");
    let seat = transport
        .current_member_seat(
            node,
            MemberCredentialBinding {
                run_id: healthy.0.clone(),
                member_id: member.0,
                pane_id: binding.pane_id,
                session_id: binding.session_id,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let token = transport
        .with_current_member_seat((origin, credential), seat, |seat, current, projection| {
            assert_eq!(current, generation);
            let now = std::time::Instant::now();
            let authorization = PendingMemberCredential::prepare(node, seat, projection)
                .unwrap()
                .confirm(node, seat, seat, projection, now, transport.lifetimes)
                .unwrap();
            Ok(transport
                .members
                .lock()
                .unwrap()
                .issue(authorization, seat, projection, now)
                .unwrap()
                .unwrap())
        })
        .await
        .unwrap();
    let router = crate::run_commands::router(
        Arc::clone(&transport.lifecycle),
        Arc::clone(&transport.connections),
        hashes,
    )
    .layer(axum::Extension(Arc::clone(&transport)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/azami.v1.FormationService/CloseAssignment",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let response = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
        .post(url)
        .bearer_auth(token.expose_secret())
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .body(
            connectrpc::codec::encode_proto(&CloseAssignmentRequest {
                run_id: healthy.0,
                assignment_id: "task:healthy".into(),
                command_id: "close-healthy".into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    let status = response.status();
    assert_eq!(status, StatusCode::OK, "{}", response.text().await.unwrap());
    server.abort();
    azami_storage::test_fixtures::replace_first_event_schema(&storage, &broken, prior)
        .await
        .unwrap();
}
