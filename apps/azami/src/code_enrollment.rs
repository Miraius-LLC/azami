//! Interactive requester and approver for the short-code enrollment contract.

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) mod admin;
mod local;
mod terminal;

use std::{
    io::{self, IsTerminal as _},
    time::Duration,
};

use azami_cli::{EnrollmentFailure as LocalError, Failure, Language, TrustFailure};
use azami_client::{
    ClientError,
    code_enrollment::{
        AttemptLookup, CodeEnrollmentApprovalStatusRequest, CodeEnrollmentAttempt,
        CodeEnrollmentBearerProof, CodeEnrollmentCandidate, CodeEnrollmentClient,
        CodeEnrollmentError, CodeEnrollmentPreview, CodeEnrollmentProofRequest,
        CompleteCodeEnrollmentRequest, DecideCodeEnrollmentRequest, Decision, EnrollmentScope,
        PreviewCodeEnrollmentRequest, StartCodeEnrollmentRequest, StartedEnrollment, State,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Scopes {
    Operator,
    Worker,
    Both,
}

impl Scopes {
    fn operator(self) -> bool {
        self != Self::Worker
    }

    fn worker(self) -> bool {
        self != Self::Operator
    }

    pub(crate) fn command(self, origin: &str, replace: bool) -> String {
        let server = azami_cli::quote_shell_word(origin);
        match self {
            Self::Operator => format!("azami login {server}"),
            Self::Worker if replace => format!("azami worker join {server} --code --replace"),
            Self::Worker => format!("azami worker join {server} --code"),
            Self::Both => format!("azami login {server} --with-worker"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[error(transparent)]
    Administration(azami_server::enrollment_admin::Error),
    #[error("protected local state is unavailable on this platform")]
    ProtectedStorageUnsupported,
    #[error("no saved Operator credential for this origin")]
    MissingOperatorCredential,
    #[error(transparent)]
    Local(#[from] LocalError),
    #[error(transparent)]
    CredentialSave(CredentialError),
    #[error(transparent)]
    Trust(#[from] TrustFailure),
    #[error(transparent)]
    Registry(#[from] CodeEnrollmentError),
    #[error("the Server rejected the previous Worker credential at {origin}")]
    ReplacementCredentialRejected { origin: String },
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
                next_command: "azami login --help",
            },
            Self::MissingOperatorCredential => Failure::MissingOperatorCredential,
            Self::Local(error) => Failure::Enrollment { error, next },
            Self::CredentialSave(error) => Failure::OperatorCredentialSave {
                error,
                resume: Some(next),
            },
            Self::Trust(error) => Failure::Trust(error),
            Self::Registry(error) => Failure::CodeEnrollment {
                error,
                next,
                approving: false,
            },
            Self::ReplacementCredentialRejected { origin } => Failure::CodeEnrollment {
                error: ClientError::RemoteAuthenticationRejected.into(),
                next: format!(
                    "azami worker forget {}",
                    azami_cli::quote_shell_word(&origin)
                ),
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

pub(crate) fn lock_operator_store(
    store: &CredentialStore,
    origin: &str,
    next: &str,
) -> std::result::Result<Option<PendingEnrollmentSlot>, Failure> {
    store
        .lock_manual_operator(origin)
        .map_err(|error| Error::from(error).failure(next.to_owned()))
}

fn registry_client(server: &str, budget: u64, needs_worker: bool) -> Result<CodeEnrollmentClient> {
    let client = CodeEnrollmentClient::new(server, budget)?;
    let ca = crate::worker_trust::load(client.origin())?;
    let client = if cfg!(windows) && needs_worker {
        client.with_worker_inspection()
    } else {
        client
    };
    match ca {
        Some(ca) => Ok(client.with_private_ca(ca)?),
        None => Ok(client),
    }
}

fn canonical_hint(server: &str) -> Option<String> {
    let target = CredentialTarget::new(server, CredentialScope::Client).ok()?;
    Some(target.origin().origin().ascii_serialization())
}

pub(crate) async fn register(
    server: &str,
    scopes: Scopes,
    replace: bool,
    json: bool,
    language: Language,
) -> std::result::Result<(), Failure> {
    register_with_resume(server, scopes, replace, None, json, language).await
}

pub(crate) async fn login(
    server: &str,
    with_worker: bool,
    json: bool,
    language: Language,
) -> std::result::Result<(), Failure> {
    let previous_scope = if with_worker {
        Scopes::Both
    } else {
        Scopes::Operator
    };
    register_with_resume(
        server,
        Scopes::Worker,
        false,
        Some(previous_scope),
        json,
        language,
    )
    .await
}

async fn register_with_resume(
    server: &str,
    scopes: Scopes,
    replace: bool,
    previous_login_scope: Option<Scopes>,
    json: bool,
    language: Language,
) -> std::result::Result<(), Failure> {
    Failure::reject_legacy_operator_token()?;
    #[cfg(not(windows))]
    {
        Failure::require_local_protected_state(if scopes == Scopes::Worker {
            "azami worker join --help"
        } else {
            "azami login --help"
        })?;
    }
    let origin_hint = canonical_hint(server);
    let next = if let Some(previous) = previous_login_scope {
        origin_hint.as_deref().map_or_else(
            || "azami login --help".into(),
            |origin| previous.command(origin, false),
        )
    } else {
        origin_hint.as_deref().map_or_else(
            || {
                if scopes == Scopes::Worker {
                    "azami worker join --help".into()
                } else {
                    "azami login --help".into()
                }
            },
            |origin| scopes.command(origin, replace),
        )
    };
    let run = async {
        require_terminal(json)?;
        let paths = Paths::capture()?;
        let client = registry_client(server, paths.budget, scopes.worker())?;
        #[cfg(windows)]
        client.check_capabilities().await?;
        let origin = client.origin();
        let store = CredentialStore::from_environment();
        let _worker_lock = if scopes.worker() {
            Some(
                crate::worker_registration::lock_enrollment(paths.worker()?).map_err(
                    |failure| {
                        if matches!(failure, Failure::WorkerEnrollmentBusy) {
                            LocalError::Busy
                        } else {
                            LocalError::Store
                        }
                    },
                )?,
            )
        } else {
            None
        };
        let slot = store.lock_pending_enrollment(origin)?;
        let saved = load_pending(&slot)?;
        // A previous login may have committed already. Reconcile that
        // attempt with its original scope, preserving its exact candidates.
        let scopes = saved.as_ref().map_or(scopes, |pending| {
            if previous_login_scope == Some(pending.scopes) && pending.may_have_completed() {
                pending.scopes
            } else {
                scopes
            }
        });
        let local = LocalStores {
            store: &store,
            paths: &paths,
            origin,
            scopes,
        };
        let terminal = Terminal { language };
        let mut pending = match saved {
            Some(pending) if pending.scopes == scopes && pending.replace == replace => {
                if !pending.may_have_completed() {
                    local.check_origin()?;
                }
                pending
            }
            Some(_) => return Err(LocalError::PendingScope.into()),
            None => {
                local.check_origin()?;
                if previous_login_scope.is_some() && local.reuse_worker().await? {
                    terminal.line("cli-enrollment-registered", &[("origin", Text(origin))])?;
                    return Ok(());
                }
                let replacement = local.replacement(replace).await?;
                let pending = Pending::new(scopes, replace, replacement)?;
                pending.save(&slot)?;
                pending
            }
        };
        let current_worker = if pending.replace_node.is_some() && !pending.complete_started {
            local
                .active(CredentialScope::Worker)?
                .map(|credential| credential.secret)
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
        Ok(())
    };
    run.await.map_err(|error: Error| {
        let next = if matches!(error, Error::Registry(CodeEnrollmentError::Unsupported)) {
            "azami --version".to_owned()
        } else if matches!(error, Error::Local(LocalError::WorkerOrigin)) {
            if cfg!(windows) {
                "azami worker start".to_owned()
            } else {
                origin_hint.map_or_else(
                    || "azami worker join --help".into(),
                    |origin| {
                        format!(
                            "azami worker join {} --replace",
                            azami_cli::quote_shell_word(&origin)
                        )
                    },
                )
            }
        } else {
            next
        };
        error.failure(next)
    })
}

pub(crate) async fn approve(
    server: Option<&str>,
    json: bool,
    language: Language,
) -> std::result::Result<(), Failure> {
    Failure::reject_legacy_operator_token()?;
    #[cfg(not(any(unix, windows)))]
    Failure::require_local_protected_state("azami approve --help")?;
    let next = server.map_or_else(
        || "azami approve".to_owned(),
        |server| {
            canonical_hint(server).map_or_else(
                || "azami approve --help".to_owned(),
                |origin| format!("azami approve {}", azami_cli::quote_shell_word(&origin)),
            )
        },
    );
    let run = async {
        require_terminal(json)?;
        let paths = Paths::capture()?;
        let configured = paths.configured()?;
        let origin = server.or(configured.as_deref()).ok_or(LocalError::Origin)?;
        let client = registry_client(origin, paths.budget, false)?;
        let store = CredentialStore::from_environment();
        let target = CredentialTarget::new(client.origin(), CredentialScope::Client)?;
        let operator = store
            .resolve(&target)?
            .ok_or(Error::MissingOperatorCredential)?;
        review_approval(
            &RemoteApproval {
                client: &client,
                operator: &operator.secret,
            },
            client.origin(),
            &Terminal { language },
        )
        .await
    };
    run.await.map_err(|error: Error| match error {
        Error::Registry(error) => Failure::CodeEnrollment {
            error,
            next,
            approving: true,
        },
        other => other.failure(next),
    })
}

#[derive(Serialize, Deserialize)]
struct Pending {
    scopes: Scopes,
    replace: bool,
    start_id: String,
    proof: Option<[u8; 32]>,
    operator: Option<String>,
    worker: Option<String>,
    replace_node: Option<String>,
    attempt_id: Option<String>,
    effects: Vec<Effect>,
    complete_started: bool,
    active: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.proof.zeroize();
        self.operator.zeroize();
        self.worker.zeroize();
    }
}

#[derive(Serialize, Deserialize)]
struct Effect {
    worker: bool,
    node_id: Option<String>,
    credential_id: Option<String>,
}

impl Pending {
    fn new(scopes: Scopes, replace: bool, replace_node: Option<String>) -> Result<Self> {
        Ok(Self {
            scopes,
            replace,
            replace_node,
            start_id: hex::encode(random()?),
            proof: Some(random()?),
            operator: scopes.operator().then(candidate).transpose()?,
            worker: scopes.worker().then(candidate).transpose()?,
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

    fn bearers(&self) -> impl Iterator<Item = (EnrollmentScope, SecretString)> + '_ {
        [
            (EnrollmentScope::Client, self.operator.as_deref()),
            (EnrollmentScope::Worker, self.worker.as_deref()),
        ]
        .into_iter()
        .filter_map(|(scope, bearer)| Some((scope, SecretString::from(bearer?))))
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
            candidates: self
                .bearers()
                .map(|(scope, bearer)| CodeEnrollmentCandidate {
                    scope: scope.into(),
                    bearer_digest: Sha256::digest(bearer.expose_secret().as_bytes()).to_vec(),
                    ..Default::default()
                })
                .collect(),
            replace_node_id: self.replace_node.clone(),
            ..Default::default()
        })
    }

    fn complete(&self) -> Result<CompleteCodeEnrollmentRequest> {
        Ok(CompleteCodeEnrollmentRequest {
            proof: self.proof()?.into(),
            candidates: self
                .bearers()
                .map(|(scope, bearer)| CodeEnrollmentBearerProof {
                    scope: scope.into(),
                    bearer: bearer.expose_secret().as_bytes().to_vec(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }

    fn record(&mut self, attempt: &CodeEnrollmentAttempt, origin: &str) -> Result<State> {
        let state = state(attempt)?;
        let contains = |scope| {
            attempt
                .effects
                .iter()
                .filter(|effect| effect.scope.as_known() == Some(scope))
                .count()
        };
        if attempt.origin != origin
            || attempt.attempt_id.is_empty()
            || self
                .attempt_id
                .as_ref()
                .is_some_and(|id| id != &attempt.attempt_id)
            || contains(EnrollmentScope::Client) != usize::from(self.scopes.operator())
            || contains(EnrollmentScope::Worker) != usize::from(self.scopes.worker())
            || attempt.effects.len()
                != usize::from(self.scopes.operator()) + usize::from(self.scopes.worker())
            || (state == State::Active
                && attempt.effects.iter().any(|effect| {
                    effect.credential_id.as_deref().is_none_or(str::is_empty)
                        || (effect.scope.as_known() == Some(EnrollmentScope::Worker)
                            && effect.node_id.as_deref().is_none_or(str::is_empty))
                }))
            || (state == State::Active
                && self.effects.iter().any(|previous| {
                    !attempt.effects.iter().any(|effect| {
                        previous.worker
                            == (effect.scope.as_known() == Some(EnrollmentScope::Worker))
                            && previous
                                .credential_id
                                .as_ref()
                                .is_none_or(|id| effect.credential_id.as_ref() == Some(id))
                            && previous
                                .node_id
                                .as_ref()
                                .is_none_or(|id| effect.node_id.as_ref() == Some(id))
                    })
                }))
            || self.replace_node.as_ref().is_some_and(|node| {
                !attempt.effects.iter().any(|effect| {
                    effect.scope.as_known() == Some(EnrollmentScope::Worker)
                        && effect.node_id.as_ref() == Some(node)
                        && effect.replaces_existing_node
                })
            })
        {
            return Err(ClientError::ProtocolIncompatible.into());
        }
        self.attempt_id = Some(attempt.attempt_id.clone());
        if matches!(state, State::Approved | State::Active) {
            self.effects = attempt
                .effects
                .iter()
                .map(|effect| Effect {
                    worker: effect.scope.as_known() == Some(EnrollmentScope::Worker),
                    node_id: effect.node_id.clone(),
                    credential_id: effect.credential_id.clone(),
                })
                .collect();
        }
        Ok(state)
    }
}

/// Read the same local origin and scope constraints used when starting or
/// resuming registration, without taking a lock or contacting the Server.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn check_setup_registration(
    origin: Option<&str>,
    scopes: Scopes,
) -> std::result::Result<(), Failure> {
    let check = || -> Result<()> {
        Paths::capture()?.check_registration_origin(origin, scopes)?;
        Ok(())
    };
    check().map_err(setup_registration_failure)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn setup_registration_failure(error: Error) -> Failure {
    let next = match error {
        Error::Local(LocalError::Origin) => "azami config explain",
        Error::Local(LocalError::WorkerOrigin) => "azami worker status",
        _ => "azami setup",
    };
    error.failure(next.into())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) struct SetupResume {
    pub(super) scopes: Scopes,
    pub(super) replace: bool,
    pub(super) available: bool,
    pub(super) diagnostics: Vec<Failure>,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn pending_setup(origin: &str) -> std::result::Result<Option<SetupResume>, Failure> {
    let inspect = || -> Result<_> {
        let record = CredentialStore::from_environment().pending_enrollment(origin)?;
        let Some(pending) = parse_pending(record)? else {
            return Ok(None);
        };
        let paths = Paths::capture()?;
        // Once Complete may have committed, activation reconciles each
        // saved candidate independently. Keep the original attempt scopes
        // in the resume command, even when one candidate is blocked locally.
        let checks = if pending.may_have_completed() {
            [
                pending.operator.as_ref().map(|_| Scopes::Operator),
                pending.worker.as_ref().map(|_| Scopes::Worker),
            ]
        } else {
            [Some(pending.scopes), None]
        };
        let mut resume = SetupResume {
            scopes: pending.scopes,
            replace: pending.replace,
            available: false,
            diagnostics: Vec::new(),
        };
        for scope in checks.into_iter().flatten() {
            match paths.check_registration_origin(Some(origin), scope) {
                Ok(_) => resume.available = true,
                Err(error) => resume.diagnostics.push(setup_registration_failure(error)),
            }
        }
        if !resume.available && resume.diagnostics.is_empty() {
            return Err(LocalError::Store.into());
        }
        Ok(Some(resume))
    };
    inspect().map_err(setup_registration_failure)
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

fn local_scope(scope: EnrollmentScope) -> CredentialScope {
    match scope {
        EnrollmentScope::Client => CredentialScope::Client,
        EnrollmentScope::Worker | EnrollmentScope::Unspecified => CredentialScope::Worker,
    }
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
        scope: EnrollmentScope,
        secret: SecretString,
        expected_node: Option<&str>,
    ) -> Result<()>;
}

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
        scope: EnrollmentScope,
        secret: SecretString,
        expected_node: Option<&str>,
    ) -> Result<()> {
        local::verify_credential(self.origin(), budget, scope, secret, expected_node).await
    }
}

struct RemoteApproval<'a> {
    client: &'a CodeEnrollmentClient,
    operator: &'a SecretString,
}

impl ApprovalRegistry for RemoteApproval<'_> {
    async fn preview(
        &self,
        request: PreviewCodeEnrollmentRequest,
    ) -> Result<CodeEnrollmentPreview> {
        Ok(self.client.preview(self.operator, request).await?)
    }

    async fn decide(&self, request: DecideCodeEnrollmentRequest) -> Result<CodeEnrollmentAttempt> {
        Ok(self.client.decide(self.operator, request).await?)
    }

    async fn approval_status(
        &self,
        request: CodeEnrollmentApprovalStatusRequest,
    ) -> Result<CodeEnrollmentAttempt> {
        Ok(self.client.approval_status(self.operator, request).await?)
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
                    // bearers can still be verified through their ordinary RPCs.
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
                slot.clear()?;
                return Err(LocalError::CodeExpired.into());
            }
            State::Denied | State::Cancelled | State::Revoked => {
                slot.clear()?;
                return Err(LocalError::Inactive.into());
            }
            _ => return Err(ClientError::ProtocolIncompatible.into()),
        }
    }
    pending.save(slot)?;
    let staged = load_pending(slot)?.ok_or(LocalError::Store)?;
    if staged.proof != pending.proof
        || staged.operator != pending.operator
        || staged.worker != pending.worker
    {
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
                slot.clear()?;
                return Err(LocalError::CodeExpired.into());
            }
            _ => return Err(LocalError::Inactive.into()),
        }
    } else {
        attempt
    };

    // Active records past completion. Independently verify and promote each
    // candidate while keeping the pending slot available for reconciliation.
    let expected_node = pending
        .effects
        .iter()
        .find_map(|effect| effect.node_id.clone());
    let candidates: Vec<_> = pending.bearers().collect();
    let mut first_error = None;
    for (scope, secret) in candidates {
        let result = async {
            registry
                .verify_credential(
                    local.paths.budget,
                    scope,
                    secret.clone(),
                    expected_node.as_deref(),
                )
                .await?;
            if !pending.active {
                let proof = Zeroizing::new(pending.proof.take());
                pending.active = true;
                if let Err(error) = pending.save(slot) {
                    pending.active = false;
                    pending.proof = *proof;
                    return Err(error);
                }
            }
            local.promote(local_scope(scope), secret)
        }
        .await;
        if let Err(error) = result {
            first_error.get_or_insert(error);
        }
    }
    if let Some(error) = first_error {
        if !pending.active && reconcile_unknown {
            return Err(ClientError::OutcomeUnknown.into());
        }
        return Err(error);
    }
    Ok(active)
}

impl Pending {
    fn confirmed(&self, origin: &str) -> Result<CodeEnrollmentAttempt> {
        let effects = self
            .bearers()
            .map(|(scope, _)| {
                let effect = self
                    .effects
                    .iter()
                    .find(|effect| effect.worker == (scope == EnrollmentScope::Worker))
                    .ok_or(LocalError::Store)?;
                Ok(azami_client::code_enrollment::CodeEnrollmentEffect {
                    scope: scope.into(),
                    credential_id: effect.credential_id.clone(),
                    node_id: effect.node_id.clone(),
                    replaces_existing_node: scope == EnrollmentScope::Worker && self.replace,
                    ..Default::default()
                })
            })
            .collect::<Result<_>>()?;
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
    let (Some(code), Some(phrase)) = (started.code, started.verification_phrase) else {
        return Err(ClientError::ProtocolIncompatible.into());
    };
    terminal.request(origin, &code, &phrase)?;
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
    let mut operator_effect = false;
    let mut worker_effect = false;
    for effect in &expected.effects {
        match effect.scope.as_known() {
            Some(EnrollmentScope::Client) if !operator_effect => operator_effect = true,
            Some(EnrollmentScope::Worker)
                if !worker_effect
                    && effect
                        .node_id
                        .as_deref()
                        .is_some_and(|node| !node.is_empty()) =>
            {
                worker_effect = true;
            }
            _ => return Err(ClientError::ProtocolIncompatible.into()),
        }
    }
    if !operator_effect && !worker_effect {
        return Err(ClientError::ProtocolIncompatible.into());
    }
    terminal.preview(&preview)?;
    let phrase = terminal.phrase().await?;
    if phrase.expose_secret().is_empty() || !terminal.confirm().await? {
        return Err(LocalError::ApprovalPending.into());
    }
    let handle = preview.approval_handle;
    let attempt = match registry
        .decide(DecideCodeEnrollmentRequest {
            approval_handle: handle.clone(),
            decision: Decision::Approve.into(),
            verification_phrase: Some(phrase.expose_secret().to_owned()),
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
    fn request(&self, origin: &str, code: &SecretString, phrase: &SecretString) -> Result<()>;
    async fn code(&self, origin: &str) -> Result<SecretString>;
    fn preview(&self, preview: &CodeEnrollmentPreview) -> Result<()>;
    async fn phrase(&self) -> Result<SecretString>;
    async fn confirm(&self) -> Result<bool>;
    fn approved(&self) -> Result<()>;
}

#[cfg(test)]
mod tests;
