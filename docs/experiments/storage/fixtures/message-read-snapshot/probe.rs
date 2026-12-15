use std::time::{Duration, Instant};

use super::*;
use crate::ledger::member_discovery_tests::counted;

#[tokio::test]
async fn measure_read_and_notice_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Storage::connect(&format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("probe.sqlite").display()
    ))
    .await
    .unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "node", 1).await;
    let [a, _] = seed_team(&storage, "run:a", "owner", "node", 1).await;
    let [b, _] = seed_team(&storage, "run:b", "owner", "node", 1).await;
    let route = |seat: &Seat| MessageRoute::TeamCoordinator(seat.team());
    let first = send(&storage, &b, route(&a), "First").await;
    let second = send(&storage, &a, route(&b), "Second").await;
    let third = send(&storage, &b, route(&a), "Third").await;
    let mut writer = storage.begin_ledger_write().await.unwrap();
    execute!(&mut writer, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 2000000000000").execute(conn)
    })
    .unwrap();
    writer.finish(Ok(())).await.unwrap();
    let mut expected = [first.id.as_str(), second.id.as_str(), third.id.as_str()];
    expected.sort_unstable();
    println!("iteration,operation,condition,microseconds,history_reads,writer_us");

    for index in 0..14 {
        for operation in ["exact", "inbox"] {
            for concurrent in [index % 2 == 1, index % 2 == 0] {
                let read = || async {
                    match operation {
                        "exact" => {
                            let item = storage.read_message(a.scope(), &first.id).await.unwrap();
                            assert_eq!(item.receipt.id, first.id);
                            assert_eq!(item.body.as_deref(), Some("First"));
                        }
                        _ => {
                            let page = storage
                                .message_inbox(a.scope(), None, Some(1))
                                .await
                                .unwrap();
                            assert!(page.next.is_some());
                            assert_eq!(page.messages.len(), 1);
                            assert_eq!(page.messages[0].receipt.id, third.id);
                            assert_eq!(page.messages[0].body.as_deref(), Some("Third"));
                        }
                    }
                };
                let (elapsed, hold) = if concurrent {
                    let mut writer = storage.begin_ledger_write().await.unwrap();
                    execute!(&mut writer, |conn| {
                        sqlx::query("UPDATE azami_messages SET accepted_ms = accepted_ms + 1")
                            .execute(conn)
                    })
                    .unwrap();
                    let start = Instant::now();
                    tokio::join!(
                        async {
                            read().await;
                            start.elapsed().as_micros()
                        },
                        async {
                            tokio::time::sleep(Duration::from_millis(50)).await;
                            writer.finish(Ok(())).await.unwrap();
                            start.elapsed().as_micros()
                        }
                    )
                } else {
                    let start = Instant::now();
                    read().await;
                    (start.elapsed().as_micros(), 0)
                };
                if index >= 2 {
                    let condition = if concurrent { "writer" } else { "idle" };
                    println!("{index},{operation},{condition},{elapsed},,{hold}");
                }
            }
        }
        let start = Instant::now();
        let (offers, restores) =
            counted(storage.message_notice_candidates("node", "generation")).await;
        let elapsed = start.elapsed().as_micros();
        let offers = offers.unwrap();
        assert_eq!(
            offers
                .iter()
                .map(|offer| offer.message_id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(offers.iter().all(|offer| offer.attempt == 0));
        if index >= 2 {
            println!("{index},notice,idle,{elapsed},{restores},0");
        }
    }
}
