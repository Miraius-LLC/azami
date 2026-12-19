use std::path::Path;

/// Hold a disposable saved Client credential for the fixture's exact origin.
pub struct FixtureOperator {
    store: azami_config::CredentialStore,
    target: azami_config::CredentialTarget,
}

impl FixtureOperator {
    #[allow(dead_code)] // This fixture module also serves fake RPC peers.
    pub async fn register(database_url: &str, origin: &str, bearer: &str) {
        use sha2::{Digest as _, Sha256};
        let digest = Sha256::digest(bearer).into();
        let storage = azami_storage::Storage::open_ledger(
            database_url,
            azami_storage::MigrationMode::Explicit,
        )
        .await
        .unwrap();
        if !storage
            .authenticate_enrolled_client(origin, &digest)
            .await
            .unwrap()
        {
            azami_storage::test_fixtures::seed_enrolled_client(
                &storage,
                "fixture-client",
                origin,
                &digest,
            )
            .await
            .unwrap();
        }
    }

    pub fn save(root: &Path, origin: &str, bearer: &str) -> Self {
        let store = azami_config::CredentialStore::new(
            Some(root.join("data/azami/credentials")),
            azami_config::OsKeyring,
        );
        let target =
            azami_config::CredentialTarget::new(origin, azami_config::CredentialScope::Client)
                .unwrap();
        assert!(store.resolve(&target).unwrap().is_none());
        let fixture = Self { store, target };
        fixture.replace(bearer);
        fixture
    }

    pub fn replace(&self, bearer: &str) {
        self.store
            .save_enrollment(&self.target, Ok(bearer.to_owned().into()))
            .unwrap();
    }
}

#[cfg(unix)]
#[allow(dead_code)]
impl FixtureOperator {
    pub fn clear(&self) {
        self.store
            .forget_client(self.target.origin().as_str())
            .unwrap();
        assert!(self.store.resolve(&self.target).unwrap().is_none());
    }
}

impl Drop for FixtureOperator {
    fn drop(&mut self) {
        let _ = self.store.forget_client(self.target.origin().as_str());
    }
}
