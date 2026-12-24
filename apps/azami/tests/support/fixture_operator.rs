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

/// Recreate a historical Team with no originating Node in a disposable Ledger.
#[cfg(unix)]
#[allow(dead_code)]
pub async fn seed_retained_team(
    database: &str,
    request: azami_client::StartRunRequest,
) -> azami_formation::RunId {
    use azami_application::{InitialSeating, RunLifecycle, SeatingCommand};
    use azami_formation::{
        FormationDefinition, MemberId, RoleId, RunId, RunStart, SeatBinding, SeatingActor,
        SeatingChange, TeamName,
    };
    use sha2::{Digest as _, Sha256};

    let storage = azami_storage::Storage::connect(database).await.unwrap();
    let run = RunId(azami_client::start_run_id(&request.command_id));
    let start = RunStart {
        definition: FormationDefinition::from_toml(&request.formation_toml).unwrap(),
        enrolled_create: None,
        definition_digest: hex::encode(Sha256::digest(request.formation_toml.as_bytes())),
        azami_version: env!("CARGO_PKG_VERSION").into(),
        policy_version: "1".into(),
    };
    let seats = request
        .initial_seats
        .into_iter()
        .map(|seat| {
            let target = seat.target.into_option().unwrap();
            SeatingChange::Add {
                role: RoleId(seat.role_id),
                member: MemberId(seat.member_id),
                binding: SeatBinding {
                    node_id: target.node_id,
                    pane_id: target.pane_id,
                    session_id: target.session_id,
                    window_id: target.window_id,
                },
            }
        })
        .collect();
    let operator_id = "operator".to_owned();
    RunLifecycle::new(std::sync::Arc::new(storage))
        .start_named_with_seating(
            &SeatingCommand {
                run: &run,
                command_id: &request.command_id,
                occurred_at: 1,
                actor: &SeatingActor::Operator {
                    operator_id: operator_id.clone(),
                },
            },
            InitialSeating {
                start,
                operator_id,
                communication_tag: None,
                source_run: None,
                seats,
            },
            TeamName::parse(&request.team_name).unwrap(),
            None,
            |_| true,
        )
        .await
        .unwrap();
    run
}
