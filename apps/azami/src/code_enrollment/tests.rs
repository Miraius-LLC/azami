#[cfg(unix)]
use std::cell::{Cell, RefCell};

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
    verification_error: Cell<Option<ClientError>>,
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
            verification_error: Cell::new(None),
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
            .find(|candidate| candidate.scope.as_known() == Some(EnrollmentScope::Worker))
            .unwrap();
        assert_eq!(
            &Sha256::digest(secret.expose_secret())[..],
            expected.bearer_digest
        );
        assert_eq!(expected_node, Some("node:fixture"));
        if let Some(error) = self.verification_error.take() {
            return Err(error.into());
        }
        if self.revoked.get() == Some(EnrollmentScope::Worker) {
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
            device_label: self.start.borrow().as_ref().unwrap().device_label.clone(),
            ..Default::default()
        })
    }

    async fn decide(&self, request: DecideCodeEnrollmentRequest) -> Result<CodeEnrollmentAttempt> {
        assert_eq!(request.approval_handle, "handle");
        assert_eq!(request.decision.as_known(), Some(Decision::Approve));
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
    approve: bool,
}

#[cfg(unix)]
impl EnrollmentTerminal for TestTerminal {
    fn request(&self, origin: &str, code: &SecretString) -> Result<()> {
        assert_eq!(origin, ORIGIN);
        assert_eq!(code.expose_secret(), FIXTURE_CODE);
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
        if let Ok(name) = sysinfo::System::host_name()
            && !name.trim().is_empty()
            && name.len() <= 256
            && !name.chars().any(char::is_control)
        {
            assert!(
                preview.device_label.as_deref() == Some(name.as_str()),
                "the approval preview must carry the requesting machine name"
            );
        }
        assert!(!format!("{preview:?}").contains(FIXTURE_CODE));
        self.preview.set(true);
        Ok(())
    }

    async fn confirm_approval(&self) -> Result<bool> {
        assert!(self.preview.get());
        Ok(self.approve)
    }

    fn approved(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(unix)]
#[derive(Clone, Default)]
struct Keyring;

#[cfg(unix)]
impl CredentialKeyring for Keyring {
    fn read(
        &self,
        _: &CredentialTarget,
    ) -> std::result::Result<Option<SecretString>, KeyringError> {
        Err(KeyringError::Unavailable)
    }

    fn write(
        &self,
        _: &CredentialTarget,
        _: &SecretString,
    ) -> std::result::Result<(), KeyringError> {
        Err(KeyringError::Unavailable)
    }
}

#[cfg(unix)]
fn fixture(directory: &Path) -> (Paths, CredentialStore<Keyring>) {
    let config = directory.join("config/azami/config.toml");
    let paths = Paths {
        worker: Some(config.with_file_name("worker-origin")),
        config,
        environment: Environment::default(),
        budget: 1_000,
    };
    (
        paths,
        CredentialStore::new(Some(directory.join("credentials")), Keyring),
    )
}

#[tokio::test(start_paused = true)]
#[cfg(unix)]
async fn node_enrollment_stages_and_selects_the_original_credential() {
    let directory = tempfile::tempdir().unwrap();
    let (paths, store) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(false, None).unwrap();
    pending.save(&slot).unwrap();
    let terminal = TestTerminal::default();
    let registry = FakeRegistry::default();
    assert_eq!(
        pending.start().unwrap().candidates[0].scope.as_known(),
        Some(EnrollmentScope::Worker)
    );
    let mut mixed = CodeEnrollmentAttempt {
        attempt_id: "mixed-scope".into(),
        origin: ORIGIN.into(),
        state: State::Pending.into(),
        effects: vec![
            CodeEnrollmentEffect {
                scope: EnrollmentScope::Worker.into(),
                ..Default::default()
            },
            CodeEnrollmentEffect {
                scope: EnrollmentScope::Client.into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert!(pending.record(&mixed, ORIGIN).is_err());
    mixed.effects.remove(0);
    assert!(pending.record(&mixed, ORIGIN).is_err());
    assert!(pending.attempt_id.is_none());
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
                approve: true,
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
    let selected = local.active().unwrap().unwrap();
    assert_eq!(
        selected.secret.expose_secret(),
        pending.bearer().unwrap().expose_secret()
    );
    assert_eq!(
        selected.source,
        azami_config::CredentialSource::ProtectedFile
    );
    assert!(!paths.config.exists());
    assert_eq!(load_worker_origin(paths.worker().unwrap()).unwrap(), ORIGIN);
    assert!(load_pending(&slot).unwrap().unwrap().proof.is_none());
}

#[test]
fn enrollment_preview_labels_a_fixture_machine_in_both_languages() {
    use azami_i18n::MessageValue::Text;

    for (language, label, reminder) in [
        (
            azami_cli::Language::English,
            "Device name (self-reported, unverified)",
            "Approve only a registration you started on the intended machine.",
        ),
        (
            azami_cli::Language::Japanese,
            "機械名（申告・未確認）",
            "対象の機械で自分が始めた登録だけを承認してください。",
        ),
    ] {
        let catalog = azami_cli::product_catalog(language).unwrap();
        let preview = catalog
            .render(
                "cli-enrollment-preview",
                &[
                    ("origin", Text(ORIGIN)),
                    ("label", Text("fixture-machine")),
                    ("deadline", Text("2030-01-01")),
                ],
            )
            .unwrap();
        assert!(preview.contains(label) && preview.contains("fixture-machine"));
        assert_eq!(
            catalog
                .render("cli-enrollment-verify-machine", &[])
                .unwrap(),
            reminder,
        );
    }
}

#[test]
fn registration_authority_refusal_guides_the_requester_back_to_registration() {
    use azami_client::code_enrollment::Refusal;

    let command = azami_cli::node_registration_command(ORIGIN, true);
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
    let directory = tempfile::tempdir().unwrap();
    let (paths, store) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(false, None).unwrap();
    pending.save(&slot).unwrap();
    let registry = FakeRegistry::default();
    registry.expire_on_poll.set(true);
    let terminal = TestTerminal::default();

    let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Local(LocalError::CodeExpired)));
    assert!(load_pending(&slot).unwrap().is_none());

    let failure = error.failure(azami_cli::node_registration_command(ORIGIN, false));
    let advice = failure.terminal_report(Language::Japanese);
    assert_eq!(advice.code, "enrollment_code_expired");
    assert!(advice.message.contains("コードの期限が切れました。"));
    assert_eq!(
        advice.next_commands,
        ["azami node add 'https://registration.example:8443'"]
    );
}

#[tokio::test(start_paused = true)]
#[cfg(unix)]
async fn displayed_code_can_resume_after_its_approval_expires() {
    let directory = tempfile::tempdir().unwrap();
    let (paths, store) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(false, None).unwrap();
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
            approve: true,
            ..TestTerminal::default()
        },
    )
    .await
    .unwrap();
    registry.state.set(State::Expired);

    let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
        .await
        .unwrap_err();
    let failure = error.failure(azami_cli::node_registration_command(ORIGIN, false));
    assert_eq!(failure.report().code, "enrollment_code_expired");
    assert_eq!(
        failure.report().next_commands,
        ["azami node add 'https://registration.example:8443'"]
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
    let (paths, store) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(false, None).unwrap();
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
        Err(Error::Local(LocalError::WorkerOriginSwitch { .. }))
    ));
    assert_eq!(registry.complete.get(), 0);
    assert!(matches!(
        local.promote(pending.bearer().unwrap()),
        Err(Error::Local(LocalError::WorkerOriginSwitch { .. }))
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
    assert!(local.active().unwrap().is_none());
}

#[tokio::test]
#[cfg(unix)]
async fn approved_expiry_releases_the_slot_but_an_unknown_outcome_preserves_it() {
    for complete_started in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let (paths, store) = fixture(directory.path());
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
        };
        let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
        let mut pending = Pending::new(false, None).unwrap();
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
        assert!(pending.proof.is_some() && pending.worker.is_some());
        assert!(!pending.active);

        registry.reject_resume.set(false);
        registry.state.set(State::Expired);
        let error = activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Local(LocalError::CodeExpired)));
        assert_eq!(
            error
                .failure(azami_cli::node_registration_command(ORIGIN, false))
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
    let (mut paths, store) = fixture(directory.path());
    paths.environment = Environment::capture(|key| {
        (key == "AZAMI_SERVER_URL").then(|| "https://different.example:8443".into())
    });
    assert!(matches!(
        LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
        }
        .check_origin(),
        Err(Error::Local(LocalError::ConfiguredOrigin { .. }))
    ));
    paths.environment = Environment::default();
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(false, None).unwrap();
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
        Err(Error::Local(LocalError::ConfiguredOrigin { .. }))
    ));
    assert_eq!(registry.complete.get(), 0);
    std::fs::remove_file(&paths.config).unwrap();

    registry.lose_complete.set(true);
    // Lose the read-only lookup too, then simulate a fresh invocation.
    let mut pending = load_pending(&slot).unwrap().unwrap();
    assert!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .is_err()
    );
    assert_eq!(registry.complete.get(), 1);
    assert!(local.active().unwrap().is_none());
    let mut pending = load_pending(&slot).unwrap().unwrap();
    registry.revoked.set(Some(EnrollmentScope::Worker));
    assert!(matches!(
        activate(&registry, &local, &slot, &mut pending, None, &terminal).await,
        Err(Error::SavedCredentialRejected)
    ));
    assert_eq!(registry.complete.get(), 1);
    assert!(local.active().unwrap().is_none());
    assert!(!paths.config.exists());
    assert_eq!(load_worker_origin(paths.worker().unwrap()).unwrap(), ORIGIN);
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

/// Wait until children forked by parallel tests close their inherited slot lock.
#[cfg(unix)]
fn wait_for_slot_release(directory: &Path) {
    let path = std::fs::read_dir(directory.join("credentials"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "lock")
        })
        .unwrap();
    let lock = std::fs::File::open(path).unwrap();
    lock.lock().unwrap();
    lock.unlock().unwrap();
}

#[tokio::test]
#[cfg(unix)]
async fn node_delete_releases_a_revoked_registration_interrupted_before_selection() {
    for active_saved in [false, true] {
        for proof_expired in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let (paths, store) = fixture(directory.path());
            let local = LocalStores {
                store: &store,
                paths: &paths,
                origin: ORIGIN,
            };
            let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
            let terminal = TestTerminal::default();
            let registry = FakeRegistry::default();
            registry.state.set(State::Approved);
            registry.lose_complete.set(true);
            let mut pending = Pending::new(false, None).unwrap();
            activate(&registry, &local, &slot, &mut pending, None, &terminal)
                .await
                .unwrap_err();
            let mut pending = load_pending(&slot).unwrap().unwrap();
            assert!(pending.complete_started && !pending.active);
            if active_saved {
                pending.active = true;
                pending.proof = None;
                pending.save(&slot).unwrap();
            }

            registry
                .verification_error
                .set(Some(ClientError::TlsFailed));
            activate(&registry, &local, &slot, &mut pending, None, &terminal)
                .await
                .unwrap_err();
            assert!(load_pending(&slot).unwrap().is_some());

            registry.revoked.set(Some(EnrollmentScope::Worker));
            registry.reject_resume.set(proof_expired);
            let mut pending = load_pending(&slot).unwrap().unwrap();
            let failure = activate(&registry, &local, &slot, &mut pending, None, &terminal)
                .await
                .unwrap_err()
                .failure(azami_cli::node_registration_command(ORIGIN, false));
            assert!(load_pending(&slot).unwrap().is_some());
            assert!(local.active().unwrap().is_none());
            drop(slot);
            wait_for_slot_release(directory.path());

            // Node deletion finds the registration through the saved origin.
            let worker = paths.worker().unwrap();
            let origin = load_worker_origin(worker).expect("node delete needs the saved origin");
            assert_eq!(failure.report().next_commands, ["azami node delete"]);
            crate::worker_registration::forget_registration(&store, worker, &origin).unwrap();
            wait_for_slot_release(directory.path());

            let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
            assert!(load_pending(&slot).unwrap().is_none());
            let registry = FakeRegistry::default();
            registry.state.set(State::Approved);
            let mut pending = Pending::new(false, None).unwrap();
            activate(&registry, &local, &slot, &mut pending, None, &terminal)
                .await
                .unwrap();
            assert!(local.active().unwrap().is_some());
        }
    }
}

#[tokio::test]
#[cfg(unix)]
async fn unconfirmed_replacement_does_not_suggest_deleting_the_previous_credential() {
    let directory = tempfile::tempdir().unwrap();
    let (paths, store) = fixture(directory.path());
    let local = LocalStores {
        store: &store,
        paths: &paths,
        origin: ORIGIN,
    };
    let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
    let mut pending = Pending::new(true, Some("node:fixture".into())).unwrap();
    pending.attempt_id = Some("attempt".into());
    pending.effects = vec![Effect {
        node_id: Some("node:fixture".into()),
        credential_id: Some("worker-public".into()),
    }];
    pending.complete_started = true;
    pending.save(&slot).unwrap();
    let registry = FakeRegistry::default();
    registry.state.set(State::Approved);
    registry
        .start(pending.start().unwrap(), None)
        .await
        .unwrap();
    registry.reject_resume.set(true);

    let next = azami_cli::node_registration_command(ORIGIN, true);
    let terminal = TestTerminal::default();
    let failure = activate(&registry, &local, &slot, &mut pending, None, &terminal)
        .await
        .unwrap_err()
        .failure(next.clone());
    assert_eq!(failure.report().next_commands, [next.as_str()]);
    assert!(load_pending(&slot).unwrap().is_some());
}

#[tokio::test]
#[cfg(unix)]
async fn expired_completion_releases_only_an_origin_without_a_credential() {
    const OTHER: &str = "https://other.example";
    for (saved, credential, kept) in [
        (ORIGIN, false, None),
        (ORIGIN, true, Some(ORIGIN)),
        (OTHER, false, Some(OTHER)),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let (paths, store) = fixture(directory.path());
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: ORIGIN,
        };
        let slot = store.lock_pending_enrollment(ORIGIN).unwrap();
        let terminal = TestTerminal::default();
        let registry = FakeRegistry::default();
        registry.state.set(State::Approved);
        registry.lose_complete.set(true);
        let mut pending = Pending::new(false, None).unwrap();
        activate(&registry, &local, &slot, &mut pending, None, &terminal)
            .await
            .unwrap_err();
        let worker = paths.worker().unwrap();
        save_worker_origin(worker, saved).unwrap();
        if credential {
            let target = CredentialTarget::new(ORIGIN, CredentialScope::Worker).unwrap();
            store
                .save_enrollment(&target, Ok("previous-worker-fixture".into()))
                .unwrap();
        }

        registry.state.set(State::Expired);
        let mut pending = load_pending(&slot).unwrap().unwrap();
        assert!(matches!(
            activate(&registry, &local, &slot, &mut pending, None, &terminal).await,
            Err(Error::Local(LocalError::CodeExpired))
        ));
        assert!(load_pending(&slot).unwrap().is_none());
        assert_eq!(load_worker_origin(worker).ok().as_deref(), kept);
    }
}

#[cfg(windows)]
#[test]
fn windows_native_node_enrollment_selects_credential_manager() {
    use azami_config::OsKeyring;
    use core::mem::DropGuard;

    const CHILD: &str = "AZAMI_TEST_NATIVE_NODE_PHASE";
    const ORIGIN_ENV: &str = "AZAMI_TEST_NATIVE_NODE_ORIGIN";

    if let Ok(phase) = std::env::var(CHILD) {
        let origin = std::env::var(ORIGIN_ENV).unwrap();
        let user_profile = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        let paths = Paths {
            worker: crate::worker_origin_path(None, None),
            config: user_profile.join(".config/azami/config.toml"),
            environment: azami_config::Environment::default(),
            budget: 1_000,
        };
        let store = CredentialStore::from_environment();
        let slot = store.lock_pending_enrollment(&origin).unwrap();
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin: &origin,
        };
        match phase.as_str() {
            "save" => {
                let pending = Pending::new(false, None).unwrap();
                pending.save(&slot).unwrap();
                local.prepare(&pending).unwrap();
                assert!(local.active().unwrap().is_none());
                local.promote(pending.bearer().unwrap()).unwrap();
            }
            "resume" => {
                let resumed = load_pending(&slot).unwrap().unwrap();
                let active = local.active().unwrap().unwrap();
                assert_eq!(active.source, azami_config::CredentialSource::Keyring);
                assert_eq!(
                    active.secret.expose_secret(),
                    resumed.bearer().unwrap().expose_secret()
                );
                local.promote(resumed.bearer().unwrap()).unwrap();
                assert_eq!(
                    azami_config::load_worker_origin(paths.worker().unwrap()).unwrap(),
                    origin
                );
                assert!(!paths.config.exists());
                let mut explanation = Vec::new();
                azami_cli::explain_config(true, None, None, &mut explanation).unwrap();
                let report: serde_json::Value = serde_json::from_slice(&explanation).unwrap();
                assert_eq!(
                    report["result"]["settings"]["server_url"]["value"],
                    format!("{origin}/")
                );
                assert_eq!(report["result"]["credential_source"], "keyring");
                slot.clear().unwrap();
                assert!(load_pending(&slot).unwrap().is_none());
            }
            _ => panic!("unknown enrollment fixture phase"),
        }
        return;
    }

    let fixture = azami_config::test_fixtures::windows_profile().unwrap();
    let origin = format!(
        "https://{}.example.test",
        hex::encode(&random().unwrap()[..16])
    );
    let target = DropGuard::new(
        CredentialTarget::new(&origin, CredentialScope::Worker).unwrap(),
        |target| {
            let _ = OsKeyring.forget(&target);
        },
    );
    assert!(OsKeyring.read(&target).unwrap().is_none());
    for phase in ["save", "resume"] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "code_enrollment::tests::windows_native_node_enrollment_selects_credential_manager",
                "--test-threads=1",
            ])
            .env(CHILD, phase)
            .env(ORIGIN_ENV, &origin)
            .env("LOCALAPPDATA", fixture.path())
            .env("USERPROFILE", fixture.path().join("profile"))
            .env_remove("HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("AZAMI_SERVER_URL")
            .env_remove("AZAMI_TOKEN");
        let output = child.output().unwrap();
        assert!(
            output.status.success(),
            "{phase}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    OsKeyring.forget(&target).unwrap();
    assert!(OsKeyring.read(&target).unwrap().is_none());
    fixture.close().unwrap();
}
