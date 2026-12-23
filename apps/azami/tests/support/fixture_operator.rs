use std::path::Path;

#[cfg(windows)]
type FixtureKeyring = azami_config::OsKeyring;

// A Unix fixture can prepare the protected-file store without writing the
// real user's keychain. The child CLI still resolves its normal saved source.
#[cfg(not(windows))]
struct FixtureKeyring;

#[cfg(not(windows))]
impl azami_config::CredentialKeyring for FixtureKeyring {
    fn read(
        &self,
        _: &azami_config::CredentialTarget,
    ) -> Result<Option<azami_config::SecretString>, azami_config::KeyringError> {
        Ok(None)
    }

    fn write(
        &self,
        _: &azami_config::CredentialTarget,
        _: &azami_config::SecretString,
    ) -> Result<(), azami_config::KeyringError> {
        Err(azami_config::KeyringError::Unavailable)
    }
}

/// Hold a disposable saved Client credential for the fixture's exact origin.
pub struct FixtureOperator {
    store: azami_config::CredentialStore<FixtureKeyring>,
    target: azami_config::CredentialTarget,
}

impl FixtureOperator {
    #[cfg(not(windows))]
    #[allow(dead_code)]
    pub fn save_worker(root: &Path, origin: &str, bearer: azami_config::SecretString) {
        let store = azami_config::CredentialStore::new(
            Some(root.join("data/azami/credentials")),
            FixtureKeyring,
        );
        let target =
            azami_config::CredentialTarget::new(origin, azami_config::CredentialScope::Worker)
                .unwrap();
        store.save_enrollment(&target, Ok(bearer)).unwrap();
        azami_config::save_worker_origin(&root.join("config/azami/worker-origin"), origin).unwrap();
    }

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
                &format!("client:{}", hex::encode(digest)),
                origin,
                &digest,
            )
            .await
            .unwrap();
        }
    }

    #[allow(dead_code)] // Some fixture binaries only register an Operator through Storage.
    fn new(root: &Path, origin: &str) -> Self {
        #[cfg(not(windows))]
        let keyring = FixtureKeyring;
        #[cfg(windows)]
        let keyring = azami_config::OsKeyring;
        let store =
            azami_config::CredentialStore::new(Some(root.join("data/azami/credentials")), keyring);
        let target =
            azami_config::CredentialTarget::new(origin, azami_config::CredentialScope::Client)
                .unwrap();
        Self { store, target }
    }

    #[allow(dead_code)] // Some binaries only register through Storage.
    pub fn save(root: &Path, origin: &str, bearer: &str) -> Self {
        let fixture = Self::new(root, origin);
        assert!(fixture.store.resolve(&fixture.target).unwrap().is_none());
        fixture.replace(bearer);
        fixture
    }

    #[allow(dead_code)] // Some fixture binaries only register an Operator through Storage.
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
        #[cfg(not(windows))]
        let _ = self.store.forget_client(self.target.origin().as_str());
        #[cfg(windows)]
        {
            use azami_config::CredentialKeyring as _;
            let _ = azami_config::OsKeyring.forget(&self.target);
        }
    }
}
