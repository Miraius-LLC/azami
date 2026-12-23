// Measure the fixture futures without polling the known overflowing variant.
const path = "packages/storage/src/ledger/member_discovery_tests.rs";
const source = await Bun.file(path).text();
const original = `#[tokio::test]
async fn member_discovery_history_and_command_exchange_budgets_are_constant() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    discovery_exchange_contract(Storage::connect(sqlite_fixture.url()).await.unwrap()).await;
}`;
if (source.split(original).length !== 2) throw Error("Expected the original fixture");
const probe = `#[tokio::test]
async fn member_discovery_history_and_command_exchange_budgets_are_constant() {
    use std::mem::{size_of, size_of_val};

    println!("LAYOUT fixture_body {}", size_of_val(&fixture_body()));
    println!("LAYOUT current_seat {}", size_of::<super::enrolled_seats::CurrentSeat>());
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
    let binding = SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: "pane".into(),
        session_id: "session".into(),
    };
    println!("LAYOUT current_seat_discovery_contract {}", size_of_val(&current_seat_discovery_contract(
        &storage, &binding, ("https://discovery.example.test", &[43; 32]),
    )));
    println!("LAYOUT discovery_exchange_contract {}", size_of_val(&discovery_exchange_contract(storage)));
}

async fn fixture_body() {
    let sqlite_fixture = crate::test_fixtures::SqliteFixture::new().await.unwrap();
    discovery_exchange_contract(Storage::connect(sqlite_fixture.url()).await.unwrap()).await;
}`;
await Bun.write(path, source.replace(original, probe));
