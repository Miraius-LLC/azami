// Include from an azami-storage unit test module in a disposable checkout.
use crate::{MigrationMode, Storage, test_postgres_url};
use sqlx::PgPool;
use std::time::{Duration, Instant};

async fn elapsed_ms(url: &str, guarded: bool) -> f64 {
    let budget = Duration::from_secs(10);
    let mode = MigrationMode::Startup { budget };
    let start = Instant::now();
    let storage = if guarded {
        Storage::open_ledger(url, mode).await.unwrap()
    } else {
        let storage = Storage::connect_with_timeout(url, budget).await.unwrap();
        storage.migrate(mode).await.unwrap();
        storage
    };
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    drop(storage);
    elapsed
}

#[tokio::test]
#[ignore = "local disposable startup latency fixture"]
async fn measure_guard_startup() {
    let scratch = tempfile::tempdir().unwrap();
    let sqlite = format!("sqlite://{}/ledger?mode=rwc", scratch.path().display());
    let postgres = test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
    let pool = PgPool::connect(&postgres).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_guard_timing")
        .execute(&pool)
        .await
        .unwrap();
    let mut postgres = url::Url::parse(&postgres).unwrap();
    postgres
        .query_pairs_mut()
        .append_pair("options", "-c search_path=azami_guard_timing");

    for (backend, url) in [("sqlite", sqlite.as_str()), ("postgres", postgres.as_str())] {
        Storage::open_ledger(url, MigrationMode::Explicit)
            .await
            .unwrap();
        for (scenario, right_guarded) in [("A/A", false), ("A/B", true)] {
            for pair in 1..=8 {
                let (a_ms, other_ms) = if pair % 2 == 1 {
                    (
                        elapsed_ms(url, false).await,
                        elapsed_ms(url, right_guarded).await,
                    )
                } else {
                    let other = elapsed_ms(url, right_guarded).await;
                    (elapsed_ms(url, false).await, other)
                };
                println!(
                    "{}",
                    serde_json::json!({"backend": backend, "scenario": scenario,
                        "pair": pair, "a_ms": a_ms, "other_ms": other_ms})
                );
            }
        }
    }
    sqlx::query("DROP SCHEMA azami_guard_timing CASCADE")
        .execute(&pool)
        .await
        .unwrap();
}
