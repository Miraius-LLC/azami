use azami_storage::{MigrationMode, Storage, WorkerPairingOutcome as Outcome};

#[tokio::test]
async fn registration_survives_reopen_and_pairing_is_consumed_only_once() {
    let (_root, url) = sqlite_worker_registry();
    registration_contract(&url).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_worker_registration_survives_reopen_and_pairing_is_consumed_only_once() {
    registration_contract(&postgres_url()).await;
}

async fn registration_contract(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let origin = "https://example.com";
    let pairing = [1; 32];
    let first = [2; 32];
    let second = [3; 32];
    assert!(
        storage
            .create_worker_pairing(
                "node-1",
                origin,
                &pairing,
                std::time::Duration::from_secs(60)
            )
            .await
            .unwrap()
    );
    assert!(
        !storage
            .create_worker_pairing(
                "node-1",
                origin,
                &[9; 32],
                std::time::Duration::from_secs(60)
            )
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing("https://other.example", &pairing, &first)
            .await
            .unwrap(),
        Outcome::Invalid
    );

    let (left, right) = tokio::join!(
        storage.redeem_worker_pairing(origin, &pairing, &first),
        storage.redeem_worker_pairing(origin, &pairing, &second)
    );
    let (left, right) = (left.unwrap(), right.unwrap());
    let node = Some("node-1".to_owned());
    let active = match (left, right) {
        (Outcome::Enrolled(id), Outcome::Invalid) => {
            assert_eq!(Some(id), node);
            first
        }
        (Outcome::Invalid, Outcome::Enrolled(id)) => {
            assert_eq!(Some(id), node);
            second
        }
        result => panic!("expected one enrollment, got {result:?}"),
    };
    drop(storage);

    let storage = Storage::connect(url).await.unwrap();
    assert_eq!(
        storage.authenticate_worker(origin, &active).await.unwrap(),
        node
    );
    assert_eq!(
        storage
            .authenticate_worker("https://other.example", &active)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(origin, &pairing, &[8; 32])
            .await
            .unwrap(),
        Outcome::Invalid
    );
    assert!(storage.revoke_worker_registration("node-1").await.unwrap());
    assert_eq!(
        storage.authenticate_worker(origin, &active).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn expired_and_revoked_links_cannot_enroll_a_worker() {
    let (_root, url) = sqlite_worker_registry();
    pairing_rejections_contract(&url).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_expired_and_revoked_links_cannot_enroll_a_worker() {
    pairing_rejections_contract(&postgres_url()).await;
}

async fn pairing_rejections_contract(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let origin = "https://example.com";
    assert!(
        storage
            .create_worker_pairing("expired", origin, &[11; 32], std::time::Duration::ZERO)
            .await
            .unwrap()
    );
    assert!(
        storage
            .create_worker_pairing(
                "revoked",
                origin,
                &[12; 32],
                std::time::Duration::from_secs(60)
            )
            .await
            .unwrap()
    );
    assert!(storage.revoke_worker_registration("revoked").await.unwrap());
    for (pairing, outcome) in [([11; 32], Outcome::Expired), ([12; 32], Outcome::Revoked)] {
        assert_eq!(
            storage
                .redeem_worker_pairing(origin, &pairing, &[13; 32])
                .await
                .unwrap(),
            outcome
        );
    }
}

#[tokio::test]
async fn pairing_lifetime_starts_when_stored() {
    let (_root, url) = sqlite_worker_registry();
    pairing_lifetime_contract(&url).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_pairing_lifetime_starts_when_stored() {
    pairing_lifetime_contract(&postgres_url()).await;
}

async fn pairing_lifetime_contract(url: &str) {
    let storage = Storage::connect(url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let origin = "https://example.com";
    let pairing = [21; 32];
    let worker = [22; 32];
    let lifetime = std::time::Duration::from_secs(30);
    assert!(
        storage
            .create_worker_pairing("pairing-lifetime", origin, &pairing, lifetime)
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing(origin, &pairing, &worker)
            .await
            .unwrap(),
        Outcome::Enrolled("pairing-lifetime".to_owned())
    );
}

fn sqlite_worker_registry() -> (tempfile::TempDir, String) {
    let root = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        root.path().join("workers.db").display()
    );
    (root, url)
}

fn postgres_url() -> String {
    azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL")
        .expect("The PostgreSQL CI step must supply its disposable database URL.")
}
