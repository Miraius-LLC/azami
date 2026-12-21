use super::*;
use azami_application::{InitialSeating, RunCommand, SeatingCommand};
use azami_formation::{
    DeliveryRecoveryOutcome, FormationDefinition, RoleId, RunStart, SeatingActor, SeatingChange,
    Task, TaskId,
};
use azami_protocol::azami::v1::DeliveryAction;

#[tokio::test]
async fn eight_tasks_reach_one_worker_without_capacity_recovery() {
    let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "burst-node";
    let origin = "https://burst.example.test";
    let pairing = digest("burst-pairing");
    let credential = digest("burst-credential");
    storage
        .create_worker_pairing(node, origin, &pairing, Duration::from_secs(60))
        .await
        .unwrap();
    storage
        .redeem_worker_pairing(origin, &pairing, &credential)
        .await
        .unwrap();

    let transport = WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None, None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    let run = RunId("run:burst".into());
    let generation = "burst-generation";
    let roles: Vec<_> = std::iter::once("lead".into())
        .chain((1..=8).map(|i| format!("member-{i}")))
        .collect();
    let mut definition = "version = 1\nid = 'burst'\ncoordinator = 'lead'\n".to_owned();
    let mut seats = Vec::new();
    let mut panes = Vec::new();
    let mut bindings = Vec::new();
    for role in &roles {
        definition.push_str(&format!("[[roles]]\nid = '{role}'\n"));
        let binding = SeatBinding {
            window_id: None,
            node_id: node.into(),
            pane_id: format!("pane-{role}"),
            session_id: format!("session-{role}"),
        };
        seats.push(SeatingChange::Add {
            role: RoleId(role.clone()),
            member: MemberId(role.clone()),
            binding: binding.clone(),
        });
        panes.push(ObservedPane {
            pane_id: binding.pane_id.clone(),
            session: ObservedSession {
                session_id: binding.session_id.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        bindings.push(binding);
    }
    transport
        .lifecycle
        .start_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: "start-burst",
                occurred_at: 1,
                actor: &SeatingActor::Operator {
                    operator_id: "operator".into(),
                },
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(&definition).unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.3".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats,
            },
            |_| true,
        )
        .await
        .unwrap();
    let connections = &transport.connections;
    connections.connect(
        node,
        generation,
        WorkerResources::default(),
        azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
            .into_iter()
            .chain([
                WORKER_OBSERVATIONS_CAPABILITY,
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
            ])
            .map(str::to_owned)
            .collect(),
    );
    let mut subscription = connections.subscribe(node, generation).unwrap();
    connections
        .report_observations(
            node,
            ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence: 1,
                report: Some(report_observations_request::Report::Snapshot(Box::new(
                    azami_protocol::azami::v1::ObservationSnapshot {
                        panes,
                        ..Default::default()
                    },
                ))),
                ..Default::default()
            },
        )
        .unwrap();

    let start = std::time::Instant::now();
    let mut initial = Vec::new();
    for (role, binding) in roles.iter().zip(&bindings).skip(1) {
        let command = format!("issue-{role}");
        let task = Task {
            id: TaskId(format!("task:{role}")),
            member: MemberId(role.clone()),
            summary: format!("Task for {role}"),
            touching: vec![],
            acceptance: vec!["Receive the original Task".into()],
        };
        let mut reservation = None;
        transport
            .lifecycle
            .create_task_with_fenced_delivery(
                &RunCommand {
                    run: &run,
                    command_id: &command,
                    occurred_at: 2,
                },
                &RunPrincipal::Member {
                    placement_event: None,
                    run: run.clone(),
                    member: MemberId("lead".into()),
                    role: RoleId("lead".into()),
                    binding: bindings[0].clone(),
                },
                task.clone(),
                |destination, previous| {
                    let reserved = connections.reserve_task_offer(destination, previous)?;
                    let generation = reserved.generation.clone();
                    reservation = Some(reserved);
                    Ok((generation, true))
                },
            )
            .await
            .unwrap();
        if let Some(reservation) = reservation {
            let offer = crate::run_commands::task_offer(
                &run,
                &command,
                &task.id.0,
                role,
                binding,
                task.summary,
            );
            assert_eq!(
                connections
                    .dispatch_task_offer(&transport.lifecycle, reservation, offer, |_| {})
                    .await,
                super::registry::TaskOfferDispatch::Queued
            );
            initial.push(task.id.0);
        }
    }
    let mut recovered = connections.recover_deliveries(
        Arc::clone(&storage),
        Arc::clone(&transport.lifecycle),
        node.into(),
        generation.into(),
        (origin.into(), credential),
        Duration::from_millis(100),
    );
    let mut delivered = std::collections::HashSet::new();
    for index in 0..8 {
        let offer = tokio::time::timeout(Duration::from_secs(15), async {
            if index < initial.len() {
                let offer = subscription.next().await.unwrap().unwrap();
                assert_eq!(offer.assignment_id, initial[index]);
                return offer;
            }
            loop {
                let offer = recovered.next().await.unwrap().unwrap();
                if offer.action.as_known() != Some(DeliveryAction::CheckRecovery) {
                    return offer;
                }
                connections
                    .complete_recovery_check(
                        &storage,
                        node,
                        (generation, &offer.recovery_check_id, &offer.delivery_id),
                        DeliveryRecoveryOutcome::Ready,
                        (origin, &credential),
                    )
                    .await
                    .unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
        assert!(
            delivered.insert(offer.assignment_id.clone()),
            "duplicate offer"
        );
        let delivery = DeliveryId(offer.delivery_id);
        transport
            .lifecycle
            .record_delivery_receipt(
                node,
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("received-{index}"),
                    occurred_at: 3,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
            )
            .await
            .unwrap();
    }
    assert_eq!(
        delivered,
        roles
            .iter()
            .skip(1)
            .map(|role| format!("task:{role}"))
            .collect()
    );
    println!(
        "azami_burst {} {} {}",
        start.elapsed().as_nanos(),
        initial.len(),
        delivered.len()
    );
    assert_eq!(
        initial.len(),
        8,
        "the burst must not enter capacity recovery"
    );
}
