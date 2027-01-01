use std::time::Instant;

use azami_formation::{DeliveryDeferralReason, DeliveryId, Task, TaskId};

use super::*;
use crate::ledger::member_discovery_tests::counted_rows;

const NODE: &str = "delivery-trial-node";

#[tokio::test]
#[ignore = "structural trial uses nine long Team histories"]
async fn worker_delivery_history_trial_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    trial(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("ledger.sqlite").display()
    ))
    .await;
}

#[tokio::test]
#[ignore = "structural trial requires a dedicated disposable PostgreSQL database"]
async fn worker_delivery_history_trial_postgres() {
    let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    trial(&url).await;
}

async fn issue(storage: &Storage, seat: &Seat, command: &str) {
    let member = &seat.placement.seat.member;
    let entry = NewLedgerEvent {
        event_id: format!("{command}-event"),
        occurred_at: 9,
        source_at: None,
        actor: LedgerActor {
            expected_placement_event: None,
            member: Some(member.clone()),
            role: Some(seat.placement.seat.role.clone()),
            session_id: Some(seat.binding.session_id.clone()),
        },
        node_id: None,
        command_id: Some(command.into()),
        causation_id: None,
        event: RunEvent {
            run: seat.team(),
            transition: RunTransition::IssueTask {
                by: member.clone(),
                task: Task {
                    id: TaskId(command.into()),
                    member: member.clone(),
                    summary: "Check the delivery history".into(),
                    touching: Vec::new(),
                    acceptance: vec!["Record the deferral or find the original offer".into()],
                },
            },
        },
    };
    storage
        .append_task_fenced_delivery_ordered(
            &entry,
            &seat.binding,
            crate::TaskOfferChecks::default(),
            |_, _| Ok(("original".into(), true)),
        )
        .await
        .unwrap();
}

async fn marker(storage: &Storage, sql: &'static str) {
    if let Pool::Postgres(pool) = &storage.pool {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
}

async fn trial(url: &str) {
    let seed = Storage::open_ledger(url, MigrationMode::Explicit)
        .await
        .unwrap();
    let _reader = seed.register_ledger_reader().await.unwrap();
    worker(&seed, NODE, 1).await;
    let mut seats = Vec::new();
    for index in 0..9 {
        let team = format!("run:delivery-trial-{index}");
        let [lead, _] = seed_team(&seed, &team, "owner", NODE, 1).await;
        issue(&seed, &lead, &format!("trial-task-{index}")).await;
        writer_trial::fill_history(
            &seed,
            &lead.team(),
            if index == 0 { 40_000 } else { 5_000 },
            &format!("trial-fill-{index}-"),
        )
        .await;
        seats.push(lead);
    }
    let storage = Storage::connect(url).await.unwrap();
    for seat in &seats {
        let mut writer = storage.begin_ledger_write().await.unwrap();
        writer.0.current_writer_history(&seat.team()).await.unwrap();
        writer.finish(Ok(())).await.unwrap();
    }

    let delivery = DeliveryId("delivery:trial-task-0".into());
    marker(&storage, "SELECT 'azami_d1_begin'").await;
    let started = Instant::now();
    let (result, reads, rows) = counted_rows(storage.append_worker_deferral_with_credential(
        &delivery,
        (NODE, "original"),
        DeliveryDeferralReason::NoEligibleNativeRoute,
        10,
        (None, Some((ORIGIN, &seats[0].digest)), None, None),
        || Ok(()),
    ))
    .await;
    let elapsed = started.elapsed().as_nanos();
    marker(&storage, "SELECT 'azami_d1_end'").await;
    assert_eq!(
        result.unwrap().unwrap().0,
        "worker-delivery-deferral:delivery:trial-task-0"
    );
    println!("azami_sample d1 {elapsed} {reads} {rows}");

    // Refresh the measured cache after D1, then commit a suffix without it.
    let mut writer = storage.begin_ledger_write().await.unwrap();
    writer
        .0
        .current_writer_history(&seats[0].team())
        .await
        .unwrap();
    writer.finish(Ok(())).await.unwrap();
    issue(&seed, &seats[8], "trial-task-new").await;
    marker(&storage, "SELECT 'azami_d2_begin'").await;
    let started = Instant::now();
    let (result, reads, rows) = counted_rows(storage.scan_delivery_recovery(
        NODE,
        "replacement",
        0,
        &mut std::collections::HashSet::new(),
    ))
    .await;
    let elapsed = started.elapsed().as_nanos();
    marker(&storage, "SELECT 'azami_d2_end'").await;
    let offers = result.unwrap().reoffers;
    let expected: Vec<_> = (1..9)
        .map(|index| format!("delivery:trial-task-{index}"))
        .chain(["delivery:trial-task-new".into()])
        .collect();
    assert_eq!(
        offers
            .iter()
            .map(|offer| offer.delivery.0.clone())
            .collect::<Vec<_>>(),
        expected,
    );
    assert!(
        offers
            .iter()
            .all(|offer| offer.previous_generation == "original")
    );
    println!("azami_sample d2 {elapsed} {reads} {rows}");
}
