#[cfg(unix)]
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[cfg(unix)]
use azami_client::code_enrollment::CodeEnrollmentEffect;
#[cfg(unix)]
use azami_config::{Environment, KeyringError, load_worker_origin, save_worker_origin};
#[cfg(unix)]
use std::path::Path;

use super::*;

const ORIGIN: &str = "https://registration.example:8443";
#[cfg(unix)]
const FIXTURE_CODE: &str = "TEST-CODE";
#[cfg(unix)]
const FIXTURE_PHRASE: &str = "fixture blue river";

#[cfg(unix)]
struct FakeRegistry {
    state: Cell<State>,
    start: RefCell<Option<StartCodeEnrollmentRequest>>,
    starts: Cell<usize>,
    complete: Cell<usize>,
    decisions: Cell<usize>,
    status: Cell<usize>,
    resumes: Cell<usize>,
    lose_start: Cell<bool>,
    expire_on_poll: Cell<bool>,
    lose_complete: Cell<bool>,
    lose_decision: Cell<bool>,
    lose_resume: Cell<bool>,
    reject_resume: Cell<bool>,
    revoked: Cell<Option<EnrollmentScope>>,
}

#[cfg(unix)]
impl Default for FakeRegistry {
    fn default() -> Self {
        Self {
            state: Cell::new(State::Pending),
            start: RefCell::default(),
            starts: Cell::new(0),
            complete: Cell::new(0),
            decisions: Cell::new(0),
            status: Cell::new(0),
            resumes: Cell::new(0),
            lose_start: Cell::new(false),
            expire_on_poll: Cell::new(false),
            lose_complete: Cell::new(false),
            lose_decision: Cell::new(false),
            lose_resume: Cell::new(false),
            reject_resume: Cell::new(false),
            revoked: Cell::new(None),
        }
    }
}

#[cfg(unix)]
impl FakeRegistry {
    fn attempt(&self) -> CodeEnrollmentAttempt {
        let start = self.start.borrow();
        CodeEnrollmentAttempt {
            attempt_id: "attempt".into(),
            origin: ORIGIN.into(),
            state: self.state.get().into(),
            expires_at_unix_ms: 9_999_999_999_999,
            effects: start
                .as_ref()
                .unwrap()
                .candidates
                .iter()
                .rev()
                .map(|candidate| {
                    let worker = candidate.scope.as_known() == Some(EnrollmentScope::Worker);
                    CodeEnrollmentEffect {
                        scope: candidate.scope,
                        node_id: worker.then(|| "node:fixture".into()),
                        credential_id: Some(
                            if worker {
                                "worker-public"
                            } else {
                                "operator-public"
                            }
                            .into(),
                        ),
                        ..Default::default()
                    }
                })
                .collect(),
            poll_after_ms: Some(5_000),
            ..Default::default()
        }
    }

    fn verify_proof(&self, proof: &CodeEnrollmentProofRequest) {
        let start = self.start.borrow();
        let start = start.as_ref().unwrap();
        assert_eq!(proof.requester_proof, start.requester_proof);
        match proof.attempt.as_ref().unwrap() {
            AttemptLookup::AttemptId(id) => assert_eq!(id, "attempt"),
            AttemptLookup::StartId(id) => assert_eq!(id, &start.start_id),
        }
    }
}

#[cfg(unix)]
impl Registry for FakeRegistry {
    async fn start(
        &self,
        request: StartCodeEnrollmentRequest,
        _: Option<&SecretString>,
    ) -> Result<StartedEnrollment> {
        self.starts.set(self.starts.get() + 1);
        {
            let mut start = self.start.borrow_mut();
            if let Some(previous) = start.as_ref() {
                assert_eq!(previous, &request);
            } else {
                assert_eq!(request.requester_proof.len(), 32);
                if let [first, second] = request.candidates.as_slice() {
                    assert_ne!(first.bearer_digest, second.bearer_digest);
                }
                *start = Some(request);
            }
        }
        if self.lose_start.replace(false) {
            return Err(ClientError::OutcomeUnknown.into());
        }
        if self.state.get() == State::Expired && self.decisions.get() != 0 {
            return Err(CodeEnrollmentError::Refused {
                reason: azami_client::code_enrollment::Refusal::RequesterProofRejected,
                retry_after_ms: None,
            }
            .into());
        }
        Ok(StartedEnrollment {
            attempt: self.attempt(),
            code: (self.state.get() == State::Pending).then(|| FIXTURE_CODE.into()),
            verification_phrase: (self.state.get() == State::Pending)
                .then(|| FIXTURE_PHRASE.into()),
        })
    }

    async fn poll(&self, proof: CodeEnrollmentProofRequest) -> Result<CodeEnrollmentAttempt> {
        self.verify_proof(&proof);
        if self.expire_on_poll.replace(false) {
            self.state.set(State::Expired);
        }
        Ok(self.attempt())
    }

    async fn resume(&self, proof: CodeEnrollmentProofRequest) -> Result<CodeEnrollmentAttempt> {
        self.verify_proof(&proof);
        self.resumes.set(self.resumes.get() + 1);
        if self.reject_resume.get() {
            return Err(CodeEnrollmentError::Refused {
                reason: azami_client::code_enrollment::Refusal::RequesterProofRejected,
                retry_after_ms: None,
            }
            .into());
        }
        if self.lose_resume.replace(false) {
            return Err(ClientError::DeadlineExceeded.into());
        }
        Ok(self.attempt())
    }

    async fn complete(
        &self,
        request: CompleteCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentAttempt> {
        self.verify_proof(request.proof.as_option().unwrap());
        let start = self.start.borrow();
        let candidates = &start.as_ref().unwrap().candidates;
        assert_eq!(request.candidates.len(), candidates.len());
        for proof in request.candidates {
            let previous = candidates
                .iter()
                .find(|entry| entry.scope == proof.scope)
                .unwrap();
            assert_eq!(&Sha256::digest(proof.bearer)[..], previous.bearer_digest);
        }
        self.complete.set(self.complete.get() + 1);
        self.state.set(State::Active);
        if self.lose_complete.replace(false) {
            self.lose_resume.set(true);
            return Err(ClientError::OutcomeUnknown.into());
        }
        Ok(self.attempt())
    }

    async fn verify_credential(
        &self,
        _: u64,
        scope: EnrollmentScope,
        secret: SecretString,
        expected_node: Option<&str>,
    ) -> Result<()> {
        if self.reject_resume.get() {
            return Err(ClientError::RemoteAuthenticationRejected.into());
        }
        assert_eq!(self.state.get(), State::Active);
        let start = self.start.borrow();
        let expected = start
            .as_ref()
            .unwrap()
            .candidates
            .iter()
            .find(|candidate| candidate.scope.as_known() == Some(scope))
            .unwrap();
        assert_eq!(
            &Sha256::digest(secret.expose_secret())[..],
            expected.bearer_digest
        );
        if scope == EnrollmentScope::Worker {
            assert_eq!(expected_node, Some("node:fixture"));
        }
        if self.revoked.get() == Some(scope) {
            return Err(ClientError::RemoteAuthenticationRejected.into());
        }
        Ok(())
    }
}

#[cfg(unix)]
impl ApprovalRegistry for FakeRegistry {
    async fn preview(
        &self,
        request: PreviewCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentPreview> {
        assert_eq!(request.code, FIXTURE_CODE);
        assert_eq!(self.state.get(), State::Pending);
        Ok(CodeEnrollmentPreview {
            approval_handle: "handle".into(),
            attempt: self.attempt().into(),
            ..Default::default()
        })
    }

    async fn decide(&self, request: DecideCodeEnrollmentRequest) -> Result<CodeEnrollmentAttempt> {
        assert_eq!(request.approval_handle, "handle");
        assert_eq!(request.decision.as_known(), Some(Decision::Approve));
        assert_eq!(request.verification_phrase.as_deref(), Some(FIXTURE_PHRASE));
        self.decisions.set(self.decisions.get() + 1);
        self.state.set(State::Approved);
        if self.lose_decision.replace(false) {
            return Err(ClientError::OutcomeUnknown.into());
        }
        Ok(self.attempt())
    }

    async fn approval_status(
        &self,
        request: CodeEnrollmentApprovalStatusRequest,
    ) -> Result<CodeEnrollmentAttempt> {
        assert_eq!(request.approval_handle, "handle");
        self.status.set(self.status.get() + 1);
        Ok(self.attempt())
    }
}

#[cfg(unix)]
#[derive(Default)]
struct TestTerminal {
    requester_display: Cell<bool>,
    preview: Cell<bool>,
    entered_phrase: Cell<bool>,
    confirm: bool,
}

#[cfg(unix)]
impl EnrollmentTerminal for TestTerminal {
    fn request(&self, origin: &str, code: &SecretString, phrase: &SecretString) -> Result<()> {
        assert_eq!(origin, ORIGIN);
        assert_eq!(code.expose_secret(), FIXTURE_CODE);
        assert_eq!(phrase.expose_secret(), FIXTURE_PHRASE);
        self.requester_display.set(true);
        Ok(())
    }

    async fn code(&self, origin: &str) -> Result<SecretString> {
        assert_eq!(origin, ORIGIN);
        Ok(FIXTURE_CODE.into())
    }

    fn preview(&self, preview: &CodeEnrollmentPreview) -> Result<()> {
        let attempt = preview.attempt.as_option().unwrap();
        assert_eq!(attempt.origin, ORIGIN);
        assert!(!format!("{preview:?}").contains(FIXTURE_PHRASE));
        self.preview.set(true);
        Ok(())
    }

    async fn phrase(&self) -> Result<SecretString> {
        assert!(self.preview.get());
        self.entered_phrase.set(true);
        Ok(FIXTURE_PHRASE.into())
    }

    async fn confirm(&self) -> Result<bool> {
        assert!(self.entered_phrase.get());
        Ok(self.confirm)
    }

    fn approved(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(unix)]
#[derive(Clone, Default)]
struct Keyring {
    shadow: Rc<Cell<bool>>,
    missing_default: Rc<Cell<bool>>,
}

#[cfg(unix)]
impl CredentialKeyring for Keyring {
    fn read(
        &self,
        _: &CredentialTarget,
    ) -> std::result::Result<Option<SecretString>, KeyringError> {
        if self.missing_default.get() {
            return Err(KeyringError::Unavailable);
        }
        Ok(self
            .shadow
            .get()
            .then(|| "existing-operator-fixture".into()))
    }

    fn write(
        &self,
        _: &CredentialTarget,
        _: &SecretString,
    ) -> std::result::Result<(), KeyringError> {
        if self.missing_default.get() {
            return Err(KeyringError::MacWrite {
                stage: azami_config::MacKeychainStage::Open,
                status: -25307,
            });
        }
        // The existing item must not be silently bypassed by a protected file.
        Err(KeyringError::Unavailable)
    }
}

#[cfg(unix)]
fn fixture(directory: &Path) -> (Paths, CredentialStore<Keyring>, Keyring) {
    let config = directory.join("config/azami/config.toml");
    let paths = Paths {
        worker: Some(config.with_file_name("worker-origin")),
        config,
        environment: Environment::default(),
        budget: 1_000,
        token: None,
    };
    let keyring = Keyring::default();
    (
        paths,
        CredentialStore::new(Some(directory.join("credentials")), keyring.clone()),
        keyring,
    )
}

#[tokio::test(start_paused = true)]
#[cfg(unix)]
async fn single_and_combined_enrollment_stage_and_select_the_original_credentials() {
    for scopes in [Scopes::Operator, Scopes::Worker, Scopes::Both] {
        let directory = tempfile::tempdir().unwrap();
        let (paths, store, _) = fixture(directory.path());
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
            scopes,
        };
        let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
        let mut pending = Pending::new(scopes, false, None).unwrap();
        pending.save(&slot).unwrap();
        let terminal = TestTerminal::default();
        let registry = FakeRegistry::default();
        registry.lose_decision.set(true);
        let approve = async {
            while !terminal.requester_display.get() {
                tokio::task::yield_now().await;
            }
            assert!(matches!(
                review_approval(&registry, ORIGIN, &TestTerminal::default()).await,
                Err(Error::Local(LocalError::ApprovalPending))
            ));
            assert_eq!(registry.decisions.get(), 0);
            assert!(!paths.config.exists() && !paths.worker().unwrap().exists());
            review_approval(
                &registry,
                ORIGIN,
                &TestTerminal {
                    confirm: true,
                    ..TestTerminal::default()
                },
            )
            .await
            .unwrap();
        };
        let (active, ()) = tokio::join!(
            activate(&registry, &local, &slot, &mut pending, None, &terminal),
            approve
        );
        assert!(state_of(&active.unwrap(), State::Active));
        assert_eq!(
            (
                registry.starts.get(),
                registry.decisions.get(),
                registry.status.get(),
                registry.complete.get()
            ),
            (1, 1, 1, 1)
        );
        for (scope, candidate) in pending.bearers() {
            let selected = local.active(local_scope(scope)).unwrap().unwrap();
            assert_eq!(selected.secret.expose_secret(), candidate.expose_secret());
            assert_eq!(
                selected.source,
                azami_config::CredentialSource::ProtectedFile
            );
        }
        assert_eq!(
            paths.configured().unwrap().as_deref(),
            scopes.operator().then_some(ORIGIN)
        );
        assert_eq!(
            load_worker_origin(paths.worker().unwrap()).ok().as_deref(),
            scopes.worker().then_some(ORIGIN)
        );
        assert!(load_pending(&slot).unwrap().unwrap().proof.is_none());
    }
}

#[test]
fn registration_authority_refusal_guides_the_requester_back_to_registration() {
    use azami_client::code_enrollment::Refusal;

    let command = Scopes::Worker.command(ORIGIN, true);
    let failure = Error::Registry(CodeEnrollmentError::Refused {
        reason: Refusal::AuthorityRejected,
        retry_after_ms: None,
    })
    .failure(command.clone());

    for (language, request, next) in [
        (
            Language::English,
            "The server refused the registration request.",
            "Use the original registration command again",
        ),
        (
            Language::Japanese,
            "サーバーが登録要求を拒否しました。",
            "元の登録コマンドをもう一度実行",
        ),
    ] {
        let report = failure.terminal_report(language);
        assert_eq!(report.code, "code_enrollment_authority_rejected");
        assert_eq!(report.exit_code, 6);
        assert!(!report.retry_safe);
        assert_eq!(report.next_commands, [command.as_str()]);
        assert!(report.message.contains(request), "{}", report.message);
        assert!(report.message.contains(next), "{}", report.message);
        assert!(
            !report.message.contains("AZAMI_TOKEN"),
            "{}",
            report.message
        );
        assert!(
            !report.message.contains("azami approve"),
            "{}",
            report.message
        );
    }
}

#[tokio::test(start_paused = true)]
#[cfg(unix)]
async fn expired_pending_code_clears_staging_and_offers_the_registration_command() {
    for scopes in [Scopes::Operator, Scopes::Worker] {
        let directory = tempfile::tempdir().unwrap();
        let (paths, store, _) = fixture(directory.path());
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
            scopes,
        };
        let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
        let mut pending = Pending::new(scopes, false, None).unwrap();
        pending.save(&slot).unwrap();
        let registry = FakeRegistry::default();
        registry.expire_on_poll.set(true);
        let terminal = TestTerminal::default();

        let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Local(LocalError::CodeExpired)));
        assert!(load_pending(&slot).unwrap().is_none());

        let failure = error.failure(scopes.command(ORIGIN, false));
        let advice = failure.terminal_report(Language::Japanese);
        assert_eq!(advice.code, "enrollment_code_expired");
        assert!(advice.message.contains("コードの期限が切れました。"));
        let command = if scopes == Scopes::Worker {
            "azami worker join 'https://registration.example:8443' --code"
        } else {
            "azami login 'https://registration.example:8443'"
        };
        assert_eq!(advice.next_commands, [command]);
    }
}

#[tokio::test(start_paused = true)]
#[cfg(unix)]
async fn displayed_code_can_resume_after_its_approval_expires() {
    let directory = tempfile::tempdir().unwrap();
    let (paths, store, _) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
        scopes: Scopes::Operator,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(local.scopes, false, None).unwrap();
    pending.save(&slot).unwrap();
    let registry = FakeRegistry::default();
    let terminal = TestTerminal::default();
    tokio::select! {
        biased;
        result = activate(&registry, &local, &slot, &mut pending, None, &terminal) => {
            panic!("requester finished before being interrupted: {result:?}");
        }
        _ = std::future::ready(()) => assert!(terminal.requester_display.get()),
    }
    let mut pending = load_pending(&slot).unwrap().unwrap();
    assert!(pending.attempt_id.is_some());
    assert!(pending.effects.is_empty());

    review_approval(
        &registry,
        ORIGIN,
        &TestTerminal {
            confirm: true,
            ..TestTerminal::default()
        },
    )
    .await
    .unwrap();
    registry.state.set(State::Expired);

    let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
        .await
        .unwrap_err();
    let failure = error.failure(local.scopes.command(ORIGIN, false));
    assert_eq!(failure.report().code, "enrollment_code_expired");
    assert_eq!(
        failure.report().next_commands,
        ["azami login 'https://registration.example:8443'"]
    );
    assert!(load_pending(&slot).unwrap().is_none());
    assert_eq!(registry.resumes.get(), 1);
    assert_eq!(registry.starts.get(), 1);
    assert_eq!(registry.complete.get(), 0);
}

#[tokio::test]
#[cfg(unix)]
async fn worker_resume_and_promotion_preserve_a_newly_selected_origin() {
    const OTHER: &str = "https://other.example";
    let directory = tempfile::tempdir().unwrap();
    let (paths, store, _) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
        scopes: Scopes::Worker,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(local.scopes, false, None).unwrap();
    let registry = FakeRegistry::default();
    registry.state.set(State::Approved);
    let approved = registry
        .start(pending.start().unwrap(), None)
        .await
        .unwrap();
    pending.record(&approved.attempt, ORIGIN).unwrap();
    pending.save(&slot).unwrap();

    let other = CredentialTarget::new(OTHER, CredentialScope::Worker).unwrap();
    store
        .save_enrollment(&other, Ok("other-worker-fixture".into()))
        .unwrap();
    save_worker_origin(paths.worker().unwrap(), OTHER).unwrap();
    let terminal = TestTerminal::default();
    let mut resumed = load_pending(&slot).unwrap().unwrap();
    assert!(matches!(
        activate(&registry, &local, &slot, &mut resumed, None, &terminal).await,
        Err(Error::Local(LocalError::WorkerOrigin))
    ));
    assert_eq!(registry.complete.get(), 0);
    assert!(matches!(
        local.promote(
            CredentialScope::Worker,
            pending.worker.clone().unwrap().into()
        ),
        Err(Error::Local(LocalError::WorkerOrigin))
    ));
    assert_eq!(load_worker_origin(paths.worker().unwrap()).unwrap(), OTHER);
    assert_eq!(
        store
            .resolve(&other)
            .unwrap()
            .unwrap()
            .secret
            .expose_secret(),
        "other-worker-fixture"
    );
    assert!(local.active(CredentialScope::Worker).unwrap().is_none());
}

#[tokio::test]
#[cfg(unix)]
async fn approved_expiry_releases_the_slot_but_an_unknown_outcome_preserves_it() {
    for complete_started in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let (paths, store, _) = fixture(directory.path());
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
            scopes: Scopes::Both,
        };
        let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
        let mut pending = Pending::new(local.scopes, false, None).unwrap();
        let registry = FakeRegistry::default();
        registry.state.set(State::Approved);
        let approved = registry
            .start(pending.start().unwrap(), None)
            .await
            .unwrap();
        pending.record(&approved.attempt, ORIGIN).unwrap();
        pending.complete_started = complete_started;
        pending.save(&slot).unwrap();
        let terminal = TestTerminal::default();

        registry.reject_resume.set(true);
        assert!(
            activate(&registry, &local, &slot, &mut pending, None, &terminal)
                .await
                .is_err()
        );
        let mut pending = load_pending(&slot).unwrap().unwrap();
        assert!(pending.proof.is_some() && pending.operator.is_some() && pending.worker.is_some());
        assert!(!pending.active);

        registry.reject_resume.set(false);
        registry.state.set(State::Expired);
        let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Local(LocalError::CodeExpired)));
        assert_eq!(
            error
                .failure(local.scopes.command(ORIGIN, false))
                .report()
                .code,
            "enrollment_code_expired"
        );
        assert!(load_pending(&slot).unwrap().is_none());
        assert_eq!(registry.complete.get(), 0);
    }
}

#[tokio::test]
#[cfg(unix)]
async fn refused_selection_preserves_active_store_and_lost_replies_resume_once() {
    let directory = tempfile::tempdir().unwrap();
    let (mut paths, store, keyring) = fixture(directory.path());
    let scopes = Scopes::Both;
    paths.token = Some("override-fixture".into());
    assert!(matches!(
        LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
            scopes
        }
        .check_origin(),
        Err(Error::Local(LocalError::Override))
    ));
    paths.token = None;
    paths.environment = Environment::capture(|key| {
        (key == "AZAMI_SERVER_URL").then(|| "https://different.example:8443".into())
    });
    assert!(matches!(
        LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
            scopes
        }
        .check_origin(),
        Err(Error::Local(LocalError::Origin))
    ));
    paths.environment = Environment::default();
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
        scopes,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(scopes, false, None).unwrap();
    pending.save(&slot).unwrap();
    let terminal = TestTerminal::default();
    let registry = FakeRegistry::default();
    registry.lose_start.set(true);
    assert!(matches!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal).await,
        Err(Error::Registry(CodeEnrollmentError::Connection(
            ClientError::OutcomeUnknown
        )))
    ));
    registry.state.set(State::Approved);
    std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
    std::fs::write(
        &paths.config,
        "version = 1\nserver_url = 'https://changed.example'\n",
    )
    .unwrap();
    let mut pending = load_pending(&slot).unwrap().unwrap();
    assert!(matches!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal).await,
        Err(Error::Local(LocalError::Origin))
    ));
    assert_eq!(registry.complete.get(), 0);
    std::fs::remove_file(&paths.config).unwrap();

    keyring.missing_default.set(true);
    let mut pending = load_pending(&slot).unwrap().unwrap();
    let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
        .await
        .unwrap_err();
    let command = scopes.command(ORIGIN, false);
    let failure = error.failure(command.clone());
    let report = failure.report();
    assert_eq!(report.code, "operator_credential_save_unconfirmed");
    assert_eq!(report.next_commands, [command]);
    assert!(report.message.contains("-25307"));
    assert_eq!(registry.complete.get(), 0);
    assert!(local.active(CredentialScope::Client).unwrap().is_none());
    keyring.missing_default.set(false);

    keyring.shadow.set(true);
    let mut pending = load_pending(&slot).unwrap().unwrap();
    assert!(matches!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal).await,
        Err(Error::Local(LocalError::Store))
    ));
    assert_eq!(registry.complete.get(), 0);
    assert_eq!(
        local
            .active(CredentialScope::Client)
            .unwrap()
            .unwrap()
            .secret
            .expose_secret(),
        "existing-operator-fixture"
    );
    assert!(local.active(CredentialScope::Worker).unwrap().is_none());
    assert!(!paths.config.exists() && !paths.worker().unwrap().exists());
    keyring.shadow.set(false);
    registry.lose_complete.set(true);
    // Lose the read-only lookup too, then simulate a fresh invocation.
    let mut pending = load_pending(&slot).unwrap().unwrap();
    assert!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .is_err()
    );
    assert_eq!(registry.complete.get(), 1);
    assert!(local.active(CredentialScope::Worker).unwrap().is_none());
    let mut pending = load_pending(&slot).unwrap().unwrap();
    registry.revoked.set(Some(EnrollmentScope::Worker));
    assert!(matches!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal).await,
        Err(Error::Registry(CodeEnrollmentError::Connection(
            ClientError::RemoteAuthenticationRejected
        )))
    ));
    assert_eq!(registry.complete.get(), 1);
    assert!(local.active(CredentialScope::Worker).unwrap().is_none());
    let locally_selected = local.active(CredentialScope::Client).unwrap().unwrap();
    assert_eq!(
        locally_selected.secret.expose_secret(),
        pending.operator.as_deref().unwrap()
    );
    assert_eq!(paths.configured().unwrap().as_deref(), Some(ORIGIN));
    assert!(!paths.worker().unwrap().exists());
    assert!(load_pending(&slot).unwrap().unwrap().worker.is_some());
    registry.revoked.set(None);
    let mut pending = load_pending(&slot).unwrap().unwrap();
    assert!(state_of(
        &activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .unwrap(),
        State::Active
    ));
    assert_eq!(registry.complete.get(), 1);
    assert_eq!(registry.starts.get(), 2);
    assert!(pending.proof.is_none());
}

#[cfg(windows)]
#[test]
fn windows_native_client_and_combined_enrollment_selects_credential_manager() {
    use azami_config::OsKeyring;
    use core::mem::DropGuard;

    const CHILD: &str = "AZAMI_TEST_NATIVE_CLIENT_PHASE";
    const ORIGIN_ENV: &str = "AZAMI_TEST_NATIVE_CLIENT_ORIGIN";
    const BOTH: &str = "AZAMI_TEST_NATIVE_CLIENT_BOTH";

    if let Ok(phase) = std::env::var(CHILD) {
        let origin = std::env::var(ORIGIN_ENV).unwrap();
        let scopes = if std::env::var_os(BOTH).is_some() {
            Scopes::Both
        } else {
            Scopes::Operator
        };
        let user_profile = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        let paths = Paths {
            worker: crate::worker_origin_path(None, None),
            config: user_profile.join(".config/azami/config.toml"),
            environment: azami_config::Environment::default(),
            budget: 1_000,
            token: None,
        };
        let store = CredentialStore::from_environment();
        let slot = store.lock_pending_enrollment(&origin).unwrap();
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: &origin,
            scopes,
        };
        match phase.as_str() {
            "save" => {
                let pending = Pending::new(scopes, false, None).unwrap();
                pending.save(&slot).unwrap();
                local.prepare(&pending).unwrap();
                for (scope, _) in pending.bearers() {
                    assert!(local.active(local_scope(scope)).unwrap().is_none());
                }
                let client = pending.bearers().next().unwrap().1;
                local.promote(CredentialScope::Client, client).unwrap();
            }
            "resume" => {
                let resumed = load_pending(&slot).unwrap().unwrap();
                let client = local.active(CredentialScope::Client).unwrap().unwrap();
                assert_eq!(client.source, azami_config::CredentialSource::Keyring);
                assert_eq!(
                    client.secret.expose_secret(),
                    resumed.bearers().next().unwrap().1.expose_secret()
                );
                for (scope, secret) in resumed.bearers() {
                    let scope = local_scope(scope);
                    local.promote(scope, secret.clone()).unwrap();
                    let active = local.active(scope).unwrap().unwrap();
                    assert_eq!(active.source, azami_config::CredentialSource::Keyring);
                    assert_eq!(active.secret.expose_secret(), secret.expose_secret());
                }
                assert_eq!(
                    paths.configured().unwrap().as_deref(),
                    Some(origin.as_str())
                );
                if scopes.worker() {
                    assert_eq!(
                        azami_config::load_worker_origin(paths.worker().unwrap()).unwrap(),
                        origin
                    );
                }
                let mismatch =
                    azami_config::publish_user_config_if_current(&paths.config, None, || {
                        panic!("configuration changed before publication");
                    })
                    .unwrap_err();
                assert_eq!(mismatch.kind(), io::ErrorKind::WouldBlock);
                let mut explanation = Vec::new();
                azami_cli::explain_config(true, None, &mut explanation).unwrap();
                let report: serde_json::Value = serde_json::from_slice(&explanation).unwrap();
                assert_eq!(
                    report["result"]["settings"]["server_url"]["value"],
                    format!("{origin}/")
                );
                if scopes.worker() {
                    assert_eq!(report["result"]["credential_source"], "keyring");
                } else {
                    assert!(report["result"].get("credential_source").is_none());
                }
                assert!(crate::configured_operator_client().is_ok());
                check_native_client_trust(&origin);
                slot.clear().unwrap();
                assert!(load_pending(&slot).unwrap().is_none());
            }
            _ => panic!("unknown enrollment fixture phase"),
        }
        return;
    }

    let local_app_data = std::env::var_os("LOCALAPPDATA").expect("Windows profile directory");
    for scopes in [Scopes::Operator, Scopes::Both] {
        let fixture = tempfile::Builder::new()
            .prefix("azami-stage1-native-")
            .tempdir_in(&local_app_data)
            .unwrap();
        let origin = format!(
            "https://{}.example.test",
            hex::encode(&random().unwrap()[..16])
        );
        let pending = Pending::new(scopes, false, None).unwrap();
        let targets = DropGuard::new(
            pending
                .bearers()
                .map(|(scope, _)| CredentialTarget::new(&origin, local_scope(scope)).unwrap())
                .collect::<Vec<_>>(),
            |targets| {
                for target in &targets {
                    let _ = OsKeyring.forget(target);
                }
            },
        );
        for target in targets.iter() {
            assert!(OsKeyring.read(target).unwrap().is_none());
        }
        for phase in ["save", "resume"] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", "code_enrollment::tests::windows_native_client_and_combined_enrollment_selects_credential_manager", "--test-threads=1"])
                .env(CHILD, phase)
                .env(ORIGIN_ENV, &origin)
                .env("LOCALAPPDATA", fixture.path())
                .env("USERPROFILE", fixture.path().join("profile"))
                .env_remove("HOME")
                .env_remove("XDG_CONFIG_HOME")
                .env_remove("AZAMI_SERVER_URL")
                .env_remove("AZAMI_TOKEN")
                .env_remove(BOTH);
            if scopes.worker() {
                child.env(BOTH, "1");
            }
            let output = child.output().unwrap();
            assert!(
                output.status.success(),
                "{phase} {scopes:?}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        for target in targets.iter() {
            OsKeyring.forget(target).unwrap();
            assert!(OsKeyring.read(target).unwrap().is_none());
        }
        fixture.close().unwrap();
    }
}

#[cfg(windows)]
fn check_native_client_trust(origin: &str) {
    let mut ca = rcgen::CertificateParams::default();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let key = rcgen::KeyPair::generate().unwrap();
    let pem = ca.self_signed(&key).unwrap().pem().replace("\r\n", "\n");
    let slot = azami_config::windows_worker_trust_path(origin).unwrap();
    azami_config::save_worker_trust(&slot, pem.as_bytes()).unwrap();
    assert_eq!(
        azami_cli::provisioned_ca(origin).unwrap().unwrap().to_pem(),
        pem
    );
    assert!(
        azami_cli::provisioned_ca("https://unprovisioned.example.test")
            .unwrap()
            .is_none()
    );
    azami_config::save_worker_trust(&slot, b"invalid certificate").unwrap();
    assert!(matches!(
        azami_cli::provisioned_ca(origin),
        Err(TrustFailure::Load)
    ));
}
