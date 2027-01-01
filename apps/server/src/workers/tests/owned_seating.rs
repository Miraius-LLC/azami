use super::*;
use crate::workers::registry::SeatingCommitPoint;
use azami_application::RunCommand;
use azami_formation::{RoleId, Task, TaskId};
use azami_protocol::{
    FORMATION_PREPARATION_HEADER, WORKER_OWNED_OBSERVATIONS_CAPABILITY,
    azami::v1::{
        ApplySeatingPlanRequest, ExecuteFormationEntryRequest, ObservationSnapshot,
        OwnedLaunchObservation, OwnedLaunchProvider, PrepareFormationEntryRequest,
        ReadPickerViewRequest, ReadPickerViewResponse, SeatAdd, SeatTarget, SeatTransfer,
        SeatingChange, StartRunRequest,
    },
    formation_entry::Intent,
};
use azami_storage::MigrationMode;

const WORKER: &str = "owned-seating-worker-fixture";
const SOURCE: &str = "node:owned-seating-source";
const TARGET: &str = "node:owned-seating-destination";
const FORMATION: &str = "version = 1\nid = 'owned-seating'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n";

#[tokio::test]
async fn sqlite_owned_seating_orders_withdrawal_and_commit() {
    let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    owned_seating_contract(&format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("seating.sqlite").display()
    ))
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_owned_seating_orders_withdrawal_and_commit() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    owned_seating_contract(&url).await;
}

fn claude_pane(pane: &str, session: &str) -> ObservedPane {
    ObservedPane {
        pane_id: pane.into(),
        session: ObservedSession {
            session_id: session.into(),
            agent_runtime_id: Some("claude-code".into()),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn snapshot(workers: &WorkerConnections, node: &str, generation: &str, panes: Vec<ObservedPane>) {
    workers
        .report_observations(
            node,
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

fn connect_target(
    workers: &Arc<WorkerConnections>,
    generation: &str,
    launch: Option<u128>,
) -> ServiceStream<Delivery> {
    workers.connect(
        TARGET,
        generation,
        WorkerResources::default(),
        vec![
            WORKER_OBSERVATIONS_CAPABILITY.into(),
            WORKER_OWNED_OBSERVATIONS_CAPABILITY.into(),
        ],
    );
    let subscription = workers.subscribe(TARGET, generation).unwrap();
    let session = launch.map(|launch| {
        let launch_id = format!("{launch:032x}");
        ObservedSession {
            session_id: format!("owned:codex:{launch_id}"),
            agent_runtime_id: Some("codex".into()),
            owned_launch: OwnedLaunchObservation {
                launch_id,
                provider: OwnedLaunchProvider::Codex.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    });
    snapshot(
        workers,
        TARGET,
        generation,
        vec![ObservedPane {
            pane_id: "owned".into(),
            session: session.into(),
            ..Default::default()
        }],
    );
    subscription
}

fn picker_target(view: &ReadPickerViewResponse, node: &str, pane: &str) -> SeatTarget {
    let row = view
        .panes
        .iter()
        .find(|entry| entry.node_id == node && entry.pane.pane_id == pane)
        .unwrap();
    SeatTarget {
        node_id: node.into(),
        pane_id: pane.into(),
        session_id: row.pane.session.session_id.clone(),
        binding_revision: row.binding_revision.clone().unwrap(),
        ..Default::default()
    }
}

fn start_request(command: &str, lead: SeatTarget, review: SeatTarget) -> StartRunRequest {
    StartRunRequest {
        team_name: command.into(),
        command_id: command.into(),
        formation_toml: FORMATION.into(),
        initial_seats: [
            ("lead", "gate-lead", lead),
            ("review", "gate-review", review),
        ]
        .into_iter()
        .map(|(role, member, target)| SeatAdd {
            role_id: role.into(),
            member_id: member.into(),
            target: target.into(),
            ..Default::default()
        })
        .collect(),
        ..Default::default()
    }
}

async fn race_revocation(
    request: reqwest::RequestBuilder,
    workers: &WorkerConnections,
    subscription: ServiceStream<Delivery>,
    generation: &str,
    point: SeatingCommitPoint,
) -> reqwest::Response {
    let (checked, resume) = workers.pause_seating_at(point);
    let gate = workers.authorization_gate(TARGET);
    let revoke = async {
        checked.await.unwrap();
        assert_eq!(
            gate.try_lock().is_err(),
            point == SeatingCommitPoint::AfterCheck
        );
        drop(subscription);
        assert!(workers.renew(TARGET, generation).is_err());
        resume.send(()).unwrap();
    };
    tokio::time::timeout(Duration::from_secs(15), async {
        let (response, ()) = tokio::join!(request.send(), revoke);
        response.unwrap()
    })
    .await
    .unwrap()
}

async fn owned_seating_contract(url: &str) {
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, SOURCE, &origin, &digest(WORKER))
        .await
        .unwrap();

    let transport = Arc::new(WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(60),
        ServerCredentialLifetimes::resolve(None).unwrap(),
    ));
    let workers = &transport.connections;
    let lifecycle = &transport.lifecycle;
    workers.connect(
        SOURCE,
        "source",
        WorkerResources::default(),
        vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
    );
    snapshot(
        workers,
        SOURCE,
        "source",
        vec![
            claude_pane("lead", "lead-session"),
            claude_pane("review", "review-session"),
        ],
    );
    let (_phase, phase) = tokio::sync::watch::channel(crate::ServerPhase::Ready);
    let router = crate::api_router(
        Arc::clone(&transport),
        false,
        crate::ApiAdmission {
            reader,
            phase,
            active: Arc::new(tokio::sync::RwLock::new(())),
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let unary = |rpc: &str, token: &str| {
        http.post(format!("{origin}/azami.v1.{rpc}"))
            .bearer_auth(token)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    };
    let picker = async |request: ReadPickerViewRequest, token: &str| {
        let response = unary("FormationService/ReadPickerView", token)
            .body(connectrpc::codec::encode_proto(&request).unwrap())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        connectrpc::codec::decode_proto::<ReadPickerViewResponse>(&response.bytes().await.unwrap())
            .unwrap()
    };
    let create_source = || azami_protocol::azami::v1::WorkerCreateSource {
        pane_id: "lead".into(),
        session_id: "lead-session".into(),
        intent_digest: vec![0; 32],
        ..Default::default()
    };
    let initial = picker(
        ReadPickerViewRequest {
            worker_create: Some(create_source()).into(),
            ..Default::default()
        },
        WORKER,
    )
    .await;
    let lead = picker_target(&initial, SOURCE, "lead");
    let stock = picker_target(&initial, SOURCE, "review");
    let mut stock_start = start_request("owned-seating-gate-stock", lead.clone(), stock.clone());
    stock_start.worker_create = Some(create_source()).into();
    unary("FormationService/StartRun", WORKER)
        .body(connectrpc::codec::encode_proto(&stock_start).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let run = RunId("run:owned-seating-gate-stock".into());

    let coordinator = MemberCredentialBinding {
        run_id: run.0.clone(),
        member_id: "gate-lead".into(),
        pane_id: "lead".into(),
        session_id: "lead-session".into(),
        ..Default::default()
    };
    let prepared = unary("WorkerService/PrepareMemberCredential", WORKER)
        .body(connectrpc::codec::encode_proto(&coordinator).unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let proof = prepared.headers()[MEMBER_PREPARATION_HEADER].clone();
    let revision: MemberCredentialRevision =
        connectrpc::codec::decode_proto(&prepared.bytes().await.unwrap()).unwrap();
    let exchanged = unary("WorkerService/ExchangeMemberCredential", WORKER)
        .header(MEMBER_PREPARATION_HEADER, proof)
        .body(
            connectrpc::codec::encode_proto(&ExchangeMemberCredentialRequest {
                binding: coordinator.into(),
                revision: revision.into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let member = exchanged.headers()[MEMBER_CREDENTIAL_HEADER]
        .to_str()
        .unwrap()
        .to_owned();
    let member = member.as_str();
    let view = async || {
        picker(
            ReadPickerViewRequest {
                run_id: Some(run.0.clone()),
                ..Default::default()
            },
            member,
        )
        .await
    };
    let start = |mut request: StartRunRequest| {
        request.source_run_id = Some(run.0.clone());
        unary("FormationService/StartRun", member)
            .body(connectrpc::codec::encode_proto(&request).unwrap())
    };

    let start_id = "owned-seating-gate-start";
    let start_run = RunId(format!("run:{start_id}"));

    let first_target = connect_target(workers, "start-first", Some(2));
    let first = start_request(
        start_id,
        lead.clone(),
        picker_target(&view().await, TARGET, "owned"),
    );
    let rejected = race_revocation(
        start(first),
        workers,
        first_target,
        "start-first",
        SeatingCommitPoint::BeforeCheck,
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert!(
        rejected
            .text()
            .await
            .unwrap()
            .contains("target_session_ineligible")
    );
    assert!(
        storage
            .read_run_events(&start_run)
            .await
            .unwrap()
            .is_empty()
    );

    let second_target = connect_target(workers, "start-second", Some(3));
    let second = start_request(
        start_id,
        lead,
        picker_target(&view().await, TARGET, "owned"),
    );
    let accepted = race_revocation(
        start(second.clone()),
        workers,
        second_target,
        "start-second",
        SeatingCommitPoint::AfterCheck,
    )
    .await
    .error_for_status()
    .unwrap()
    .bytes()
    .await
    .unwrap();
    let started = storage.read_run_events(&start_run).await.unwrap();
    assert_eq!(started.len(), 3);
    let replay = start(second)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(replay, accepted);
    assert_eq!(storage.read_run_events(&start_run).await.unwrap(), started);

    let task = TaskId("task:owned-seating-gate-task".into());
    lifecycle
        .create_task(
            &RunCommand {
                run: &run,
                command_id: "owned-seating-gate-task",
                occurred_at: 2,
            },
            &RunPrincipal {
                placement_event: None,
                run: run.clone(),
                member: MemberId("gate-lead".into()),
                role: RoleId("lead".into()),
                binding: SeatBinding {
                    window_id: None,
                    node_id: SOURCE.into(),
                    pane_id: "lead".into(),
                    session_id: "lead-session".into(),
                },
            },
            Task {
                id: task.clone(),
                member: MemberId("gate-review".into()),
                summary: "Transfer the fixture Task".into(),
                touching: vec![],
                acceptance: vec!["Check the handover".into()],
            },
        )
        .await
        .unwrap();
    let before = storage.read_run_events(&run).await.unwrap();
    let intent =
        br#"[2,[],[],[{"role":"review","outgoing":"gate-review","successor":"gate-successor"}]]"#
            .to_vec();
    let transfer_id = "owned-seating-gate-transfer";
    let current = picker(
        ReadPickerViewRequest {
            run_id: Some(run.0.clone()),
            ..Default::default()
        },
        member,
    )
    .await;
    let transfer = |target: SeatTarget| ApplySeatingPlanRequest {
        run_id: run.0.clone(),
        command_id: transfer_id.into(),
        seating_plan_revision: current.seating.seating_plan_revision.clone(),
        seating_intent: Some(intent.clone()),
        changes: vec![SeatingChange {
            action: SeatTransfer {
                role_id: "review".into(),
                outgoing_member_id: "gate-review".into(),
                successor_member_id: "gate-successor".into(),
                target: target.into(),
                assignment_ids: vec![task.0.clone()],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let apply = async |request: ApplySeatingPlanRequest| {
        let intent = Intent::MemberSeating(&intent);
        let prepared = unary("WorkerService/PrepareFormationEntry", WORKER)
            .body(
                connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: run.0.clone(),
                    pane_id: "lead".into(),
                    session_id: "lead-session".into(),
                    command_id: request.command_id.clone(),
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        unary("WorkerService/ExecuteFormationEntry", WORKER)
            .header(
                FORMATION_PREPARATION_HEADER,
                prepared.headers()[FORMATION_PREPARATION_HEADER].clone(),
            )
            .body(
                connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                    command: Some(request.into()),
                    ..Default::default()
                })
                .unwrap(),
            )
    };
    let lookup = async || {
        picker(
            ReadPickerViewRequest {
                run_id: Some(run.0.clone()),
                seating_command_id: Some(transfer_id.into()),
                seating_intent: Some(intent.clone()),
                ..Default::default()
            },
            member,
        )
        .await
        .committed_seating_run_id
    };
    let first_target = connect_target(workers, "transfer-first", Some(4));
    let request = transfer(picker_target(&view().await, TARGET, "owned"));
    let rejected = race_revocation(
        apply(request).await,
        workers,
        first_target,
        "transfer-first",
        SeatingCommitPoint::BeforeCheck,
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert!(
        rejected
            .text()
            .await
            .unwrap()
            .contains("target_session_ineligible")
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), before);
    assert!(lookup().await.is_none());

    let second_target = connect_target(workers, "transfer-second", Some(5));
    let request = transfer(picker_target(&view().await, TARGET, "owned"));
    let accepted = race_revocation(
        apply(request.clone()).await,
        workers,
        second_target,
        "transfer-second",
        SeatingCommitPoint::AfterCheck,
    )
    .await
    .error_for_status()
    .unwrap()
    .bytes()
    .await
    .unwrap();
    let settled = storage.read_run_events(&run).await.unwrap();
    assert_eq!(settled.len(), before.len() + 3);
    let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
    assert_eq!(
        projection.task(&task).unwrap().task().member,
        MemberId("gate-successor".into())
    );
    assert_eq!(lookup().await.as_deref(), Some(run.0.as_str()));
    let replay = apply(request)
        .await
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(replay, accepted);
    assert_eq!(storage.read_run_events(&run).await.unwrap(), settled);
    server.abort();
}
