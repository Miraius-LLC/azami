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
    capacity_burst(8, false, false, false, BurstFault::None, None).await;
}

#[tokio::test]
async fn subscription_capacity_drains_waiting_tasks_without_a_scheduled_retry() {
    capacity_burst(12, true, false, false, BurstFault::None, None).await;
}

#[tokio::test]
async fn worker_capacity_drains_waiting_tasks_after_a_handoff() {
    capacity_burst(12, true, true, false, BurstFault::None, None).await;
}

#[tokio::test]
async fn worker_capacity_release_rechecks_a_task_that_was_still_at_capacity() {
    capacity_burst(12, true, false, false, BurstFault::CapacityRefusal, None).await;
    capacity_burst(12, true, true, false, BurstFault::CapacityRefusal, None).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_capacity_release_rechecks_a_task_that_was_still_at_capacity() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    capacity_burst(
        12,
        true,
        true,
        false,
        BurstFault::CapacityRefusal,
        Some(database.url()),
    )
    .await;
}

#[tokio::test]
async fn shared_subscription_does_not_let_new_tasks_overtake_capacity_waiters() {
    capacity_burst(10, true, false, true, BurstFault::None, None).await;
}

#[tokio::test]
async fn mixed_capacity_waits_keep_the_earlier_tasks_place_across_teams() {
    capacity_burst(10, true, true, true, BurstFault::None, None).await;
}

pub(super) async fn verify_postgres_capacity_order(url: &str) {
    capacity_burst(10, true, true, true, BurstFault::None, Some(url)).await;
}

#[tokio::test]
#[ignore = "manual matched burst measurement"]
async fn twelve_task_capacity_burst_trial() {
    capacity_burst(12, false, false, false, BurstFault::None, None).await;
}

#[tokio::test]
async fn a_reconnected_worker_rechecks_the_tasks_left_waiting_for_capacity() {
    capacity_burst(
        12,
        true,
        true,
        false,
        BurstFault::ReconnectAfterRefusal,
        None,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_reconnect_rechecks_tasks_left_waiting_for_capacity() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    capacity_burst(
        12,
        true,
        true,
        false,
        BurstFault::ReconnectAfterRefusal,
        Some(database.url()),
    )
    .await;
}

#[tokio::test]
#[ignore = "manual batched Task creation timing"]
async fn batched_task_creation_with_no_worker_handoffs() {
    capacity_burst(28, true, false, false, BurstFault::Batched, None).await;
}

#[tokio::test]
#[ignore = "manual batched Task creation timing"]
async fn batched_task_creation_with_worker_reconnect() {
    capacity_burst(28, true, false, false, BurstFault::BatchedReconnect, None).await;
}

#[tokio::test]
async fn snapshot_recovers_four_tasks_without_advancing_retry_clock() {
    capacity_burst(4, false, false, false, BurstFault::ObservationGap, None).await;
}

#[tokio::test]
async fn matching_snapshot_wakes_task_deferred_during_observation_downgrade() {
    capacity_burst(
        1,
        false,
        false,
        false,
        BurstFault::ObservationDowngrade,
        None,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_matching_snapshot_recovers_initial_observation_waits_without_a_window_id() {
    for (count, fault) in [
        (4, BurstFault::ObservationGap),
        (1, BurstFault::ObservationDowngrade),
    ] {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        capacity_burst(count, false, false, false, fault, Some(database.url())).await;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BurstFault {
    ObservationGap,
    ObservationDowngrade,
    None,
    CapacityRefusal,
    ReconnectAfterRefusal,
    Batched,
    BatchedReconnect,
}

async fn capacity_burst(
    count: usize,
    no_scheduled_retry: bool,
    worker_overflow: bool,
    same_window: bool,
    fault: BurstFault,
    postgres: Option<&str>,
) {
    let sqlite_fixture = match postgres {
        Some(_) => None,
        None => Some(
            azami_storage::test_fixtures::SqliteFixture::new()
                .await
                .unwrap(),
        ),
    };
    let url = postgres.unwrap_or_else(|| sqlite_fixture.as_ref().unwrap().url());
    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "burst-node";
    let origin = "https://burst.example.test";
    let credential = digest("burst-credential");
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
        .await
        .unwrap();

    let transport = WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    let run = RunId("run:burst".into());
    let mut generation = "burst-generation";
    let mixed = worker_overflow && same_window;
    let observation_gap = matches!(
        fault,
        BurstFault::ObservationGap | BurstFault::ObservationDowngrade
    );
    let earlier_run = RunId("run:earlier-burst".into());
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
            window_id: observation_gap.then(|| format!("window-{role}")),
            session: ObservedSession {
                session_id: binding.session_id.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        bindings.push(binding);
    }
    for team in [&run].into_iter().chain(mixed.then_some(&earlier_run)) {
        transport
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: team,
                    command_id: &format!("start:{}", team.0),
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
                    seats: seats.clone(),
                },
                |_| true,
            )
            .await
            .unwrap();
    }
    let connections = &transport.connections;
    let connect = |generation| {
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
    };
    let observe = |generation: &str, sequence, missing: Option<&str>| {
        connections
            .report_observations(
                node,
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        azami_protocol::azami::v1::ObservationSnapshot {
                            panes: panes
                                .iter()
                                .filter(|pane| missing != Some(pane.pane_id.as_str()))
                                .cloned()
                                .collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    connect(generation);
    let mut subscription = if same_window || observation_gap {
        transport
            .subscribe_node_deliveries(
                node,
                generation,
                (origin, credential),
                Duration::from_millis(100),
            )
            .unwrap()
    } else {
        connections.subscribe(node, generation).unwrap()
    };
    observe(generation, 1, None);

    let create = async |team: &RunId, role: &str, command_id: String| {
        crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            connections,
            RunPrincipal::Member {
                placement_event: None,
                run: team.clone(),
                member: MemberId("lead".into()),
                role: RoleId("lead".into()),
                binding: bindings[0].clone(),
            },
            CreateAssignmentRequest {
                run_id: team.0.clone(),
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
    if observation_gap {
        use azami_protocol::azami::v1::{ObservationContinuityLost, ObservationSnapshot};
        use connectrpc::request::HasMessageView;
        use report_observations_request::Report;

        let report = async |sequence, report| {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                header::AUTHORIZATION,
                "Bearer burst-credential".parse().unwrap(),
            );
            let mut extensions = axum::http::Extensions::new();
            extensions.insert(RequestOrigin(origin.into()));
            let ctx = RequestContext::new(headers).with_extensions(extensions);
            let body = connectrpc::codec::encode_proto(&ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence,
                report: Some(report),
                ..Default::default()
            })
            .unwrap();
            let view = ReportObservationsRequest::decode_view(&body).unwrap();
            transport
                .report_observations(ctx, ServiceRequest::from_parts(&view, &body))
                .await
                .unwrap();
            assert_eq!(
                connections.with_active_projection(node, |_, projection| projection.is_current()),
                Some(sequence == 3 || fault == BurstFault::ObservationDowngrade),
            );
        };
        let lost = if fault == BurstFault::ObservationDowngrade {
            let mut pane = panes[1].clone();
            pane.session.as_option_mut().unwrap().continuity_only = true;
            Report::PaneUpdated(Box::new(pane))
        } else {
            Report::ContinuityLost(Box::new(ObservationContinuityLost {
                reason: ObservationContinuityReason::Gap.into(),
                ..Default::default()
            }))
        };
        report(2, lost).await;
        let clock = tokio::time::Instant::now();
        *connections.recovery_clock.lock().unwrap() = Some(clock);
        let commands: Vec<_> = (1..=count).map(|i| format!("gap-task-{i}")).collect();
        let responses = futures_util::future::join_all(
            roles
                .iter()
                .skip(1)
                .zip(&commands)
                .map(|(role, command)| create(&run, role, command.clone())),
        )
        .await;
        let rows = storage.read_run_events(&run).await.unwrap();
        for (command, response) in commands.iter().zip(responses) {
            assert_eq!(
                response.delivery_status.as_known(),
                Some(TaskCreateDeliveryStatus::Deferred)
            );
            let original = format!("delivery:{command}");
            assert!(rows.iter().any(|row| matches!(
                &row.entry.event.transition,
                azami_formation::RunTransition::DeferDelivery {
                    delivery,
                    generation: None,
                    reason: azami_formation::DeliveryDeferralReason::ObservationUnavailable,
                    ..
                } if delivery.0 == original
            )));
            assert!(rows.iter().any(|row| matches!(
                &row.entry.event.transition,
                azami_formation::RunTransition::RegisterDelivery {
                    delivery, destination, ..
                } if delivery.0 == original && destination.window_id.is_none()
            )));
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(250), subscription.next())
                .await
                .is_err(),
            "an invalid observation must not allow an offer"
        );
        report(
            3,
            Report::Snapshot(Box::new(ObservationSnapshot {
                panes: panes.clone(),
                ..Default::default()
            })),
        )
        .await;
        let mut remaining: std::collections::BTreeSet<_> = commands
            .iter()
            .map(|command| format!("task:{command}"))
            .collect();
        for index in 0..count {
            let offer = tokio::time::timeout(Duration::from_millis(600), subscription.next())
                .await
                .expect("a matching observation must wake the waiting Task")
                .unwrap()
                .unwrap();
            assert!(
                remaining.remove(&offer.assignment_id),
                "duplicate or unexpected check"
            );
            assert_eq!(offer.action.as_known(), Some(DeliveryAction::CheckRecovery));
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
            let handoff = tokio::time::timeout(Duration::from_secs(3), subscription.next())
                .await
                .expect("the confirmed recovery must publish the successor")
                .unwrap()
                .unwrap();
            assert_eq!(handoff.assignment_id, offer.assignment_id);
            assert_eq!(
                handoff.action.as_known(),
                Some(DeliveryAction::FencedHandOff)
            );
            assert_ne!(handoff.delivery_id, offer.delivery_id);
            transport
                .lifecycle
                .record_delivery_receipt_with_credential(
                    (node, None),
                    &DeliveryCommand {
                        delivery: &DeliveryId(handoff.delivery_id),
                        command_id: &format!("gap-task-received-{index}"),
                        occurred_at: 3,
                    },
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                    None,
                    || Ok(()),
                )
                .await
                .unwrap();
        }
        assert!(remaining.is_empty());
        assert!(
            tokio::time::timeout(Duration::from_millis(250), subscription.next())
                .await
                .is_err()
        );
        let rows = storage.read_run_events(&run).await.unwrap();
        for command in commands {
            let original = format!("delivery:{command}");
            assert_eq!(
                rows.iter()
                    .filter(|row| matches!(
                        &row.entry.event.transition,
                        azami_formation::RunTransition::RegisterDeliverySuccessor { predecessor, .. }
                            if predecessor.0 == original
                    ))
                    .count(),
                1
            );
        }
        return;
    }
    if no_scheduled_retry && !worker_overflow && !same_window {
        // The capacity wake must reach work beyond the first recovery scan page.
        for index in 0..33 {
            let response = create(&run, "member-1", format!("history-{index}")).await;
            assert_eq!(
                response.delivery_status.as_known(),
                Some(TaskCreateDeliveryStatus::Queued)
            );
            let offer = subscription.next().await.unwrap().unwrap();
            transport
                .lifecycle
                .record_delivery_receipt_with_credential(
                    (node, None),
                    &DeliveryCommand {
                        delivery: &DeliveryId(offer.delivery_id),
                        command_id: &format!("earlier-handoff-{index}"),
                        occurred_at: 3,
                    },
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                    None,
                    || Ok(()),
                )
                .await
                .unwrap();
        }
    }
    if no_scheduled_retry {
        *connections.recovery_clock.lock().unwrap() = Some(tokio::time::Instant::now());
    }
    let start = std::time::Instant::now();
    if mixed {
        // Record an older Worker-side wait in another Team, sharing member-1's window.
        create(&earlier_run, "member-1", roles[count - 1].clone()).await;
        let earlier = subscription.next().await.unwrap().unwrap();
        assert_eq!(earlier.assignment_id, format!("task:{}", roles[count - 1]));
        let delivery = DeliveryId(earlier.delivery_id);
        transport
            .lifecycle
            .defer_delivery_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: "older-worker-capacity",
                    occurred_at: 3,
                },
                generation,
                DeliveryDeferralReason::WorkerAtCapacity,
                (None, None),
                || Ok(()),
            )
            .await
            .map(|(event, _)| event)
            .unwrap();
        let sequence = storage
            .delivery_registration_sequence(&delivery)
            .await
            .unwrap();
        connections.remember_worker_capacity_waiter(node, generation, sequence);
        connections.delivery_capacity_progress(node, generation, &delivery, true);
    }
    let mut initial = Vec::new();
    let mut worker_queue = VecDeque::new();
    let batched = matches!(fault, BurstFault::Batched | BurstFault::BatchedReconnect);
    let mut expected_batch = std::collections::HashSet::new();
    if batched {
        let mut remaining = &roles[1..];
        let mut offset = 0;
        for (group, size) in [4, 4, 4, 4, 4, 2, 6].into_iter().enumerate() {
            let (group_roles, rest) = remaining.split_at(size);
            remaining = rest;
            let group_start = std::time::Instant::now();
            let replies = futures_util::future::join_all(group_roles.iter().enumerate().map(
                |(index, role)| {
                    let command = format!("assign-{:08x}{:024x}", offset + index + 1, 0);
                    let expected = format!("task:{command}");
                    assert!(expected_batch.insert(expected.clone()));
                    let create = &create;
                    let run = &run;
                    async move {
                        let start = std::time::Instant::now();
                        let reply = create(run, role, command).await;
                        assert_eq!(reply.assignment_id, expected);
                        (reply, start.elapsed().as_micros())
                    }
                },
            ));
            for (reply, elapsed) in tokio::time::timeout(Duration::from_secs(5), replies)
                .await
                .expect("Task creation replies must finish without any handoff")
            {
                let status = reply.delivery_status.as_known();
                println!(
                    "create_reply\t{}\t{}\t{}\t{:?}\t{:?}",
                    group + 1,
                    reply.assignment_id,
                    elapsed,
                    status,
                    reply.delivery_deferral_reason.as_known()
                );
                match status {
                    Some(TaskCreateDeliveryStatus::Queued) => initial.push(reply.assignment_id),
                    Some(TaskCreateDeliveryStatus::Deferred) => assert_eq!(
                        reply.delivery_deferral_reason.as_known(),
                        Some(azami_protocol::azami::v1::DeliveryDeferralReason::WorkerAtCapacity)
                    ),
                    _ => panic!("unexpected Task delivery status: {status:?}"),
                }
            }
            println!(
                "group_reply\t{}\t{}",
                group + 1,
                group_start.elapsed().as_micros()
            );
            offset += size;
        }
    }
    for role in roles.iter().skip(1).take(if batched {
        0
    } else if mixed {
        count - 2
    } else if same_window {
        count - 1
    } else {
        count
    }) {
        let member = if mixed {
            "member-2"
        } else if same_window {
            "member-1"
        } else {
            role
        };
        let response = create(&run, member, role.clone()).await;
        assert_eq!(response.assignment_id, format!("task:{role}"));
        match response.delivery_status.as_known() {
            Some(TaskCreateDeliveryStatus::Queued) if worker_overflow && !mixed => {
                let offer = subscription.next().await.unwrap().unwrap();
                if initial.len() < 8 {
                    initial.push(response.assignment_id);
                    worker_queue.push_back(offer);
                } else {
                    let delivery = DeliveryId(offer.delivery_id);
                    transport
                        .lifecycle
                        .defer_delivery_with_credential(
                            (node, None),
                            &DeliveryCommand {
                                delivery: &delivery,
                                command_id: &format!("defer-{role}"),
                                occurred_at: 3,
                            },
                            generation,
                            DeliveryDeferralReason::WorkerAtCapacity,
                            (None, None),
                            || Ok(()),
                        )
                        .await
                        .map(|(event, _)| event)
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
    if mixed {
        let response = create(&run, "member-1", roles[count].clone()).await;
        assert_eq!(
            response.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::Deferred)
        );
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
    let mut shared_window = Vec::new();
    let mut next_fault = match fault {
        BurstFault::Batched => BurstFault::None,
        BurstFault::BatchedReconnect => BurstFault::ReconnectAfterRefusal,
        other => other,
    };
    let mut last_handoff = DeliveryId(String::new());
    let mut recheck_after_reconnect = None;
    let mut logged_first_recheck = false;
    let event_only = matches!(
        fault,
        BurstFault::CapacityRefusal
            | BurstFault::ReconnectAfterRefusal
            | BurstFault::BatchedReconnect
    );
    let wait = Duration::from_secs(if event_only { 3 } else { 15 });
    for index in 0..count {
        let offer = tokio::time::timeout(wait, async {
            if !mixed && index < initial.len() {
                let offer = if worker_overflow {
                    worker_queue.pop_front().unwrap()
                } else {
                    subscription.next().await.unwrap().unwrap()
                };
                if batched {
                    assert!(initial.contains(&offer.assignment_id));
                    assert!(!offer.short_reference.is_empty());
                } else {
                    assert_eq!(offer.assignment_id, initial[index]);
                }
                return offer;
            }
            loop {
                let offer = if same_window {
                    subscription.next().await.unwrap().unwrap()
                } else {
                    recovered.next().await.unwrap().unwrap()
                };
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
                if batched && let Some(delivery) = &recheck_after_reconnect {
                    if !logged_first_recheck {
                        println!("first_recheck\t{}\t{}", offer.delivery_id, delivery);
                        logged_first_recheck = true;
                    }
                    if offer.delivery_id == *delivery {
                        println!(
                            "original_recheck\t{}\t{}",
                            delivery,
                            start.elapsed().as_micros()
                        );
                        recheck_after_reconnect = None;
                    }
                } else if let Some(delivery) = recheck_after_reconnect.take() {
                    assert_eq!(offer.delivery_id, delivery);
                }
                let fault = std::mem::replace(&mut next_fault, BurstFault::None);
                let outcome = match fault {
                    BurstFault::None => DeliveryRecoveryOutcome::Ready,
                    BurstFault::CapacityRefusal | BurstFault::ReconnectAfterRefusal => {
                        DeliveryRecoveryOutcome::AtCapacity
                    }
                    _ => unreachable!("batch cases set a recovery fault before the loop"),
                };
                connections
                    .complete_recovery_check(
                        &storage,
                        node,
                        (generation, &offer.recovery_check_id, &offer.delivery_id),
                        outcome,
                        (origin, &credential),
                    )
                    .await
                    .expect("the recovery outcome must leave the Worker connected");
                match fault {
                    BurstFault::CapacityRefusal => {
                        // The previously handed-off Task released capacity. The clock
                        // stays fixed, so only the notification can resume this Task.
                        connections.delivery_capacity_progress(
                            node,
                            generation,
                            &last_handoff,
                            false,
                        );
                    }
                    BurstFault::ReconnectAfterRefusal => {
                        let old = generation;
                        observe(old, 2, Some(&offer.pane_id));
                        connections.delivery_capacity_progress(node, old, &last_handoff, false);
                        recheck_after_reconnect = Some(offer.delivery_id);
                        connections.request_disconnect(node, old);
                        generation = "replacement-burst-generation";
                        connect(generation);
                        assert!(connections.capabilities(node, old).is_err());
                        subscription = connections.subscribe(node, generation).unwrap();
                        observe(generation, 1, None);
                        recovered = connections.recover_deliveries(
                            Arc::clone(&storage),
                            Arc::clone(&transport.lifecycle),
                            node.into(),
                            generation.into(),
                            (origin.into(), credential),
                            Duration::from_millis(100),
                        );
                        // This notification belongs to the retired generation.
                        connections.delivery_capacity_progress(node, old, &last_handoff, false);
                    }
                    BurstFault::None => {}
                    _ => unreachable!("batch cases set a recovery fault before the loop"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!("waiting Tasks must resume when capacity is released; handed off {delivered:?}")
        });
        if same_window && !mixed && index == 0 {
            let response = create(&run, "member-1", roles[count].clone()).await;
            assert_eq!(
                response.delivery_status.as_known(),
                Some(TaskCreateDeliveryStatus::Deferred),
                "a new Task for the same window cannot take the slot from the queued Task"
            );
        }
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
        if mixed && offer.pane_id == "pane-member-1" {
            shared_window.push(offer.assignment_id.clone());
        }
        if no_scheduled_retry && !mixed && fault == BurstFault::None {
            assert_eq!(offer.assignment_id, format!("task:member-{}", index + 1));
        }
        assert!(
            delivered.insert(offer.assignment_id.clone()),
            "duplicate offer"
        );
        if batched {
            println!(
                "handoff\t{}\t{}",
                offer.assignment_id,
                start.elapsed().as_micros()
            );
        }
        let delivery = DeliveryId(offer.delivery_id);
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &format!("capacity-burst-received-{index}"),
                    occurred_at: 3,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
        if worker_overflow || same_window {
            connections.delivery_capacity_progress(node, generation, &delivery, false);
        }
        last_handoff = delivery;
    }
    let expected = if batched {
        expected_batch
    } else {
        roles
            .iter()
            .skip(1)
            .map(|role| format!("task:{role}"))
            .collect()
    };
    assert_eq!(delivered, expected);
    assert!(recheck_after_reconnect.is_none());
    if mixed {
        assert_eq!(
            shared_window,
            [
                format!("task:{}", roles[count - 1]),
                format!("task:{}", roles[count])
            ]
        );
    }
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
    if batched && fault == BurstFault::Batched {
        let committed = Arc::new(tokio::sync::Notify::new());
        let proceed = Arc::new(tokio::sync::Notify::new());
        *connections.recovery_commit_pause.lock().unwrap() =
            Some((Arc::clone(&committed), Arc::clone(&proceed)));
        let start = std::time::Instant::now();
        let command = format!("assign-{:08x}{:024x}", count + 1, 0);
        let expected = format!("task:{command}");
        let mut request = Box::pin(create(&run, "member-1", command));
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                () = committed.notified() => {},
                result = &mut request => panic!("reply before injected disconnect: {result:?}"),
            }
        })
        .await
        .expect("Task should commit before disconnect");
        connections.request_disconnect(node, generation);
        proceed.notify_one();
        let reply = tokio::time::timeout(Duration::from_secs(5), request)
            .await
            .expect("Task creation should reply before any replacement subscribes");
        assert_eq!(reply.assignment_id, expected);
        assert_eq!(
            reply.delivery_status.as_known(),
            Some(TaskCreateDeliveryStatus::WorkerConnectionEnded)
        );
        println!("cut_reply\t{}", start.elapsed().as_micros());
    }
}

#[tokio::test]
async fn sqlite_reconnect_preserves_reserved_task_registration_order() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::Reserved).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_reconnect_preserves_reserved_task_registration_order() {
    let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::Reserved).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReconnectOrder {
    Reserved,
    ChangedSession,
    Publishing,
    CanceledReplay,
    CanceledOrderCheck,
}

#[tokio::test]
async fn sqlite_reconnect_skips_a_reserved_task_for_a_displaced_session() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::ChangedSession).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_reconnect_skips_a_reserved_task_for_a_displaced_session() {
    let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::ChangedSession).await;
}

#[tokio::test]
async fn sqlite_reconnect_waits_for_replay_publication_in_the_same_window() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::Publishing).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_reconnect_waits_for_replay_publication_in_the_same_window() {
    let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::Publishing).await;
}

#[tokio::test]
async fn sqlite_reconnect_reoffers_a_canceled_task_creation_replay() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::CanceledReplay).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_reconnect_reoffers_a_canceled_task_creation_replay() {
    let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::CanceledReplay).await;
}

#[tokio::test]
async fn sqlite_canceling_a_task_order_check_preserves_the_generation() {
    let fixture = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::CanceledOrderCheck).await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL service"]
async fn postgres_canceling_a_task_order_check_preserves_the_generation() {
    let fixture = azami_storage::PostgresDatabase::create().await.unwrap();
    reconnect_order(fixture.url(), ReconnectOrder::CanceledOrderCheck).await;
}

async fn reconnect_order(url: &str, case: ReconnectOrder) {
    use azami_application::RunCommand;
    use azami_formation::{Task, TaskId};

    let storage = Arc::new(Storage::connect(url).await.unwrap());
    storage
        .migrate(azami_storage::MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "reserved-order-node";
    let origin = "https://reserved-order.example";
    let credential = digest("reserved-order-fixture");
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, node, origin, &credential)
        .await
        .unwrap();
    let transport = WorkerTransport::new(
        Arc::clone(&storage),
        Duration::from_secs(30),
        ServerCredentialLifetimes::resolve(None).unwrap(),
        crate::config::TokenHashes::default(),
    );
    let binding = SeatBinding {
        node_id: node.into(),
        window_id: Some("window".into()),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let new_binding = SeatBinding {
        session_id: "new-session".into(),
        ..binding.clone()
    };
    let other_binding = SeatBinding {
        window_id: Some("other-window".into()),
        pane_id: "other-pane".into(),
        session_id: "other-session".into(),
        ..binding.clone()
    };
    let member = MemberId("member".into());
    let role = RoleId("lead".into());
    let connect = |generation: &str, visible: &SeatBinding| {
        transport.connections.connect(
            node,
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_REOFFER_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DELIVERY_INPUT_CAPABILITY,
                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY,
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        );
        transport
            .connections
            .report_observations(
                node,
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        azami_protocol::azami::v1::ObservationSnapshot {
                            panes: [visible, &other_binding]
                                .into_iter()
                                .map(|seat| ObservedPane {
                                    pane_id: seat.pane_id.clone(),
                                    window_id: seat.window_id.clone(),
                                    session: ObservedSession {
                                        session_id: seat.session_id.clone(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
        transport
            .subscribe_node_deliveries(
                node,
                generation,
                (origin, credential),
                Duration::from_secs(2),
            )
            .unwrap()
    };
    let record_task = async |run: &RunId,
                             command: &str,
                             seat: &SeatBinding,
                             prior: Option<&str>,
                             generation: &str| {
        transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &RunCommand {
                    run,
                    command_id: command,
                    occurred_at: 2,
                },
                &RunPrincipal::Member {
                    placement_event: None,
                    run: run.clone(),
                    member: member.clone(),
                    role: role.clone(),
                    binding: seat.clone(),
                },
                Task {
                    id: TaskId(format!("task:{command}")),
                    member: member.clone(),
                    summary: command.into(),
                    touching: vec![],
                    acceptance: vec!["Deliver once".into()],
                },
                azami_storage::TaskOfferChecks::default(),
                |_, previous| {
                    assert_eq!(previous, prior);
                    Ok((generation.into(), true))
                },
            )
            .await
            .unwrap()
    };
    let old = connect("old", &binding);
    let second_binding = if case == ReconnectOrder::ChangedSession {
        &new_binding
    } else {
        &binding
    };
    let mut tasks = vec![
        ("team-z", "first", &binding),
        ("team-a", "second", second_binding),
    ];
    if matches!(
        case,
        ReconnectOrder::Publishing | ReconnectOrder::CanceledOrderCheck
    ) {
        tasks.push(("team-other", "unrelated", &other_binding));
    }
    for &(team, command, seat) in &tasks {
        let run = RunId(team.into());
        transport.lifecycle.start_with_seating(
            &SeatingCommand {
                run: &run, command_id: &format!("start-{team}"), occurred_at: 1,
                actor: &SeatingActor::Operator { operator_id: "operator".into() },
            },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                    ).unwrap(),
                    definition_digest: "fixture".into(),
                    azami_version: "0.0.3".into(),
                    policy_version: "1".into(),
                    enrolled_create: None,
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add { role: role.clone(), member: member.clone(), binding: seat.clone() }],
            },
            |_| true,
        ).await.unwrap();
        storage
            .remember_direct_window(
                node,
                &seat.pane_id,
                &seat.session_id,
                seat.window_id.as_deref().unwrap(),
            )
            .await
            .unwrap();
        let write = record_task(&run, command, seat, None, "old").await;
        assert_eq!(
            write
                .projection
                .fenced_delivery_generation(&DeliveryId(format!("delivery:{command}"))),
            Some("old")
        );
    }

    drop(old);
    let mut replacement = connect("replacement", second_binding);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let receive = async |stream: &mut ServiceStream<Delivery>| {
        tokio::time::timeout_at(deadline, stream.next())
            .await
            .expect("the next Task must reach the Worker")
            .unwrap()
            .unwrap()
    };
    let record_handoff = async |command: &str| {
        transport
            .lifecycle
            .record_delivery_receipt_with_credential(
                (node, None),
                &DeliveryCommand {
                    delivery: &DeliveryId(format!("delivery:{command}")),
                    command_id: &format!("received-{command}"),
                    occurred_at: 3,
                },
                None,
                DeliveryReceiptEvidence::PaneHandoff,
                None,
                || Ok(()),
            )
            .await
            .unwrap();
    };
    match case {
        ReconnectOrder::Reserved => {
            // Retrying the second create before the stream starts cannot move its fence.
            let retried = record_task(
                &RunId("team-a".into()),
                "second",
                &binding,
                Some("old"),
                "replacement",
            )
            .await;
            assert_eq!(
                retried
                    .projection
                    .fenced_delivery_generation(&DeliveryId("delivery:second".into())),
                Some("old")
            );
        }
        ReconnectOrder::ChangedSession => {
            let old_team = transport
                .lifecycle
                .load_run(&RunId("team-z".into()))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(old_team.seat_binding(&member), Some(&binding));
            let offer = receive(&mut replacement).await;
            assert_eq!(offer.delivery_id, "delivery:second");
            assert_eq!(offer.expected_session_id, second_binding.session_id);
            return;
        }
        ReconnectOrder::CanceledOrderCheck => {
            let run = RunId("team-a".into());
            let second = DeliveryId("delivery:second".into());
            let create = || {
                crate::run_commands::create_task_with_authority(
                    &transport.lifecycle,
                    &transport.connections,
                    RunPrincipal::Member {
                        placement_event: None,
                        run: run.clone(),
                        member: member.clone(),
                        role: role.clone(),
                        binding: binding.clone(),
                    },
                    CreateAssignmentRequest {
                        run_id: run.0.clone(),
                        command_id: "second".into(),
                        member_id: member.0.clone(),
                        summary: "second".into(),
                        acceptance_criteria: vec!["Deliver once".into()],
                        ..Default::default()
                    },
                    None,
                    None,
                )
            };

            // A completed replay acknowledges the existing Task even if its new offer is blocked.
            let response = tokio::time::timeout_at(deadline, create())
                .await
                .expect("the Task replay must finish")
                .unwrap();
            assert_eq!(response.body.assignment_id, "task:second");
            let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert_eq!(projection.fenced_delivery_generation(&second), Some("old"));

            let (blocked, order_checked) = tokio::sync::oneshot::channel();
            let (_resume, wait_resume) = tokio::sync::oneshot::channel();
            let mut replay = Box::pin(azami_storage::test_fixtures::with_task_replay_order_pause(
                blocked,
                wait_resume,
                create(),
            ));
            tokio::time::timeout_at(deadline, async {
                tokio::select! {
                    biased;
                    reached = order_checked => reached.expect("the earlier Task must block the replacement offer"),
                    result = &mut replay => panic!("Task replay settled before the order check: {result:?}"),
                }
            })
            .await
            .expect("the Task replay must reach the order check");
            drop(replay);

            let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert_eq!(projection.fenced_delivery_generation(&second), Some("old"));
            transport
                .connections
                .renew(node, "replacement")
                .expect("canceling an order check must keep the current subscription");

            let mut seen = std::collections::HashSet::new();
            for _ in 0..tasks.len() {
                let offer = receive(&mut replacement).await;
                let id = offer.delivery_id.strip_prefix("delivery:").unwrap();
                if id == "second" {
                    assert!(seen.contains("first"), "the earlier Task must arrive first");
                }
                assert!(seen.insert(id.to_owned()), "duplicate offer for {id}");
                record_handoff(id).await;
            }
            assert_eq!(
                seen,
                tasks
                    .iter()
                    .map(|(_, command, _)| (*command).to_owned())
                    .collect()
            );
            transport.connections.renew(node, "replacement").unwrap();
            return;
        }
        ReconnectOrder::CanceledReplay => {
            let run = RunId("team-z".into());
            let committed = Arc::new(tokio::sync::Notify::new());
            *transport.connections.recovery_commit_pause.lock().unwrap() =
                Some((Arc::clone(&committed), Arc::new(tokio::sync::Notify::new())));
            let mut replay = Box::pin(crate::run_commands::create_task_with_authority(
                &transport.lifecycle,
                &transport.connections,
                RunPrincipal::Member {
                    placement_event: None,
                    run: run.clone(),
                    member: member.clone(),
                    role: role.clone(),
                    binding: binding.clone(),
                },
                CreateAssignmentRequest {
                    run_id: run.0.clone(),
                    command_id: "first".into(),
                    member_id: member.0.clone(),
                    summary: "first".into(),
                    acceptance_criteria: vec!["Deliver once".into()],
                    ..Default::default()
                },
                None,
                None,
            ));
            tokio::time::timeout_at(deadline, async {
                tokio::select! {
                    result = &mut replay => panic!("Task replay completed before cancellation: {result:?}"),
                    () = committed.notified() => {}
                }
            }).await.unwrap();
            let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert_eq!(
                projection.fenced_delivery_generation(&DeliveryId("delivery:first".into())),
                Some("replacement")
            );

            drop(replay);
            // Keep the old subscription open until the canceled request retires it.
            assert!(
                transport.connections.renew(node, "replacement").is_err(),
                "the canceled request must retire its generation before another Task can use it"
            );
            assert!(
                tokio::time::timeout_at(deadline, replacement.next())
                    .await
                    .unwrap()
                    .is_none()
            );
            drop(replacement);
            replacement = connect("after-cancel", &binding);
        }
        ReconnectOrder::Publishing => {
            let run = RunId("team-z".into());
            let first = DeliveryId("delivery:first".into());
            let mut reservation = None;
            let replay = transport
                .lifecycle
                .create_task_with_fenced_delivery_ordered(
                    &RunCommand {
                        run: &run,
                        command_id: "first",
                        occurred_at: 2,
                    },
                    &RunPrincipal::Member {
                        placement_event: None,
                        run: run.clone(),
                        member: member.clone(),
                        role: role.clone(),
                        binding: binding.clone(),
                    },
                    Task {
                        id: TaskId("task:first".into()),
                        member: member.clone(),
                        summary: "first".into(),
                        touching: vec![],
                        acceptance: vec!["Deliver once".into()],
                    },
                    azami_storage::TaskOfferChecks {
                        order_probe: Some(&transport.connections.task_order_probe()),
                        ..Default::default()
                    },
                    |destination, previous| {
                        let reserved = transport.connections.reserve_tracked_task_offer(
                            &first,
                            destination,
                            previous,
                            None,
                        )?;
                        let generation = reserved.generation.clone();
                        reservation = Some(reserved);
                        Ok((generation, true))
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                replay.projection.fenced_delivery_generation(&first),
                Some("replacement")
            );

            // Leave A committed but unpublished. An unrelated window must still get its offer.
            assert_eq!(
                receive(&mut replacement).await.delivery_id,
                "delivery:unrelated"
            );
            record_handoff("unrelated").await;
            tasks.pop();
            let offer = crate::run_commands::task_offer(
                &run,
                "first",
                "task:first",
                "member",
                &binding,
                "first".into(),
            );
            assert!(matches!(
                transport
                    .connections
                    .dispatch_task_offer(&transport.lifecycle, reservation.unwrap(), offer, |_| {},)
                    .await,
                super::super::TaskOfferDispatch::Queued
            ));
        }
    }
    for (team, command, _) in tasks {
        let delivery = DeliveryId(format!("delivery:{command}"));
        let offer = receive(&mut replacement).await;
        assert_eq!(offer.run_id, team);
        assert_eq!(offer.delivery_id, delivery.0);
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff));
        record_handoff(command).await;
    }
    if case == ReconnectOrder::CanceledReplay {
        let pending = storage
            .scan_delivery_recovery(node, "next-generation", 0, &mut Default::default())
            .await
            .unwrap()
            .reoffers;
        assert!(pending.is_empty());
    }
}
