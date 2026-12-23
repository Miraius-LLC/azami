use super::{
    member_discovery_tests::{counted, seed},
    *,
};

#[tokio::test]
async fn a_page_of_cancelled_recoveries_replays_its_team_once() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let team = "team";
    seed(&storage, team, &binding, false).await;
    let member = MemberId("member".into());
    for index in 0..=32 {
        let task = TaskId(format!("task:{index}"));
        let delivery = DeliveryId(format!("delivery:{index}"));
        append_events(
            &storage,
            team,
            &binding,
            [
                (
                    format!("issue-{index}"),
                    RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: task.clone(),
                            member: member.clone(),
                            summary: "Check once".into(),
                            touching: vec![],
                            acceptance: vec!["One result".into()],
                        },
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task: task.clone(),
                        destination: binding.clone(),
                    },
                ),
                (
                    format!("defer-{index}"),
                    RunTransition::DeferDelivery {
                        delivery,
                        generation: None,
                        reason: DeliveryDeferralReason::WorkerUnavailable,
                    },
                ),
            ],
        )
        .await;
        if index < 32 {
            append_events(
                &storage,
                team,
                &binding,
                [(
                    format!("cancel-{index}"),
                    RunTransition::CancelTask {
                        task,
                        reason: "Cancelled before its check".into(),
                    },
                )],
            )
            .await;
        }
    }
    let mut skipped = HashSet::new();
    let (page, restores) =
        counted(storage.deferred_delivery_candidates(&binding.node_id, 0, &mut skipped)).await;
    let (cursor, page) = page.unwrap();
    assert_eq!(restores, 1);
    assert!(page.is_empty());
    assert!(cursor > 0);
    let (page, restores) =
        counted(storage.deferred_delivery_candidates(&binding.node_id, cursor, &mut skipped)).await;
    let (_, page) = page.unwrap();
    assert_eq!(restores, 1);
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].delivery.0, "delivery:32");
}

#[tokio::test]
async fn candidate_pages_restore_each_team_once_in_registration_order() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    storage
        .migrate(crate::MigrationMode::Explicit)
        .await
        .unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    let member = MemberId("member".into());
    for team in ["team-a", "team-b"] {
        seed(&storage, team, &binding, false).await;
    }

    let registrations = [("team-a", "a1"), ("team-b", "b1"), ("team-a", "a2")];
    for (team, name) in registrations {
        let task = TaskId(format!("task:{name}"));
        let delivery = DeliveryId(format!("delivery:{name}"));
        append_events(
            &storage,
            team,
            &binding,
            [
                (
                    format!("issue-{name}"),
                    RunTransition::IssueTask {
                        by: member.clone(),
                        task: Task {
                            id: task.clone(),
                            member: member.clone(),
                            summary: "Complete the fixture Task".into(),
                            touching: vec![],
                            acceptance: vec!["Return a report".into()],
                        },
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        task,
                        destination: binding.clone(),
                    },
                ),
                (
                    format!("defer-{name}"),
                    RunTransition::DeferDelivery {
                        delivery,
                        generation: None,
                        reason: DeliveryDeferralReason::WorkerUnavailable,
                    },
                ),
            ],
        )
        .await;
    }

    let mut skipped = HashSet::new();
    let (result, deferred_restores) =
        counted(storage.deferred_delivery_candidates(&binding.node_id, 0, &mut skipped)).await;
    let (cursor, page) = result.unwrap();
    assert_eq!(
        page.iter()
            .map(|entry| entry.delivery.0.as_str())
            .collect::<Vec<_>>(),
        ["delivery:a1", "delivery:b1", "delivery:a2"]
    );
    assert!(cursor > 0);

    for (team, name) in registrations {
        let task = TaskId(format!("task:{name}"));
        let delivery = DeliveryId(format!("delivery:cancel:{name}"));
        append_events(
            &storage,
            team,
            &binding,
            [
                (
                    format!("cancel-{name}"),
                    RunTransition::CancelTask {
                        task: task.clone(),
                        reason: "Cancelled in the fixture".into(),
                    },
                ),
                (
                    delivery.0.clone(),
                    RunTransition::RegisterCancellationNotice {
                        delivery,
                        task,
                        member: member.clone(),
                        destination: Some(binding.clone()),
                    },
                ),
            ],
        )
        .await;
    }

    let (result, restores) = counted(storage.cancellation_offer_candidates(
        &binding.node_id,
        "generation",
        0,
        &mut skipped,
    ))
    .await;
    let (cursor, page) = result.unwrap();
    assert_eq!(
        page.iter()
            .map(|entry| entry.delivery.0.as_str())
            .collect::<Vec<_>>(),
        [
            "delivery:cancel:a1",
            "delivery:cancel:b1",
            "delivery:cancel:a2"
        ]
    );
    assert_eq!(
        (deferred_restores, restores),
        (2, 2),
        "restore once for each Team on each deferred and cancellation page"
    );
    assert!(cursor > 0);

    append_events(
        &storage,
        "team-a",
        &binding,
        [(
            "suppress-a1".into(),
            RunTransition::DeferDelivery {
                delivery: DeliveryId("delivery:cancel:a1".into()),
                generation: None,
                reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
            },
        )],
    )
    .await;
    append_events(
        &storage,
        "team-b",
        &binding,
        [("end-b".into(), RunTransition::End)],
    )
    .await;
    let (result, restores) = counted(storage.cancellation_offer_candidates(
        &binding.node_id,
        "generation",
        0,
        &mut skipped,
    ))
    .await;
    let (_, page) = result.unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].delivery.0, "delivery:cancel:a2");
    assert_eq!(
        restores, 2,
        "a fresh snapshot observes changes after the previous page"
    );
    assert!(
        storage
            .deferred_delivery_candidates(&binding.node_id, 0, &mut skipped)
            .await
            .unwrap()
            .1
            .is_empty(),
        "cancelled Tasks stay ineligible for deferred recovery"
    );
    assert!(skipped.is_empty());
}

pub(super) async fn append_events(
    storage: &Storage,
    team: &str,
    binding: &SeatBinding,
    entries: impl IntoIterator<Item = (String, RunTransition)>,
) {
    let mut transaction = storage.begin_ledger_write().await.unwrap();
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    for (event_id, transition) in entries {
        let provenance = requires_lifecycle_actor(&transition).then_some(&actor);
        append(
            transaction.connection(),
            &NewLedgerEvent {
                command_id: Some(event_id.clone()),
                node_id: Some(binding.node_id.clone()),
                event_id,
                occurred_at: 1,
                source_at: None,
                actor: LedgerActor::default(),
                causation_id: None,
                event: RunEvent {
                    run: RunId(team.into()),
                    transition,
                },
            },
            provenance,
            None,
            None,
        )
        .await
        .unwrap();
    }
    transaction.finish(Ok(())).await.unwrap();
}
