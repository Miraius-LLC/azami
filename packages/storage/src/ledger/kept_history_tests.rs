use crate::ObservedRebindSource;

use super::{
    delivery_scan_tests::{append_events, scan_binding, scan_storage},
    member_discovery_tests::{counted, counted_rows, seed},
    *,
};

const ORIGIN: &str = "https://ledger.example";
const CREDENTIAL: [u8; 32] = [7; 32];

fn issue(id: &str) -> (String, RunTransition) {
    let member = MemberId("member".into());
    (
        id.into(),
        RunTransition::IssueTask {
            by: member.clone(),
            task: Task {
                id: TaskId(format!("task:{id}")),
                member,
                summary: "Continue after the window moves".into(),
                touching: vec![],
                acceptance: vec!["Report once".into()],
            },
        },
    )
}

async fn assert_history_is_current(storage: &Storage, team: &RunId, binding: &SeatBinding) {
    let events: Vec<_> = storage
        .read_run_events(team)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.entry.event)
        .collect();
    let expected = Run::replay(&events).unwrap();
    storage
        .with_run_history(team, |run, history| {
            assert_eq!(run, &expected);
            assert_eq!(history.iter().count(), events.len());
            let seat = run.seat_binding(&MemberId("member".into())).unwrap();
            assert_eq!(seat.session_id, binding.session_id);
        })
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn sqlite_observed_rebind_reads_only_new_events() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    observed_rebind_reads_only_new_events(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_observed_rebind_reads_only_new_events() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    observed_rebind_reads_only_new_events(database.url()).await;
}

async fn observed_rebind_reads_only_new_events(url: &str) {
    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    crate::test_fixtures::seed_enrolled_worker(&storage, "node", ORIGIN, &CREDENTIAL)
        .await
        .unwrap();
    let binding = scan_binding("node", "pane");
    let team = RunId("moving".into());
    seed(&storage, &team.0, &binding, false).await;
    let messages = (0..200).map(|index| {
        let by = MemberId("member".into());
        (
            format!("message-{index}"),
            RunTransition::RecordMessage { by },
        )
    });
    append_events(&storage, &team.0, &binding, messages).await;
    storage
        .remember_direct_window("node", "pane", &binding.session_id, "window")
        .await
        .unwrap();
    let rebind = async |storage: &Storage, session: &str, confirm: bool| {
        let destination = SeatBinding {
            session_id: session.into(),
            ..binding.clone()
        };
        let source = ObservedRebindSource::Native {
            continues: Some(|_, _, _| true),
            replaced: None,
            current_windows: None,
            checked_snapshot: false,
        };
        storage
            .rebind_observed_window(
                &destination,
                (Some("window"), session, source),
                (ORIGIN, &CREDENTIAL),
                |_| async move { confirm.then_some(()) },
            )
            .await
    };
    storage.with_run_history(&team, |_, _| ()).await.unwrap();
    // Another Storage adds work after this one kept the history.
    append_events(&other, &team.0, &binding, [issue("late")]).await;

    let refused = rebind(&storage, "refused-session", false).await;
    assert!(matches!(refused, Err(LedgerError::TargetSessionIneligible)));
    assert_history_is_current(&storage, &team, &binding).await;

    let (moved, _, rows) = counted_rows(rebind(&storage, "second-session", true)).await;
    assert_eq!(moved.unwrap().retired_placements.len(), 1);
    assert!(rows < 20, "the rebind read {rows} Events");
    let second = SeatBinding {
        session_id: "second-session".into(),
        ..binding.clone()
    };
    assert_history_is_current(&storage, &team, &second).await;
    let recorded = storage.read_run_events(&team).await.unwrap();
    assert_eq!(
        recorded
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::RegisterMessageNotice { .. }
            ))
            .count(),
        1,
        "the Task added by another Storage must wake the new conversation"
    );

    // A Storage without a kept history reads and refuses an unreadable Team.
    let previous = crate::test_fixtures::replace_first_event_schema(&other, &team, 999)
        .await
        .unwrap();
    let cold = Storage::connect(url).await.unwrap();
    let unreadable = rebind(&cold, "third-session", true).await;
    assert!(matches!(
        unreadable,
        Err(LedgerError::UnsupportedSchemaVersion(999))
    ));
    crate::test_fixtures::replace_first_event_schema(&other, &team, previous)
        .await
        .unwrap();
    assert_history_is_current(&cold, &team, &second).await;
}

#[tokio::test]
async fn sqlite_first_input_reads_the_team_once() {
    let fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    first_input_reads_the_team_once(fixture.url()).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_first_input_reads_the_team_once() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    first_input_reads_the_team_once(database.url()).await;
}

async fn first_input_reads_the_team_once(url: &str) {
    let storage = scan_storage(url).await;
    let other = Storage::connect(url).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let binding = SeatBinding {
        session_id: String::new(),
        window_id: Some("fresh-window".into()),
        ..scan_binding("node", "pane")
    };
    let team = "waiting";
    seed(&storage, team, &binding, false).await;
    let cancel = |id: &str| {
        (
            format!("cancel:{id}"),
            RunTransition::CancelTask {
                task: TaskId(format!("task:{id}")),
                reason: "Not needed".into(),
            },
        )
    };
    // Candidates sort by ID here, so the closed Tasks come first.
    for (id, closed) in [("1", true), ("2", true), ("3", false), ("4", false)] {
        let (issued, task) = issue(id);
        let delivery = DeliveryId(format!("delivery:{id}"));
        let registered = RunTransition::RegisterDelivery {
            delivery: delivery.clone(),
            task: TaskId(format!("task:{id}")),
            destination: binding.clone(),
        };
        append_events(
            &storage,
            team,
            &binding,
            [(issued.clone(), task), (delivery.0.clone(), registered)],
        )
        .await;
        register_first_input(&storage, team, &delivery, &issued).await;
        if closed {
            append_events(&storage, team, &binding, [cancel(id)]).await;
        }
    }
    // Another Storage closes one more Task after this one kept the history.
    storage
        .with_run_history(&RunId(team.into()), |_, _| ())
        .await
        .unwrap();
    append_events(&other, team, &binding, [cancel("3")]).await;
    let (offer, reads) = counted(storage.claim_first_input("node", "pane", "fresh-window")).await;
    let offered = offer.unwrap().map(|offer| offer.delivery);
    assert_eq!((offered, reads), (Some("delivery:4".into()), 1));
}

async fn register_first_input(storage: &Storage, team: &str, delivery: &DeliveryId, issued: &str) {
    let sequence = storage
        .delivery_registration_sequence(&DeliveryId(issued.into()))
        .await
        .unwrap()
        .unwrap();
    let mut tx = ledger_write!(storage).await.unwrap();
    let (_, RunTransition::IssueTask { task, .. }) = issue(issued) else {
        unreachable!()
    };
    let team = RunId(team.into());
    messages::direct::first_input::register(&mut tx, &team, &task, delivery, sequence)
        .await
        .unwrap();
    tx.finish(Ok(())).await.unwrap();
}
