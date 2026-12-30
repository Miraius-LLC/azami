//! Interactive requester and approver for the short-code enrollment contract.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod admin;
mod local;
mod terminal;

use std::{
    io::{self, IsTerminal as _},
    time::Duration,
};

use azami_cli::{EnrollmentFailure as LocalError, Failure, Language};
#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
use azami_client::code_enrollment::{
    CodeEnrollmentApprovalStatusRequest, CodeEnrollmentPreview, DecideCodeEnrollmentRequest,
    Decision, PreviewCodeEnrollmentRequest,
};
use azami_client::{
    ClientError,
    code_enrollment::{
        AttemptLookup, CodeEnrollmentAttempt, CodeEnrollmentBearerProof, CodeEnrollmentCandidate,
        CodeEnrollmentClient, CodeEnrollmentError, CodeEnrollmentProofRequest,
        CompleteCodeEnrollmentRequest, EnrollmentScope, StartCodeEnrollmentRequest,
        StartedEnrollment, State,
    },
};
use azami_config::{
    CredentialError, CredentialKeyring, CredentialScope, CredentialStore, CredentialTarget,
    KeyringError, PendingEnrollmentSlot,
};
use azami_i18n::MessageValue::Text;
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use zeroize::{Zeroize as _, Zeroizing};

use local::{LocalStores, Paths};
use terminal::Terminal;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[error(transparent)]
    Administration(azami_server::enrollment_admin::Error),
    #[error("protected local state is unavailable on this platform")]
    ProtectedStorageUnsupported,
    #[error(transparent)]
    Local(#[from] LocalError),
    #[error(transparent)]
    CredentialSave(CredentialError),
    #[error(transparent)]
    Registry(#[from] CodeEnrollmentError),
    #[error("the Server rejected the saved Worker credential")]
    SavedCredentialRejected,
}

impl From<ClientError> for Error {
    fn from(error: ClientError) -> Self {
        CodeEnrollmentError::from(error).into()
    }
}

impl From<CredentialError> for Error {
    fn from(error: CredentialError) -> Self {
        match error {
            CredentialError::ProtectedStorageUnsupported => Self::ProtectedStorageUnsupported,
            CredentialError::EnrollmentBusy => LocalError::Busy.into(),
            CredentialError::Keyring(
                KeyringError::MacWrite { .. } | KeyringError::WriteUnconfirmed,
            ) => Self::CredentialSave(error),
            _ => LocalError::Store.into(),
        }
    }
}

impl Error {
    fn failure(self, next: String) -> Failure {
        match self {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Self::Administration(error) => Failure::InvalidConfiguration {
                diagnostic: error.to_string(),
            },
            Self::ProtectedStorageUnsupported => Failure::LocalProtectedStateUnsupported {
                next_command: "azami setup --help",
            },
            Self::Local(error) => Failure::Enrollment { error, next },
            Self::CredentialSave(error) => Failure::NodeCredentialSave {
                error,
                resume: Some(next),
            },
            Self::Registry(error) => Failure::CodeEnrollment {
                error,
                next,
                approving: false,
            },
            Self::SavedCredentialRejected => Failure::CodeEnrollment {
                error: ClientError::RemoteAuthenticationRejected.into(),
                next: "azami node delete".into(),
                approving: false,
            },
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

fn require_terminal(json: bool) -> Result<()> {
    if json || !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(LocalError::Terminal.into());
    }
    Ok(())
}

fn registry_client(server: &str, budget: u64) -> Result<CodeEnrollmentClient> {
    let client = CodeEnrollmentClient::new(server, budget)?;
    #[cfg(windows)]
    let client = client.with_worker_inspection();
    Ok(client)
}

fn canonical_hint(server: &str) -> Option<String> {
    let target = CredentialTarget::new(server, CredentialScope::Worker).ok()?;
    Some(target.origin().origin().ascii_serialization())
}

pub(crate) async fn register_node(
    server: &str,
    replace: bool,
    json: bool,
    language: Language,
) -> std::result::Result<std::fs::File, Failure> {
    #[cfg(not(windows))]
    Failure::require_local_protected_state("azami setup --help")?;
    let next = canonical_hint(server).as_deref().map_or_else(
        || "azami setup --help".into(),
        |origin| azami_cli::node_registration_command(origin, replace),
    );
    let run = async {
        let paths = Paths::capture()?;
        azami_client::Client::validate_endpoint(server)?;
        let canonical = canonical_hint(server).ok_or(ClientError::EndpointRejected)?;
        let origin = canonical.as_str();
        let store = CredentialStore::from_environment();
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin,
        };
        let needs_credential = replace || local.active()?.is_none();
        #[cfg(windows)]
        if needs_credential {
            // A new credential requires a terminal before opening protected files.
            require_terminal(json)?;
        }
        let pending = parse_pending(store.pending_enrollment(origin)?)?;
        if !pending.as_ref().is_some_and(Pending::may_have_completed) {
            local.check_origin()?;
        }
        let needs_enrollment = needs_credential || pending.is_some();
        drop(pending);
        if needs_enrollment {
            require_terminal(json)?;
        }
        // An incompatible Server must not create local enrollment state.
        #[cfg(windows)]
        let checked_client = if needs_enrollment {
            let client = registry_client(server, paths.budget)?;
            client.check_capabilities().await?;
            Some(client)
        } else {
            None
        };
        let worker_lock =
            crate::worker_registration::lock_enrollment(paths.worker()?).map_err(|failure| {
                if matches!(failure, Failure::WorkerEnrollmentBusy) {
                    LocalError::Busy
                } else {
                    LocalError::Store
                }
            })?;
        let terminal = Terminal { language };
        let confirmed_reenrollment = if !replace && store.pending_enrollment(origin)?.is_none() {
            match local.reuse_worker().await {
                Ok(true) => {
                    if !json {
                        terminal.line("cli-enrollment-registered", &[("origin", Text(origin))])?;
                    }
                    return Ok(worker_lock);
                }
                Ok(false) => false,
                Err(
                    error @ Error::Registry(CodeEnrollmentError::Connection(
                        ClientError::RemoteAuthenticationRejected,
                    )),
                ) => {
                    if require_terminal(json).is_err() {
                        return Err(error);
                    }
                    local.check_origin()?;
                    if !terminal.confirm_registration().await? {
                        return Err(error);
                    }
                    true
                }
                Err(error) => return Err(error),
            }
        } else {
            false
        };
        require_terminal(json)?;
        #[cfg(windows)]
        let client = match checked_client {
            Some(client) => client,
            None => {
                // Registration state can change before the Worker lock is acquired.
                let client = registry_client(server, paths.budget)?;
                client.check_capabilities().await?;
                client
            }
        };
        let slot = store.lock_pending_enrollment(origin)?;
        let saved = load_pending(&slot)?;
        #[cfg(not(windows))]
        let client = registry_client(server, paths.budget)?;
        let mut pending = match saved {
            Some(pending) if pending.replace == replace => {
                if !pending.may_have_completed() {
                    local.check_origin()?;
                }
                pending
            }
            Some(_) => return Err(LocalError::PendingScope.into()),
            None => {
                local.check_origin()?;
                let replacement = if confirmed_reenrollment {
                    None
                } else {
                    local.replacement(replace).await?
                };
                let pending = Pending::new(replace, replacement)?;
                pending.save(&slot)?;
                pending
            }
        };
        let current_worker = if pending.replace_node.is_some() && !pending.complete_started {
            local.active()?.map(|credential| credential.secret)
        } else {
            None
        };
        let active = activate(
            &client,
            &local,
            &slot,
            &mut pending,
            current_worker.as_ref(),
            &terminal,
        )
        .await?;
        terminal.line("cli-enrollment-registered", &[("origin", Text(origin))])?;
        terminal.effects(&active)?;
        slot.clear()?;
        Ok(worker_lock)
    };
    run.await.map_err(|error: Error| {
        let next = if matches!(error, Error::Registry(CodeEnrollmentError::Unsupported)) {
            "azami --version".to_owned()
        } else if matches!(
            error,
            Error::Registry(CodeEnrollmentError::Connection(ClientError::TlsFailed))
        ) {
            "azami node add --help".to_owned()
        } else if matches!(error, Error::Local(LocalError::WorkerOriginSwitch { .. })) {
            canonical_hint(server).map_or(next, |origin| {
                azami_cli::node_registration_command(&origin, false)
            })
        } else {
            next
        };
        error.failure(next)
    })
}

#[derive(Serialize, Deserialize)]
struct Pending {
    replace: bool,
    start_id: String,
    proof: Option<[u8; 32]>,
    worker: Option<String>,
    replace_node: Option<String>,
    device_label: Option<String>,
    attempt_id: Option<String>,
    effects: Vec<Effect>,
    complete_started: bool,
    active: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.proof.zeroize();
        self.worker.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
struct Effect {
    node_id: Option<String>,
    credential_id: Option<String>,
}

impl Pending {
    fn new(replace: bool, replace_node: Option<String>) -> Result<Self> {
        #[cfg(not(windows))]
        let machine_name = sysinfo::System::host_name().ok();
        #[cfg(windows)]
        let machine_name = std::env::var("COMPUTERNAME").ok();
        let device_label = machine_name.filter(|name| {
            !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control)
        });
        Ok(Self {
            replace,
            replace_node,
            device_label,
            start_id: hex::encode(random()?),
            proof: Some(random()?),
            worker: Some(candidate()?),
            attempt_id: None,
            effects: Vec::new(),
            complete_started: false,
            active: false,
        })
    }

    fn may_have_completed(&self) -> bool {
        self.active || self.complete_started
    }

    fn save(&self, slot: &PendingEnrollmentSlot) -> Result<()> {
        let encoded = Zeroizing::new(serde_json::to_string(self).map_err(|_| LocalError::Store)?);
        Ok(slot.save(&SecretString::from(encoded.as_str()))?)
    }

    fn bearer(&self) -> Result<SecretString> {
        self.worker
            .as_deref()
            .map(SecretString::from)
            .ok_or_else(|| LocalError::Store.into())
    }

    fn proof(&self) -> Result<CodeEnrollmentProofRequest> {
        Ok(CodeEnrollmentProofRequest {
            attempt: Some(self.attempt_id.as_ref().map_or_else(
                || AttemptLookup::StartId(self.start_id.clone()),
                |id| AttemptLookup::AttemptId(id.clone()),
            )),
            requester_proof: self.proof.ok_or(LocalError::Store)?.to_vec(),
            ..Default::default()
        })
    }

    fn start(&self) -> Result<StartCodeEnrollmentRequest> {
        Ok(StartCodeEnrollmentRequest {
            start_id: self.start_id.clone(),
            requester_proof: self.proof.ok_or(LocalError::Store)?.to_vec(),
            candidates: vec![CodeEnrollmentCandidate {
                scope: EnrollmentScope::Worker.into(),
                bearer_digest: Sha256::digest(self.bearer()?.expose_secret().as_bytes()).to_vec(),
                ..Default::default()
            }],
            replace_node_id: self.replace_node.clone(),
            device_label: self.device_label.clone(),
            ..Default::default()
        })
    }

    fn complete(&self) -> Result<CompleteCodeEnrollmentRequest> {
        Ok(CompleteCodeEnrollmentRequest {
            proof: self.proof()?.into(),
            candidates: vec![CodeEnrollmentBearerProof {
                scope: EnrollmentScope::Worker.into(),
                bearer: self.bearer()?.expose_secret().as_bytes().to_vec(),
                ..Default::default()
            }],
            ..Default::default()
        })
    }

    fn record(&mut self, attempt: &CodeEnrollmentAttempt, origin: &str) -> Result<State> {
        let state = state(attempt)?;
        let [effect] = attempt.effects.as_slice() else {
            return Err(ClientError::ProtocolIncompatible.into());
        };
        if attempt.origin != origin
            || attempt.attempt_id.is_empty()
            || self
                .attempt_id
                .as_ref()
                .is_some_and(|id| id != &attempt.attempt_id)
            || effect.scope.as_known() != Some(EnrollmentScope::Worker)
            || (state == State::Active
                && (effect.credential_id.as_deref().is_none_or(str::is_empty)
                    || effect.node_id.as_deref().is_none_or(str::is_empty)
                    || self.effects.iter().any(|previous| {
                        previous
                            .credential_id
                            .as_ref()
                            .is_some_and(|id| effect.credential_id.as_ref() != Some(id))
                            || previous
                                .node_id
                                .as_ref()
                                .is_some_and(|id| effect.node_id.as_ref() != Some(id))
                    })))
            || self.replace_node.as_ref().is_some_and(|node| {
                effect.node_id.as_ref() != Some(node) || !effect.replaces_existing_node
            })
        {
            return Err(ClientError::ProtocolIncompatible.into());
        }
        self.attempt_id = Some(attempt.attempt_id.clone());
        if matches!(state, State::Approved | State::Active) {
            self.effects = vec![Effect {
                node_id: effect.node_id.clone(),
                credential_id: effect.credential_id.clone(),
            }];
        }
        Ok(state)
    }
}

/// Read the same local origin and scope constraints used when starting or
/// resuming registration, without taking a lock or contacting the Server.
#[cfg(any(unix, windows))]
pub(super) fn check_setup_registration(origin: &str) -> std::result::Result<(), Failure> {
    let check = || -> Result<()> {
        Paths::capture()?.check_registration_origin(origin)?;
        Ok(())
    };
    check().map_err(setup_registration_failure)
}

#[cfg(any(unix, windows))]
fn setup_registration_failure(error: Error) -> Failure {
    let next = match error {
        Error::Local(LocalError::Origin | LocalError::ConfiguredOrigin { .. }) => {
            "azami config show"
        }
        Error::Local(LocalError::WorkerOrigin) => "azami node show",
        _ => "azami setup",
    };
    error.failure(next.into())
}

fn load_pending(slot: &PendingEnrollmentSlot) -> Result<Option<Pending>> {
    parse_pending(slot.load()?)
}

fn parse_pending(record: Option<SecretString>) -> Result<Option<Pending>> {
    record
        .map(|value| {
            serde_json::from_str(value.expose_secret()).map_err(|_| LocalError::Store.into())
        })
        .transpose()
}

fn random() -> Result<[u8; 32]> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| LocalError::Store)?;
    Ok(bytes)
}

fn candidate() -> Result<String> {
    Ok(hex::encode(*Zeroizing::new(random()?)))
}

fn state(attempt: &CodeEnrollmentAttempt) -> Result<State> {
    attempt
        .state
        .as_known()
        .filter(|state| *state != State::Unspecified)
        .ok_or_else(|| ClientError::ProtocolIncompatible.into())
}

trait Registry {
    async fn start(
        &self,
        request: StartCodeEnrollmentRequest,
        worker: Option<&SecretString>,
    ) -> Result<StartedEnrollment>;
    async fn poll(&self, proof: CodeEnrollmentProofRequest) -> Result<CodeEnrollmentAttempt>;
    async fn resume(&self, proof: CodeEnrollmentProofRequest) -> Result<CodeEnrollmentAttempt>;
    async fn complete(
        &self,
        request: CompleteCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentAttempt>;
    async fn verify_credential(
        &self,
        budget: u64,
        secret: SecretString,
        expected_node: Option<&str>,
    ) -> Result<()>;
}

#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
trait ApprovalRegistry {
    async fn preview(&self, request: PreviewCodeEnrollmentRequest)
    -> Result<CodeEnrollmentPreview>;
    async fn decide(&self, request: DecideCodeEnrollmentRequest) -> Result<CodeEnrollmentAttempt>;
    async fn approval_status(
        &self,
        request: CodeEnrollmentApprovalStatusRequest,
    ) -> Result<CodeEnrollmentAttempt>;
}

impl Registry for CodeEnrollmentClient {
    async fn start(
        &self,
        request: StartCodeEnrollmentRequest,
        worker: Option<&SecretString>,
    ) -> Result<StartedEnrollment> {
        Ok(self.start(request, worker).await?)
    }

    async fn poll(&self, proof: CodeEnrollmentProofRequest) -> Result<CodeEnrollmentAttempt> {
        Ok(self.poll(proof).await?)
    }

    async fn resume(&self, proof: CodeEnrollmentProofRequest) -> Result<CodeEnrollmentAttempt> {
        Ok(self.resume(proof).await?)
    }

    async fn complete(
        &self,
        request: CompleteCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentAttempt> {
        Ok(self.complete(request).await?)
    }

    async fn verify_credential(
        &self,
        budget: u64,
        secret: SecretString,
        expected_node: Option<&str>,
    ) -> Result<()> {
        local::verify_credential(self.origin(), budget, secret, expected_node).await
    }
}

async fn activate(
    registry: &impl Registry,
    local: &LocalStores<'_, impl CredentialKeyring>,
    slot: &PendingEnrollmentSlot,
    pending: &mut Pending,
    current_worker: Option<&SecretString>,
    terminal: &impl EnrollmentTerminal,
) -> Result<CodeEnrollmentAttempt> {
    let mut reconcile_unknown = false;
    let attempt = if pending.may_have_completed() {
        if pending.active {
            pending.confirmed(local.origin)?
        } else {
            match registry.resume(pending.proof()?).await {
                Ok(attempt) => attempt,
                Err(Error::Registry(CodeEnrollmentError::Refused {
                    reason:
                        azami_client::code_enrollment::Refusal::LookupRejected
                        | azami_client::code_enrollment::Refusal::RequesterProofRejected,
                    ..
                })) => {
                    // The proof window may have elapsed after Complete. The staged
                    // Worker bearer can still be verified through its ordinary RPC.
                    reconcile_unknown = true;
                    pending.confirmed(local.origin)?
                }
                Err(error) => return Err(error),
            }
        }
    } else if !pending.effects.is_empty() {
        registry.resume(pending.proof()?).await?
    } else {
        wait_for_approval(
            registry,
            local.origin,
            slot,
            pending,
            current_worker,
            terminal,
        )
        .await?
    };
    let state = pending.record(&attempt, local.origin)?;
    if !matches!(state, State::Approved | State::Active) {
        match state {
            State::Expired => {
                local.release(slot)?;
                return Err(LocalError::CodeExpired.into());
            }
            State::Denied | State::Cancelled | State::Revoked => {
                local.release(slot)?;
                return Err(LocalError::Inactive.into());
            }
            _ => return Err(ClientError::ProtocolIncompatible.into()),
        }
    }
    pending.save(slot)?;
    let staged = load_pending(slot)?.ok_or(LocalError::Store)?;
    if staged.proof != pending.proof || staged.worker != pending.worker {
        return Err(LocalError::Store.into());
    }
    let active = if state == State::Approved {
        local.prepare(&staged)?;
        pending.complete_started = true;
        pending.save(slot)?;
        let attempt = match registry.complete(pending.complete()?).await {
            Err(
                error @ Error::Registry(CodeEnrollmentError::Connection(
                    ClientError::OutcomeUnknown,
                )),
            ) => {
                let resolved = registry.resume(pending.proof()?).await;
                match resolved {
                    Ok(attempt)
                        if matches!(
                            attempt.state.as_known(),
                            Some(State::Active | State::Expired)
                        ) =>
                    {
                        attempt
                    }
                    _ => return Err(error),
                }
            }
            result => result?,
        };
        match pending.record(&attempt, local.origin)? {
            State::Active => attempt,
            State::Expired => {
                local.release(slot)?;
                return Err(LocalError::CodeExpired.into());
            }
            _ => return Err(LocalError::Inactive.into()),
        }
    } else {
        attempt
    };

    let secret = pending.bearer()?;
    let expected_node = pending
        .effects
        .first()
        .and_then(|effect| effect.node_id.as_deref());
    if let Err(error) = registry
        .verify_credential(local.paths.budget, secret.clone(), expected_node)
        .await
    {
        let unconfirmed = !pending.active && reconcile_unknown;
        // An unconfirmed replacement may leave the previous credential usable.
        if !(unconfirmed && pending.replace)
            && matches!(
                error,
                Error::Registry(CodeEnrollmentError::Connection(
                    ClientError::RemoteAuthenticationRejected
                ))
            )
        {
            return Err(Error::SavedCredentialRejected);
        }
        if unconfirmed {
            return Err(ClientError::OutcomeUnknown.into());
        }
        return Err(error);
    }
    if !pending.active {
        let proof = Zeroizing::new(pending.proof.take());
        pending.active = true;
        if let Err(error) = pending.save(slot) {
            pending.active = false;
            pending.proof = *proof;
            return Err(error);
        }
    }
    local.promote(secret)?;
    Ok(active)
}

impl Pending {
    fn confirmed(&self, origin: &str) -> Result<CodeEnrollmentAttempt> {
        let [effect] = self.effects.as_slice() else {
            return Err(LocalError::Store.into());
        };
        let effects = vec![azami_client::code_enrollment::CodeEnrollmentEffect {
            scope: EnrollmentScope::Worker.into(),
            credential_id: effect.credential_id.clone(),
            node_id: effect.node_id.clone(),
            replaces_existing_node: self.replace,
            ..Default::default()
        }];
        Ok(CodeEnrollmentAttempt {
            attempt_id: self.attempt_id.clone().ok_or(LocalError::Store)?,
            origin: origin.to_owned(),
            state: State::Active.into(),
            effects,
            ..Default::default()
        })
    }
}

#[cfg(all(test, unix))]
fn state_of(attempt: &CodeEnrollmentAttempt, expected: State) -> bool {
    attempt.state.as_known() == Some(expected)
}

async fn wait_for_approval(
    registry: &impl Registry,
    origin: &str,
    slot: &PendingEnrollmentSlot,
    pending: &mut Pending,
    current_worker: Option<&SecretString>,
    terminal: &impl EnrollmentTerminal,
) -> Result<CodeEnrollmentAttempt> {
    if pending.attempt_id.is_some() {
        // Resume can confirm that an approved attempt expired after its code was displayed.
        // Only an attempt still waiting for approval needs Start to display the code again.
        match registry.resume(pending.proof()?).await {
            Ok(attempt) => {
                if pending.record(&attempt, origin)? != State::Pending {
                    return Ok(attempt);
                }
            }
            Err(Error::Registry(CodeEnrollmentError::Refused {
                reason: azami_client::code_enrollment::Refusal::SlowDown,
                ..
            })) => {} // A pending attempt was polled before its next lookup.
            Err(error) => return Err(error),
        }
    }
    let started = registry.start(pending.start()?, current_worker).await?;
    let mut attempt = started.attempt;
    if pending.record(&attempt, origin)? != State::Pending {
        pending.save(slot)?;
        return Ok(attempt);
    }
    pending.save(slot)?;
    let code = started.code.ok_or(ClientError::ProtocolIncompatible)?;
    terminal.request(origin, &code)?;
    let mut delay = poll_delay(attempt.poll_after_ms);
    loop {
        tokio::time::sleep(delay).await;
        match registry.poll(pending.proof()?).await {
            Err(Error::Registry(
                error @ CodeEnrollmentError::Refused {
                    reason: azami_client::code_enrollment::Refusal::SlowDown,
                    ..
                },
            )) => {
                delay = poll_delay(error.retry_after_ms())
                    .max(delay.saturating_add(Duration::from_secs(5)));
            }
            result => {
                attempt = result?;
                if pending.record(&attempt, origin)? != State::Pending {
                    pending.save(slot)?;
                    return Ok(attempt);
                }
                delay = poll_delay(attempt.poll_after_ms);
            }
        }
    }
}

fn poll_delay(server_ms: Option<u64>) -> Duration {
    Duration::from_millis(server_ms.unwrap_or_default().max(5_000))
}

#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
async fn review_approval(
    registry: &impl ApprovalRegistry,
    origin: &str,
    terminal: &impl EnrollmentTerminal,
) -> Result<()> {
    let code = terminal.code(origin).await?;
    if code.expose_secret().is_empty() {
        return Ok(());
    }
    let preview = registry
        .preview(PreviewCodeEnrollmentRequest {
            code: code.expose_secret().to_owned(),
            ..Default::default()
        })
        .await?;
    let expected = preview
        .attempt
        .as_option()
        .ok_or(ClientError::ProtocolIncompatible)?;
    if expected.origin != origin
        || state(expected)? != State::Pending
        || preview.approval_handle.is_empty()
    {
        return Err(ClientError::ProtocolIncompatible.into());
    }
    let [effect] = expected.effects.as_slice() else {
        return Err(ClientError::ProtocolIncompatible.into());
    };
    if effect.scope.as_known() != Some(EnrollmentScope::Worker)
        || effect.node_id.as_deref().is_none_or(str::is_empty)
    {
        return Err(ClientError::ProtocolIncompatible.into());
    }
    terminal.preview(&preview)?;
    if !terminal.confirm_approval().await? {
        return Err(LocalError::ApprovalPending.into());
    }
    let handle = preview.approval_handle;
    let attempt = match registry
        .decide(DecideCodeEnrollmentRequest {
            approval_handle: handle.clone(),
            decision: Decision::Approve.into(),
            ..Default::default()
        })
        .await
    {
        Err(Error::Registry(CodeEnrollmentError::Connection(ClientError::OutcomeUnknown))) => {
            registry
                .approval_status(CodeEnrollmentApprovalStatusRequest {
                    approval_handle: handle,
                    ..Default::default()
                })
                .await?
        }
        result => result?,
    };
    if attempt.origin != origin || attempt.attempt_id != expected.attempt_id {
        return Err(ClientError::ProtocolIncompatible.into());
    }
    match state(&attempt)? {
        State::Active | State::Approved => terminal.approved(),
        State::Pending => Err(LocalError::ApprovalPending.into()),
        _ => Err(LocalError::Inactive.into()),
    }
}

trait EnrollmentTerminal {
    fn request(&self, origin: &str, code: &SecretString) -> Result<()>;
    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    async fn code(&self, origin: &str) -> Result<SecretString>;
    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    fn preview(&self, preview: &CodeEnrollmentPreview) -> Result<()>;
    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    async fn confirm_approval(&self) -> Result<bool>;
    #[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
    fn approved(&self) -> Result<()>;
}

#[cfg(test)]
mod tests;
