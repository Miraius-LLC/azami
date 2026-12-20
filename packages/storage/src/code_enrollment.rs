//! Durable short-code registration using the existing Ledger writer fence.

pub(super) mod db;

use hmac::{Hmac, KeyInit as _, Mac as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

use crate::{
    LedgerError, Storage,
    ledger::{LedgerWriteTx, database_time_ms},
};

pub type Digest = [u8; 32];

const MINUTE: i64 = 60_000;
const PENDING_WINDOW: i64 = 5 * MINUTE;
const APPROVED_WINDOW: i64 = 24 * 60 * MINUTE;
const POLL_INTERVAL: i64 = 5_000;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
pub enum Scope {
    Client,
    Worker,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[repr(i32)]
pub enum State {
    Pending = 1,
    Approved,
    Active,
    Denied,
    Cancelled,
    Expired,
}

impl State {
    fn from_db(value: i32) -> Result<Self, LedgerError> {
        match value {
            1 => Ok(Self::Pending),
            2 => Ok(Self::Approved),
            // The earlier registry implementation marked completed attempts as 7
            // when a credential was later revoked. Both values record completion.
            3 | 7 => Ok(Self::Active),
            4 => Ok(Self::Denied),
            5 => Ok(Self::Cancelled),
            6 => Ok(Self::Expired),
            _ => Err(LedgerError::InvalidEvent),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum Refusal {
    #[error("invalid code enrollment request")]
    InvalidRequest,
    #[error("code enrollment lookup rejected")]
    LookupRejected,
    #[error("requester proof rejected")]
    RequesterProofRejected,
    #[error("candidate proof rejected")]
    CandidateProofRejected,
    #[error("enrollment authority rejected")]
    AuthorityRejected,
    #[error("enrollment intent conflicts with a reservation")]
    IntentConflict,
    #[error("enrollment capacity is exhausted")]
    Capacity(u64),
    #[error("enrollment polling is too frequent")]
    SlowDown(u64),
    #[error("approval code allocation must be retried")]
    RetryAllocation,
    #[error("enrollment registry is unavailable")]
    RegistryUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effect {
    pub scope: Scope,
    pub credential_id: String,
    pub node_id: Option<String>,
    pub replaces_existing_node: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub id: String,
    pub origin: String,
    pub state: State,
    pub expires_at_ms: i64,
    pub effects: Vec<Effect>,
    pub poll_after_ms: Option<u64>,
}

pub struct Started {
    pub attempt: Attempt,
    pub code: Option<String>,
    pub phrase: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub attempt: Attempt,
    pub handle: String,
    pub label: Option<String>,
}

pub struct Start<'a> {
    pub id: &'a str,
    pub requester: Digest,
    pub candidates: Vec<(Scope, Digest)>,
    pub label: Option<String>,
    pub replacement: Option<String>,
    pub current_worker: Option<Digest>,
}

pub struct Proof<'a> {
    pub lookup: Lookup<'a>,
    pub requester: Option<Digest>,
}

pub enum Lookup<'a> {
    Attempt(&'a str),
    Start(&'a str),
}

pub enum Request<'a> {
    Start(Start<'a>),
    Poll(Proof<'a>),
    Resume(Proof<'a>),
    Complete(Proof<'a>, Vec<(Scope, Digest)>),
    Cancel(Proof<'a>),
    Preview {
        authority: Digest,
        code: &'a str,
    },
    Decide {
        authority: Digest,
        handle: &'a str,
        decision: Decision<'a>,
    },
    ApprovalStatus {
        authority: Digest,
        handle: &'a str,
    },
    CancelByOperator {
        authority: Digest,
        id: &'a str,
    },
}

impl Request<'_> {
    fn approval_authority(&self) -> Option<&Digest> {
        match self {
            Self::Preview { authority, .. }
            | Self::Decide { authority, .. }
            | Self::ApprovalStatus { authority, .. }
            | Self::CancelByOperator { authority, .. } => Some(authority),
            _ => None,
        }
    }
}

/// Source of enrollment review authority. Only the local server may select bootstrap.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Approver {
    Bootstrap,
    EnrolledClient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientStatus {
    Active,
    Revoked,
    Unknown,
}

pub enum Decision<'a> {
    Approve(&'a str),
    Deny,
}

pub enum Reply {
    Started(Started),
    Preview(Preview),
    Attempt(Attempt),
    Completed {
        attempt: Attempt,
        replaced_worker: Option<ReplacedWorker>,
    },
}

pub struct ReplacedWorker {
    pub node_id: String,
    pub credential: Digest,
}

pub struct Registry<'a> {
    pub origin: &'a str,
    pub source: &'a str,
    pub code_key: &'a Digest,
    /// Transitional API credential, never a code-enrollment credential.
    pub legacy_client: Option<&'a Digest>,
}

#[derive(Serialize, Deserialize)]
struct Candidate {
    scope: Scope,
    commitment: Digest,
    credential_id: String,
    node_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    nonce: Digest,
    phrase_digest: Digest,
    label: Option<String>,
    candidates: Vec<Candidate>,
    replacement: Option<String>,
    predecessor: Option<Digest>,
    authority: Option<Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved_by_client: Option<String>,
    next_poll_at: i64,
    poll_interval: i64,
}

struct Row {
    id: String,
    origin: String,
    start_id: String,
    source: String,
    key_id: Vec<u8>,
    requester: Vec<u8>,
    state: State,
    deadline: i64,
    record: Record,
}

impl Row {
    fn unapproved_code_expired(&self) -> bool {
        self.state == State::Expired && self.record.authority.is_none()
    }

    fn attempt(&self) -> Attempt {
        Attempt {
            id: self.id.clone(),
            origin: self.origin.clone(),
            state: self.state,
            expires_at_ms: self.deadline,
            effects: self
                .record
                .candidates
                .iter()
                .map(|candidate| Effect {
                    scope: candidate.scope,
                    credential_id: candidate.credential_id.clone(),
                    node_id: candidate.node_id.clone(),
                    replaces_existing_node: candidate.node_id.is_some()
                        && self.record.replacement.is_some(),
                })
                .collect(),
            poll_after_ms: (self.state == State::Pending)
                .then_some(self.record.poll_interval as u64),
        }
    }

    fn binds(&self, proof: Digest) -> bool {
        equal(
            &self.requester,
            &binding(
                b"requester",
                &[
                    &self.key_id,
                    self.origin.as_bytes(),
                    self.id.as_bytes(),
                    &proof,
                ],
            ),
        )
    }

    fn candidate_commitment(&self, scope: Scope, digest: &Digest) -> Digest {
        commitment(&self.key_id, &self.origin, &self.id, scope, digest)
    }

    fn matches_candidates(&self, proposed: &[(Scope, Digest)]) -> bool {
        self.record.candidates.len() == proposed.len()
            && self.record.candidates.iter().zip(proposed.iter()).all(
                |(recorded, (scope, digest))| {
                    recorded.scope == *scope
                        && equal(
                            &recorded.commitment,
                            &self.candidate_commitment(*scope, digest),
                        )
                },
            )
    }
}

type Verdict<T = Reply> = Result<T, Refusal>;

impl Storage {
    /// Serve one code operation and commit durable rate-limit decisions even on refusal.
    pub async fn code_enrollment(
        &self,
        registry: Registry<'_>,
        request: Request<'_>,
    ) -> Result<Verdict, LedgerError> {
        self.code_enrollment_as(registry, request, Approver::Bootstrap)
            .await
    }

    pub async fn code_enrollment_as(
        &self,
        registry: Registry<'_>,
        request: Request<'_>,
        approver: Approver,
    ) -> Result<Verdict, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let now = database_time_ms(&mut tx).await?;
            let control = db::control(&mut tx).await?;
            if control.recovery != 0
                || control.authority.is_none()
                || control.code_key.as_deref() != Some(key_id(registry.code_key).as_slice())
            {
                return Ok(Err(Refusal::RegistryUnavailable));
            }
            let mut operation = Operation {
                tx: &mut tx,
                registry,
                now,
                control,
                approver,
            };
            if let Some(authority) = request.approval_authority() {
                if !operation.approver_is_current(authority).await? {
                    return Ok(Err(Refusal::AuthorityRejected));
                }
            } else {
                db::expire(operation.tx, now, &key_id(operation.registry.code_key)).await?;
            }
            operation.execute(request).await
        }
        .await;
        match result {
            Ok(Ok(reply)) => Ok(Ok(self.confirm_enrollment_write(tx, Ok(reply)).await?)),
            other => tx.finish(other).await,
        }
    }

    async fn confirm_enrollment_write<T>(
        &self,
        tx: LedgerWriteTx,
        result: Result<T, LedgerError>,
    ) -> Result<T, LedgerError> {
        match result {
            Ok(reply) => {
                tx.commit_confirmed().await?;
                #[cfg(feature = "test-fixtures")]
                if self
                    .lose_prepared_commit_ack
                    .swap(false, std::sync::atomic::Ordering::AcqRel)
                {
                    return Err(LedgerError::CommitUnknown);
                }
                Ok(reply)
            }
            result => tx.finish(result).await,
        }
    }

    pub async fn configure_enrollment_registry(
        &self,
        authority: Option<&Digest>,
        legacy_client: Option<&Digest>,
        worker: Option<&Digest>,
        code_key: Option<&Digest>,
        recovery: bool,
    ) -> Result<(), LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = db::configure(
            &mut tx,
            authority,
            legacy_client,
            worker,
            code_key,
            recovery,
        )
        .await;
        tx.finish(result).await
    }

    pub async fn reset_enrollment_registry(&self, authority: &Digest) -> Result<bool, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = db::reset(&mut tx, authority).await;
        self.confirm_enrollment_write(tx, result).await
    }

    pub async fn revoke_enrolled_client(
        &self,
        origin: &str,
        id: &str,
        authority: &Digest,
    ) -> Result<bool, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            let control = db::control(&mut tx).await?;
            if control.recovery != 0 || !control.authorizes(authority) {
                return Ok(false);
            }
            db::revoke_client(&mut tx, origin, id).await
        }
        .await;
        tx.finish(result).await
    }

    /// Resolve the exact enrolled credential rather than the shared Operator principal.
    pub async fn enrolled_client_id(
        &self,
        origin: &str,
        digest: &Digest,
    ) -> Result<Option<String>, LedgerError> {
        db::authenticate_client(self, origin, digest).await
    }

    pub async fn enrolled_client_status(
        &self,
        origin: &str,
        id: &str,
    ) -> Result<ClientStatus, LedgerError> {
        db::client_status(self, origin, id).await
    }

    pub async fn revoke_own_enrolled_client(
        &self,
        origin: &str,
        expected_id: &str,
        digest: &Digest,
    ) -> Result<bool, LedgerError> {
        let mut tx = crate::ledger::ledger_write!(self).await?;
        let result = async {
            if db::control(&mut tx).await?.recovery != 0
                || db::active_client_id(&mut tx, origin, digest)
                    .await?
                    .as_deref()
                    != Some(expected_id)
            {
                return Ok(false);
            }
            db::revoke_client(&mut tx, origin, expected_id).await
        }
        .await;
        self.confirm_enrollment_write(tx, result).await
    }

    pub async fn authenticate_enrolled_client(
        &self,
        origin: &str,
        digest: &Digest,
    ) -> Result<bool, LedgerError> {
        Ok(self.enrolled_client_id(origin, digest).await?.is_some())
    }
}

struct Operation<'a, 'b> {
    tx: &'a mut LedgerWriteTx,
    registry: Registry<'b>,
    now: i64,
    control: db::Control,
    approver: Approver,
}

impl Operation<'_, '_> {
    async fn execute(&mut self, request: Request<'_>) -> Result<Verdict, LedgerError> {
        match request {
            Request::Start(start) => self.start(start).await,
            Request::Poll(proof) => self.requester(proof, RequesterAction::Poll).await,
            Request::Resume(proof) => self.requester(proof, RequesterAction::Resume).await,
            Request::Complete(proof, candidates) => {
                self.requester(proof, RequesterAction::Complete(candidates))
                    .await
            }
            Request::Cancel(proof) => self.requester(proof, RequesterAction::Cancel).await,
            Request::Preview { authority, code } => self.preview(authority, code).await,
            Request::Decide {
                authority,
                handle,
                decision,
            } => self.review(authority, handle, Some(decision)).await,
            Request::ApprovalStatus { authority, handle } => {
                self.review(authority, handle, None).await
            }
            Request::CancelByOperator { id, .. } => {
                let Some(row) =
                    db::lookup(self.tx, self.registry.origin, Lookup::Attempt(id)).await?
                else {
                    return Ok(Err(Refusal::LookupRejected));
                };
                if !self.can_review(&row) {
                    return Ok(Err(Refusal::LookupRejected));
                }
                let row = self.expire_reviewed(row).await?;
                self.cancel(row).await
            }
        }
    }

    async fn expire_reviewed(&mut self, row: Row) -> Result<Row, LedgerError> {
        db::expire(self.tx, self.now, &key_id(self.registry.code_key)).await?;
        db::lookup(self.tx, &row.origin, Lookup::Attempt(&row.id))
            .await?
            .ok_or(LedgerError::InvalidEvent)
    }

    fn can_review(&self, row: &Row) -> bool {
        self.approver == Approver::Bootstrap
            || row
                .record
                .candidates
                .iter()
                .all(|candidate| candidate.scope == Scope::Worker)
    }

    async fn approver_is_current(&mut self, authority: &Digest) -> Result<bool, LedgerError> {
        match self.approver {
            Approver::Bootstrap => Ok(self.control.authorizes(authority)),
            Approver::EnrolledClient if self.is_legacy_client(authority) => Ok(false),
            Approver::EnrolledClient => {
                Ok(
                    db::active_client_id(self.tx, self.registry.origin, authority)
                        .await?
                        .is_some(),
                )
            }
        }
    }

    fn is_legacy_client(&self, digest: &Digest) -> bool {
        self.registry
            .legacy_client
            .is_some_and(|legacy| equal(legacy, digest))
    }

    async fn budget(
        &mut self,
        kind: db::Budget,
        subject: &str,
    ) -> Result<Option<Refusal>, LedgerError> {
        Ok(db::budget(self.tx, kind, subject, self.now)
            .await?
            .map(Refusal::Capacity))
    }

    async fn start(&mut self, mut start: Start<'_>) -> Result<Verdict, LedgerError> {
        let source = self.registry.source;
        if let Some(refusal) = self.budget(db::Budget::Start, source).await? {
            return Ok(Err(refusal));
        }
        start.candidates.sort_unstable_by_key(|(scope, _)| *scope);
        if start.candidates.is_empty()
            || start
                .candidates
                .windows(2)
                .any(|pair| pair[0].0 == pair[1].0 || pair[0].1 == pair[1].1)
            || (start.replacement.is_some()
                && !start
                    .candidates
                    .iter()
                    .any(|(scope, _)| *scope == Scope::Worker))
            || (start.current_worker.is_some() && start.replacement.is_none())
        {
            return Ok(Err(Refusal::InvalidRequest));
        }
        let origin = self.registry.origin;
        if start
            .candidates
            .iter()
            .any(|(_, digest)| self.is_legacy_client(digest))
        {
            return Ok(Err(Refusal::IntentConflict));
        }
        let existing = db::lookup(self.tx, origin, Lookup::Start(start.id)).await?;
        if let Some(row) = existing {
            if !row.binds(start.requester) {
                return Ok(Err(Refusal::RequesterProofRejected));
            }
            if !row.matches_candidates(&start.candidates)
                || row.record.label != start.label
                || row.record.replacement != start.replacement
            {
                return Ok(Err(Refusal::IntentConflict));
            }
            if self.now >= row.deadline && !row.unapproved_code_expired() {
                return Ok(Err(Refusal::RequesterProofRejected));
            }
            return Ok(Ok(self.started(&row)));
        }
        let predecessor = if let Some(node) = &start.replacement {
            let Some(digest) = db::worker_digest(self.tx, origin, node).await? else {
                return Ok(Err(Refusal::LookupRejected));
            };
            if start
                .current_worker
                .is_some_and(|supplied| !equal(&digest, &supplied))
            {
                return Ok(Err(Refusal::AuthorityRejected));
            }
            Some(digest)
        } else {
            None
        };
        if let Some(ms) = db::capacity(self.tx, State::Pending, Some(source), self.now).await? {
            return Ok(Err(Refusal::Capacity(ms)));
        }
        if let Some(node) = &start.replacement
            && db::pending_replacement(self.tx, origin, node).await?
        {
            return Ok(Err(Refusal::IntentConflict));
        }
        for (_, digest) in &start.candidates {
            if self.control.conflicts(digest)
                || db::was_static(self.tx, digest).await?
                || db::is_reserved(self.tx, digest).await?
            {
                return Ok(Err(Refusal::IntentConflict));
            }
        }
        let id = public_id("attempt")?;
        let key_id = key_id(self.registry.code_key);
        let mut candidates = Vec::new();
        for (scope, digest) in &start.candidates {
            let node_id = match scope {
                Scope::Client => None,
                Scope::Worker => Some(match &start.replacement {
                    Some(node) => node.clone(),
                    None => public_id("node")?,
                }),
            };
            candidates.push(Candidate {
                scope: *scope,
                commitment: commitment(&key_id, origin, &id, *scope, digest),
                credential_id: public_id("credential")?,
                node_id,
            });
        }
        for _ in 0..4 {
            let nonce = random_digest()?;
            let code = short_code(self.registry.code_key, b"code", origin, &id, &nonce);
            let index = keyed(self.registry.code_key, b"index", &[code.as_bytes()]);
            if db::lookup_code(self.tx, &index).await?.is_some() {
                continue;
            }
            let phrase = short_code(self.registry.code_key, b"phrase", origin, &id, &nonce);
            let row = Row {
                requester: binding(
                    b"requester",
                    &[&key_id, origin.as_bytes(), id.as_bytes(), &start.requester],
                )
                .to_vec(),
                id,
                origin: origin.to_owned(),
                start_id: start.id.to_owned(),
                source: source.to_owned(),
                key_id: key_id.to_vec(),
                state: State::Pending,
                deadline: self.now + PENDING_WINDOW,
                record: Record {
                    nonce,
                    phrase_digest: binding(b"phrase-proof", &[phrase.as_bytes()]),
                    label: start.label,
                    candidates,
                    replacement: start.replacement,
                    predecessor,
                    authority: None,
                    approved_by_client: None,
                    next_poll_at: self.now + POLL_INTERVAL,
                    poll_interval: POLL_INTERVAL,
                },
            };
            db::insert(self.tx, &row, &index).await?;
            for (_, digest) in &start.candidates {
                db::reserve(self.tx, digest, Some(&row.id)).await?;
            }
            return Ok(Ok(self.started(&row)));
        }
        Ok(Err(Refusal::RetryAllocation))
    }

    fn started(&self, row: &Row) -> Reply {
        let display = |purpose| {
            (row.state == State::Pending).then(|| {
                let code = short_code(
                    self.registry.code_key,
                    purpose,
                    &row.origin,
                    &row.id,
                    &row.record.nonce,
                );
                format!("{}-{}", &code[..5], &code[5..])
            })
        };
        Reply::Started(Started {
            attempt: row.attempt(),
            code: display(b"code"),
            phrase: display(b"phrase"),
        })
    }

    async fn preview(&mut self, authority: Digest, code: &str) -> Result<Verdict, LedgerError> {
        if let Some(refusal) = self.review_budget(&authority).await? {
            return Ok(Err(refusal));
        }
        let normalized = normalize(code);
        let row = if let Some(code) = normalized {
            let index = keyed(self.registry.code_key, b"index", &[code.as_bytes()]);
            db::lookup_code(self.tx, &index)
                .await?
                .filter(|row| row.origin == self.registry.origin)
        } else {
            None
        };
        let Some(row) = row.filter(|row| self.can_review(row)) else {
            return self.failed_lookup(&authority).await;
        };
        let row = self.expire_reviewed(row).await?;
        if row.state != State::Pending {
            return self.failed_lookup(&authority).await;
        }
        Ok(Ok(Reply::Preview(Preview {
            handle: handle(&authority, &row.origin, &row.id),
            label: row.record.label.clone(),
            attempt: row.attempt(),
        })))
    }

    async fn review_budget(&mut self, authority: &Digest) -> Result<Option<Refusal>, LedgerError> {
        let subject = hex::encode(authority_id(authority));
        if let Some(delay) =
            db::budget_delay(self.tx, db::Budget::Lookup, &subject, self.now).await?
        {
            return Ok(Some(Refusal::Capacity(delay)));
        }
        self.budget(db::Budget::Review, &subject).await
    }

    async fn failed_lookup(&mut self, authority: &Digest) -> Result<Verdict, LedgerError> {
        Ok(Err(self
            .budget(db::Budget::Lookup, &hex::encode(authority_id(authority)))
            .await?
            .unwrap_or(Refusal::LookupRejected)))
    }

    async fn review(
        &mut self,
        authority: Digest,
        supplied: &str,
        decision: Option<Decision<'_>>,
    ) -> Result<Verdict, LedgerError> {
        if let Some(refusal) = self.review_budget(&authority).await? {
            return Ok(Err(refusal));
        }
        let origin = self.registry.origin;
        let Some((id, _)) = supplied.split_once('.') else {
            return self.failed_lookup(&authority).await;
        };
        if !equal(
            supplied.as_bytes(),
            handle(&authority, origin, id).as_bytes(),
        ) {
            return self.failed_lookup(&authority).await;
        }
        let Some(row) = db::lookup(self.tx, origin, Lookup::Attempt(id)).await? else {
            return self.failed_lookup(&authority).await;
        };
        if !self.can_review(&row) {
            return self.failed_lookup(&authority).await;
        }
        let mut row = self.expire_reviewed(row).await?;
        if let Some(decision) = decision
            && row.state == State::Pending
        {
            match decision {
                Decision::Approve(phrase) => {
                    let valid = normalize(phrase).is_some_and(|phrase| {
                        equal(
                            &row.record.phrase_digest,
                            &binding(b"phrase-proof", &[phrase.as_bytes()]),
                        )
                    });
                    if !valid {
                        return self.failed_lookup(&authority).await;
                    }
                    if let Some(ms) = db::capacity(self.tx, State::Approved, None, self.now).await?
                    {
                        return Ok(Err(Refusal::Capacity(ms)));
                    }
                    row.state = State::Approved;
                    row.deadline = self.now + APPROVED_WINDOW;
                    row.record.authority = self
                        .control
                        .authority
                        .as_deref()
                        .and_then(|id| id.try_into().ok());
                    if self.approver == Approver::EnrolledClient {
                        row.record.approved_by_client =
                            db::active_client_id(self.tx, origin, &authority).await?;
                    }
                    db::save(self.tx, &row, true).await?;
                }
                Decision::Deny => {
                    row.state = State::Denied;
                    db::close(self.tx, &row).await?;
                }
            }
        }
        Ok(Ok(Reply::Attempt(row.attempt())))
    }

    async fn requester(
        &mut self,
        proof: Proof<'_>,
        action: RequesterAction,
    ) -> Result<Verdict, LedgerError> {
        let mut row = db::lookup(self.tx, self.registry.origin, proof.lookup).await?;
        let valid = row.as_ref().is_some_and(|row| {
            proof.requester.is_some_and(|proof| row.binds(proof))
                && (self.now < row.deadline
                    || row.unapproved_code_expired()
                    || (row.state == State::Expired && matches!(action, RequesterAction::Resume)))
        });
        if !valid || !matches!(action, RequesterAction::Cancel) {
            let recovery = valid
                && row
                    .as_ref()
                    .is_some_and(|row| matches!(row.state, State::Approved | State::Active))
                && matches!(
                    action,
                    RequesterAction::Resume | RequesterAction::Complete(_)
                );
            let (budget, subject) = if recovery {
                (
                    db::Budget::Recover,
                    row.as_ref().ok_or(LedgerError::InvalidEvent)?.id.as_str(),
                )
            } else {
                (db::Budget::Poll, self.registry.source)
            };
            if let Some(refusal) = self.budget(budget, subject).await? {
                return Ok(Err(refusal));
            }
        }
        if !valid {
            return Ok(Err(Refusal::RequesterProofRejected));
        }
        let row = row.take().ok_or(LedgerError::InvalidEvent)?;
        match action {
            RequesterAction::Complete(candidates) => self.complete(row, candidates).await,
            RequesterAction::Cancel => self.cancel(row).await,
            RequesterAction::Resume if row.state == State::Active => Ok(Ok(completed(&row))),
            RequesterAction::Poll | RequesterAction::Resume => self.poll(row).await,
        }
    }

    async fn poll(&mut self, mut row: Row) -> Result<Verdict, LedgerError> {
        if row.state != State::Pending {
            return Ok(Ok(Reply::Attempt(row.attempt())));
        }
        let too_early = self.now < row.record.next_poll_at;
        if too_early {
            row.record.poll_interval = row.record.poll_interval.saturating_add(POLL_INTERVAL);
        }
        row.record.next_poll_at = self.now.saturating_add(row.record.poll_interval);
        db::save(self.tx, &row, false).await?;
        if too_early {
            return Ok(Err(Refusal::SlowDown(row.record.poll_interval as u64)));
        }
        Ok(Ok(Reply::Attempt(row.attempt())))
    }

    async fn cancel(&mut self, mut row: Row) -> Result<Verdict, LedgerError> {
        if matches!(row.state, State::Pending | State::Approved) {
            row.state = State::Cancelled;
            db::close(self.tx, &row).await?;
        }
        Ok(Ok(Reply::Attempt(row.attempt())))
    }

    async fn complete(
        &mut self,
        mut row: Row,
        mut proofs: Vec<(Scope, Digest)>,
    ) -> Result<Verdict, LedgerError> {
        proofs.sort_unstable_by_key(|(scope, _)| *scope);
        if !row.matches_candidates(&proofs) {
            return Ok(Err(Refusal::CandidateProofRejected));
        }
        if proofs
            .iter()
            .any(|(_, digest)| self.is_legacy_client(digest))
        {
            return Ok(Err(Refusal::IntentConflict));
        }
        if row.state == State::Active {
            return Ok(Ok(completed(&row)));
        }
        if row.state != State::Approved {
            return Ok(Ok(Reply::Attempt(row.attempt())));
        }
        if row
            .record
            .authority
            .as_ref()
            .map(|digest| digest.as_slice())
            != self.control.authority.as_deref()
            || if let Some(id) = row.record.approved_by_client.as_deref() {
                !db::client_is_active(self.tx, &row.origin, id).await?
            } else {
                false
            }
        {
            row.state = State::Cancelled;
            db::close(self.tx, &row).await?;
            return Ok(Err(Refusal::AuthorityRejected));
        }
        for (_, digest) in &proofs {
            if self.control.conflicts(digest) || db::was_static(self.tx, digest).await? {
                return Ok(Err(Refusal::IntentConflict));
            }
        }
        if let Some(node) = &row.record.replacement
            && db::worker_digest(self.tx, &row.origin, node).await? != row.record.predecessor
        {
            row.state = State::Cancelled;
            db::close(self.tx, &row).await?;
            return Ok(Err(Refusal::IntentConflict));
        }
        for (candidate, (_, digest)) in row.record.candidates.iter().zip(&proofs) {
            db::activate(self.tx, &row, candidate, digest).await?;
        }
        row.state = State::Active;
        db::save(self.tx, &row, true).await?;
        Ok(Ok(completed(&row)))
    }
}

fn completed(row: &Row) -> Reply {
    Reply::Completed {
        attempt: row.attempt(),
        replaced_worker: row
            .record
            .replacement
            .as_ref()
            .zip(row.record.predecessor)
            .map(|(node, credential)| ReplacedWorker {
                node_id: node.clone(),
                credential,
            }),
    }
}

enum RequesterAction {
    Poll,
    Resume,
    Complete(Vec<(Scope, Digest)>),
    Cancel,
}

fn random_digest() -> Result<Digest, LedgerError> {
    let mut nonce = [0; 32];
    getrandom::fill(&mut nonce).map_err(|_| LedgerError::Write)?;
    Ok(nonce)
}

fn public_id(prefix: &str) -> Result<String, LedgerError> {
    Ok(format!("{prefix}:{}", hex::encode(&random_digest()?[..16])))
}

pub(super) fn authority_id(digest: &Digest) -> Digest {
    binding(b"authority-generation", &[digest])
}

fn key_id(key: &Digest) -> Digest {
    binding(b"code-key-generation", &[key])
}

fn commitment(
    registry_key: &[u8],
    origin: &str,
    id: &str,
    scope: Scope,
    digest: &Digest,
) -> Digest {
    let scope: &[u8] = match scope {
        Scope::Client => b"client",
        Scope::Worker => b"worker",
    };
    binding(
        b"candidate",
        &[
            registry_key,
            origin.as_bytes(),
            id.as_bytes(),
            scope,
            digest,
        ],
    )
}

fn binding(purpose: &[u8], fields: &[&[u8]]) -> Digest {
    let mut hash = Sha256::new();
    hash.update(b"azami-code-enrollment-v1\0");
    hash.update(purpose);
    for field in fields {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field);
    }
    hash.finalize().into()
}

fn keyed(key: &Digest, purpose: &[u8], fields: &[&[u8]]) -> Digest {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("fixed HMAC key");
    mac.update(&binding(purpose, fields));
    mac.finalize().into_bytes().into()
}

fn short_code(key: &Digest, purpose: &[u8], origin: &str, id: &str, nonce: &Digest) -> String {
    let value = keyed(key, purpose, &[origin.as_bytes(), id.as_bytes(), nonce]);
    let mut word = [0; 8];
    word.copy_from_slice(&value[..8]);
    let bits = u64::from_be_bytes(word);
    (0..10)
        .map(|i| char::from(ALPHABET[((bits >> (59 - 5 * i)) & 31) as usize]))
        .collect()
}

fn normalize(input: &str) -> Option<String> {
    let mut output = String::with_capacity(10);
    for byte in input.bytes() {
        let symbol = match byte.to_ascii_uppercase() {
            b'-' | b' ' => continue,
            b'O' => b'0',
            b'I' | b'L' => b'1',
            other => other,
        };
        if !ALPHABET.contains(&symbol) || output.len() == 10 {
            return None;
        }
        output.push(char::from(symbol));
    }
    (output.len() == 10).then_some(output)
}

fn handle(authority: &Digest, origin: &str, id: &str) -> String {
    format!(
        "{id}.{}",
        hex::encode(keyed(
            authority,
            b"approval-handle",
            &[origin.as_bytes(), id.as_bytes()]
        ))
    )
}

fn equal(left: &[u8], right: &[u8]) -> bool {
    bool::from(left.ct_eq(right))
}

#[cfg(test)]
mod tests;
