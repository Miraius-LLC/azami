use super::*;
use azami_application::{InitialSeating, SeatingCommand};
use azami_formation::{
    DeliveryRecoveryOutcome, FormationDefinition, RoleId, RunStart, SeatingActor, SeatingChange,
};
use azami_protocol::azami::v1::{
    CreateAssignmentRequest, DeliveryAction, TaskCreateDeliveryStatus,
};
use std::collections::VecDeque;

#[tokio::test]
async fn eight_tasks_reach_one_worker_without_capacity_recovery() {
    capacity_burst(8, false, false).await;
}

#[tokio::test]
async fn subscription_capacity_drains_waiting_tasks_without_a_scheduled_retry() {
    capacity_burst(12, true, false).await;
}

#[tokio::test]
async fn worker_capacity_drains_waiting_tasks_after_a_handoff() {
    capacity_burst(12, true, true).await;
}

#[tokio::test]
#[ignore = "manual matched burst measurement"]
async fn twelve_task_capacity_burst_trial() {
    capacity_burst(12, false, false).await;
}

async fn capacity_burst(count: usize, no_scheduled_retry: bool, worker_overflow: bool) {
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
        .chain((1..=count).map(|i| format!("member-{i}")))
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

    let create = async |role: &str, command_id: String| {
        crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            RunPrincipal::Member {
                placement_event: None,
                run: run.clone(),
                member: MemberId("lead".into()),
                role: RoleId("lead".into()),
                binding: bindings[0].clone(),
            },
            CreateAssignmentRequest {
                run_id: run.0.clone(),
                command_id,
                member_id: role.to_owned(),
                summary: format!("Task for {role}"),
                acceptance_criteria: vec!["Receive the original Task".into()],
                ..Default::default()
            },
            None,
            None,
        )
        .await
        .unwrap()
        .body
    };
    if no_scheduled_retry && !worker_overflow {
        // The capacity wake must reach work beyond the first recovery scan page.
        for index in 0..33 {
            let response = create("member-1", format!("history-{index}")).await;
            assert_eq!(
                response.delivery_status.as_known(),
                Some(TaskCreateDeliveryStatus::Queued)
            );
            let offer = subscription.next().await.unwrap().unwrap();
            transport
                .lifecycle
                .record_delivery_receipt(
                    node,
                    &DeliveryCommand {
                        delivery: &DeliveryId(offer.delivery_id),
                        command_id: &format!("earlier-handoff-{index}"),
                        occurred_at: 3,
                    },
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                )
                .await
                .unwrap();
        }
    }
    if no_scheduled_retry {
        *connections.recovery_clock.lock().unwrap() = Some(tokio::time::Instant::now());
    }
    let start = std::time::Instant::now();
    let mut initial = Vec::new();
    let mut worker_queue = VecDeque::new();
    for role in roles.iter().skip(1) {
        let response = create(role, role.clone()).await;
        assert_eq!(response.assignment_id, format!("task:{role}"));
        match response.delivery_status.as_known() {
            Some(TaskCreateDeliveryStatus::Queued) if worker_overflow => {
                let offer = subscription.next().await.unwrap().unwrap();
                if initial.len() < 8 {
                    initial.push(response.assignment_id);
                    worker_queue.push_back(offer);
                } else {
                    let delivery = DeliveryId(offer.delivery_id);
                    transport
                        .lifecycle
                        .defer_delivery(
                            node,
                            &DeliveryCommand {
                                delivery: &delivery,
                                command_id: &format!("defer-{role}"),
                                occurred_at: 3,
                            },
                            generation,
                            DeliveryDeferralReason::WorkerAtCapacity,
                            None,
                        )
                        .await
                        .unwrap();
                    connections.delivery_capacity_progress(node, generation, &delivery, true);
                }
            }
            Some(TaskCreateDeliveryStatus::Queued) => initial.push(response.assignment_id),
            Some(TaskCreateDeliveryStatus::Deferred) => assert_eq!(
                response.delivery_deferral_reason.as_known(),
                Some(azami_protocol::azami::v1::DeliveryDeferralReason::WorkerAtCapacity)
            ),
            status => panic!("unexpected Task delivery status: {status:?}"),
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
    let mut scheduled = 0;
    for index in 0..count {
        let offer = tokio::time::timeout(Duration::from_secs(15), async {
            if index < initial.len() {
                let offer = if worker_overflow {
                    worker_queue.pop_front().unwrap()
                } else {
                    subscription.next().await.unwrap().unwrap()
                };
                assert_eq!(offer.assignment_id, initial[index]);
                return offer;
            }
            loop {
                let offer = recovered.next().await.unwrap().unwrap();
                if offer.action.as_known() == Some(DeliveryAction::CheckRecovery)
                    && connections
                        .recovery_next_retry(&offer.delivery_id)
                        .is_some()
                {
                    scheduled += 1;
                }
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
        if no_scheduled_retry {
            assert_eq!(offer.assignment_id, format!("task:member-{}", index + 1));
        }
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
        if worker_overflow {
            connections.delivery_capacity_progress(node, generation, &delivery, false);
        }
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
        "azami_burst {} {} {} {}",
        start.elapsed().as_nanos(),
        initial.len(),
        delivered.len(),
        scheduled
    );
    assert_eq!(initial.len(), 8);
    if no_scheduled_retry {
        assert_eq!(scheduled, 0);
    }
}
