//! Code-enrollment setup for test Ledgers whose tests exercise Worker RPCs.

use azami_config::SecretString;
use azami_storage::{
    MigrationMode, Storage,
    code_enrollment::{Decision, Lookup, Proof, Registry, Reply, Request, Scope, Start, State},
};
use sha2::{Digest as _, Sha256};

pub struct EnrolledWorker {
    pub node_id: String,
    pub credential: SecretString,
}

#[allow(dead_code)]
pub async fn seed(database_url: &str, origin: &str) -> EnrolledWorker {
    use sha2::{Digest as _, Sha256};

    let storage =
        azami_storage::Storage::open_ledger(database_url, azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random).unwrap();
    let bearer = hex::encode(random);
    let digest = Sha256::digest(bearer.as_bytes()).into();
    let node_id = format!("node:{}", hex::encode(digest));
    azami_storage::test_fixtures::seed_enrolled_worker(&storage, &node_id, origin, &digest)
        .await
        .unwrap();
    EnrolledWorker {
        node_id,
        credential: bearer.into(),
    }
}

#[allow(dead_code)]
pub async fn register(database_url: &str, origin: &str, bootstrap: &str) -> EnrolledWorker {
    let storage = Storage::open_ledger(database_url, MigrationMode::Explicit)
        .await
        .unwrap();
    let authority = Sha256::digest(bootstrap.as_bytes()).into();
    let key = [42; 32];
    storage
        .configure_enrollment_registry(Some(&authority), Some(&key), false)
        .await
        .unwrap();
    let mut random = [0_u8; 32];
    getrandom::fill(&mut random).unwrap();
    let bearer = hex::encode(random);
    let requester = Sha256::digest([b"requester:".as_slice(), &random].concat()).into();
    let candidates = || vec![(Scope::Worker, Sha256::digest(bearer.as_bytes()).into())];
    let request = |operation| {
        storage.code_enrollment(
            Registry {
                origin,
                source: origin,
                code_key: &key,
            },
            operation,
        )
    };
    let Reply::Started(started) = request(Request::Start(Start {
        id: &bearer,
        requester,
        candidates: candidates(),
        label: None,
        replacement: None,
        current_worker: None,
    }))
    .await
    .unwrap()
    .unwrap() else {
        panic!("expected code enrollment attempt");
    };
    let Reply::Preview(preview) = request(Request::Preview {
        authority,
        code: started.code.as_deref().unwrap(),
    })
    .await
    .unwrap()
    .unwrap() else {
        panic!("expected a local approval preview");
    };
    assert!(matches!(request(Request::Decide {
        authority,
        handle: &preview.handle,
        decision: Decision::Approve(started.phrase.as_deref().unwrap()),
    }).await.unwrap().unwrap(), Reply::Attempt(attempt) if attempt.state == State::Approved));
    let Reply::Completed { attempt, .. } = request(Request::Complete(
        Proof {
            lookup: Lookup::Attempt(&started.attempt.id),
            requester: Some(requester),
        },
        candidates(),
    ))
    .await
    .unwrap()
    .unwrap() else {
        panic!("expected completed code enrollment");
    };
    assert_eq!(attempt.state, State::Active);
    EnrolledWorker {
        node_id: attempt.effects.into_iter().next().unwrap().node_id.unwrap(),
        credential: bearer.into(),
    }
}
