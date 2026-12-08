use azami_storage::{MigrationMode, Storage, WorkerPairingOutcome as Outcome};

#[tokio::test]
async fn registration_survives_reopen_and_pairing_is_consumed_only_once() {
    let root = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        root.path().join("workers.db").display()
    );
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let origin = "https://example.com";
    let pairing = [1; 32];
    let first = [2; 32];
    let second = [3; 32];
    assert!(
        storage
            .create_worker_pairing("node-1", origin, &pairing, 20)
            .await
            .unwrap()
    );
    assert!(
        !storage
            .create_worker_pairing("node-1", origin, &[9; 32], 20)
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .redeem_worker_pairing("https://other.example", &pairing, &first, 10)
            .await
            .unwrap(),
        Outcome::Invalid
    );

    let (left, right) = tokio::join!(
        storage.redeem_worker_pairing(origin, &pairing, &first, 10),
        storage.redeem_worker_pairing(origin, &pairing, &second, 10)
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

    let storage = Storage::connect(&url).await.unwrap();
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
            .redeem_worker_pairing(origin, &pairing, &[8; 32], 10)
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
    let root = tempfile::tempdir().unwrap();
    let url = format!(
        "sqlite://{}?mode=rwc",
        root.path().join("workers.db").display()
    );
    let storage = Storage::connect(&url).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let origin = "https://example.com";
    assert!(
        storage
            .create_worker_pairing("expired", origin, &[1; 32], 5)
            .await
            .unwrap()
    );
    assert!(
        storage
            .create_worker_pairing("revoked", origin, &[2; 32], 20)
            .await
            .unwrap()
    );
    assert!(storage.revoke_worker_registration("revoked").await.unwrap());
    for (pairing, outcome) in [([1; 32], Outcome::Expired), ([2; 32], Outcome::Revoked)] {
        assert_eq!(
            storage
                .redeem_worker_pairing(origin, &pairing, &[3; 32], 5)
                .await
                .unwrap(),
            outcome
        );
    }
}
