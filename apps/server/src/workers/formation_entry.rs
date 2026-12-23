mod prepare;
mod read;
mod write;

use std::sync::{Arc, Weak};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use azami_formation::SeatBinding;
use azami_protocol::owned_session::ExternalSession;
use azami_protocol::{azami::v1::PrepareFormationEntryRequest, formation_entry::Route};
use azami_storage::{MemberPlacement, MemberTaskSelection, RecordedMemberCommand};
use secrecy::SecretString;
use sha2::{Digest, Sha256};
use thiserror::Error;

const DEFAULT_PENDING_CAPACITY: usize = 1024;
const MAX_PREPARATION_LIFETIME: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RequestedEntry {
    pub(super) route: Route,
    pub(super) team: Option<String>,
    pub(super) targets: Vec<String>,
    pub(super) command_id: Option<String>,
    pub(super) payload_digest: [u8; 32],
    pub(super) reconcile_only: bool,
    pub(super) announcement: bool,
    cli_owned: bool,
}

impl RequestedEntry {
    fn spends_write_proof_on_refusal(route: Route) -> bool {
        matches!(
            route,
            Route::TaskClose
                | Route::TaskCancel
                | Route::MemberSeating
                | Route::TeamRename
                | Route::TeamClose
                | Route::MemberRebind
                | Route::MemberRestart
        )
    }

    fn infers_task(&self) -> bool {
        self.targets.is_empty()
            && !self.reconcile_only
            && matches!(self.route, Route::TaskRead | Route::TaskWrite)
    }

    fn permits_named_team(
        &self,
        run: &azami_formation::Run,
        member: &azami_formation::MemberId,
        role: &azami_formation::RoleId,
        binding: &SeatBinding,
    ) -> bool {
        use azami_application::RunIntent;
        use azami_formation::TaskId;
        let principal = RunPrincipal::Member {
            placement_event: None,
            run: run.id().clone(),
            member: member.clone(),
            role: role.clone(),
            binding: binding.clone(),
        };
        let permits = |intent: RunIntent<'_>| principal.authorize(run, intent).is_ok();
        match self.route {
            Route::TaskCreate => self.targets.first().is_some_and(|recipient| {
                run.select_seated_member(recipient)
                    .is_some_and(|assignee| permits(RunIntent::CreateTask { assignee }))
            }),
            Route::TaskRead | Route::TaskWait => self.targets.iter().all(|task| {
                permits(RunIntent::ReadReports {
                    task: &TaskId(task.clone()),
                })
            }),
            Route::TaskWrite => self.targets.iter().all(|task| {
                permits(RunIntent::Report {
                    task: &TaskId(task.clone()),
                })
            }),
            Route::MemberRebind | Route::MemberRebindPreview | Route::MemberSeating => {
                permits(RunIntent::Seat)
            }
            Route::TaskList
            | Route::MemberShow
            | Route::TeamShow
            | Route::TeamList
            | Route::MemberList
            | Route::PaneList
            | Route::MessageRead
            | Route::MessageSent
            | Route::MessageWrite
            | Route::TaskClose
            | Route::TaskCancel
            | Route::TeamRename
            | Route::TeamClose
            | Route::TaskWaitOpen
            | Route::MemberRestart => true,
        }
    }
}

impl TryFrom<&PrepareFormationEntryRequest> for RequestedEntry {
    type Error = EntryError;

    fn try_from(request: &PrepareFormationEntryRequest) -> Result<Self, Self::Error> {
        if request.version != 1 {
            return Err(EntryError::UnsupportedVersion);
        }
        let route = u8::try_from(request.route.to_i32())
            .ok()
            .and_then(Route::from_code)
            .ok_or(EntryError::InvalidScope)?;
        let valid_target_count = match route {
            Route::TaskCreate
            | Route::TaskClose
            | Route::TaskCancel
            | Route::MemberRebind
            | Route::MemberRestart
            | Route::MemberRebindPreview => request.target_ids.len() == 1,
            Route::TaskRead | Route::TaskWrite => request.target_ids.len() <= 1,
            Route::TaskWait => !request.target_ids.is_empty(),
            _ => request.target_ids.is_empty(),
        };
        let reconcilable = matches!(
            route,
            Route::TaskCreate | Route::TaskWrite | Route::MemberRebind | Route::TeamClose
        );
        let writes = reconcilable || Self::spends_write_proof_on_refusal(route);
        let message_write = route == Route::MessageWrite;
        if !valid_target_count
            || request.target_ids.iter().any(|id| !valid_id(id))
            || (!request.team_id.is_empty() && !valid_id(&request.team_id))
            || (matches!(route, Route::TeamRename | Route::TeamClose)
                && !request.team_id.starts_with("run:"))
            || (request.team_name.is_some() && !request.team_id.is_empty())
            || (matches!(route, Route::TeamList | Route::PaneList)
                && (request.team_name.is_some() || !request.team_id.is_empty()))
            || (writes && !valid_id(&request.command_id))
            || (!writes && !message_write && !request.command_id.is_empty())
            || (message_write
                && !request.command_id.is_empty()
                && (!valid_id(&request.command_id)
                    || (request.team_id.is_empty() && !request.operator_message)))
            || message_write != request.message_write.as_option().is_some()
            || (request.seating_lookup.is_some() && route != Route::MemberSeating)
            || (request.reconcile_only && (!reconcilable || request.team_name.is_some()))
        {
            return Err(EntryError::InvalidScope);
        }
        Ok(Self {
            route,
            team: (!request.team_id.is_empty()).then(|| request.team_id.clone()),
            targets: request.target_ids.clone(),
            command_id: (!request.command_id.is_empty()).then(|| request.command_id.clone()),
            payload_digest: request
                .payload_digest
                .as_slice()
                .try_into()
                .map_err(|_| EntryError::InvalidScope)?,
            reconcile_only: request.reconcile_only,
            announcement: false,
            cli_owned: false,
        })
    }
}

fn valid_id(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

fn permits_observation_gap(route: Route) -> bool {
    matches!(
        route,
        Route::MessageRead
            | Route::MessageWrite
            | Route::TaskCreate
            | Route::TaskRead
            | Route::TaskList
            | Route::TaskWait
            | Route::TaskWaitOpen
            | Route::TaskWrite
    )
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct PreparedEntry {
    pub(super) request: RequestedEntry,
    pub(super) origin: String,
    pub(super) worker_digest: [u8; 32],
    pub(super) binding: SeatBinding,
    pub(super) observation: Option<(String, String)>,
    pub(super) placements: Vec<MemberPlacement>,
}

impl PreparedEntry {
    pub(super) fn is_owned(&self) -> bool {
        !ExternalSession::classify(&self.binding.session_id).is_native()
    }

    fn same_scope(&self, current: &Self) -> bool {
        self.request == current.request
            && self.origin == current.origin
            && self.worker_digest == current.worker_digest
            && self.binding == current.binding
            && (permits_observation_gap(self.request.route)
                || self.observation == current.observation)
            && self.placements.len() == current.placements.len()
            && self
                .placements
                .iter()
                .zip(&current.placements)
                .all(|(a, b)| {
                    a.seat.run == b.seat.run
                        && a.seat.member == b.seat.member
                        && a.seat.role == b.seat.role
                        && a.event_id == b.event_id
                        && a.ended == b.ended
                })
    }
}

#[derive(Debug, Error)]
pub(super) enum EntryError {
    #[error("Shared Formation entry version is unsupported")]
    UnsupportedVersion,
    #[error("Invalid Formation command scope")]
    InvalidScope,
    #[error("Formation preparation is no longer current")]
    Rejected,
    #[error("Formation preparation is temporarily unavailable")]
    Unavailable,
}

#[cfg(test)]
pub(super) type OwnedTaskListReleasePause = (
    tokio::sync::oneshot::Sender<azami_protocol::azami::v1::FormationEntryInboxes>,
    tokio::sync::oneshot::Receiver<()>,
);

pub(super) struct FormationPreparations {
    capacity: usize,
    write_slots: Arc<tokio::sync::Semaphore>,
    issuer: Option<HeaderValue>,
    proofs: HashMap<[u8; 32], (PendingEntry<Proof>, Weak<tokio::sync::OwnedSemaphorePermit>)>,
    readers: HashMap<[u8; 32], PendingEntry>,
}

struct PendingEntry<T = PreparedEntry> {
    scope: T,
    expires_at: Instant,
}

enum Proof {
    Member(PreparedEntry),
    Operator(OperatorEntry),
}

impl Proof {
    fn starts_delivery(&self) -> bool {
        let scope = match self {
            Self::Member(prepared) => &prepared.request,
            Self::Operator(prepared) => &prepared.request,
        };
        !scope.reconcile_only
            && matches!(
                scope.route,
                Route::TaskCreate | Route::TaskWrite | Route::MessageWrite
            )
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct OperatorEntry {
    pub(super) request: RequestedEntry,
    pub(super) operator: String,
    pub(super) origin: String,
}

impl Default for FormationPreparations {
    fn default() -> Self {
        Self::new(DEFAULT_PENDING_CAPACITY)
    }
}

impl FormationPreparations {
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            write_slots: Arc::new(tokio::sync::Semaphore::new(
                capacity.min(tokio::sync::Semaphore::MAX_PERMITS),
            )),
            issuer: super::random_identifier()
                .ok()
                .and_then(|id| HeaderValue::from_str(&id).ok()),
            proofs: HashMap::new(),
            readers: HashMap::new(),
        }
    }

    pub(super) fn issue(
        &mut self,
        scope: PreparedEntry,
        now: Instant,
        credential_lifetime: Duration,
    ) -> Result<SecretString, EntryError> {
        self.issue_proof(Proof::Member(scope), now, credential_lifetime)
    }

    fn issue_proof(
        &mut self,
        scope: Proof,
        now: Instant,
        credential_lifetime: Duration,
    ) -> Result<SecretString, EntryError> {
        let delivery = scope.starts_delivery();
        let mut count = 0;
        self.proofs.retain(|_, (pending, _)| {
            let live = now < pending.expires_at;
            count += usize::from(live && pending.scope.starts_delivery() == delivery);
            live
        });
        if count >= self.capacity {
            return Err(EntryError::Unavailable);
        }
        let mut randomness = [0; 32];
        getrandom::fill(&mut randomness).map_err(|_| EntryError::Unavailable)?;
        let token = hex::encode(randomness);
        let expires_at = now
            .checked_add(credential_lifetime.min(MAX_PREPARATION_LIFETIME))
            .ok_or(EntryError::Unavailable)?;
        let Entry::Vacant(entry) = self.proofs.entry(token_digest(&token)) else {
            return Err(EntryError::Unavailable);
        };
        entry.insert((PendingEntry { scope, expires_at }, Weak::new()));
        Ok(SecretString::from(token))
    }

    fn write_slot(&self) -> Result<tokio::sync::OwnedSemaphorePermit, EntryError> {
        Arc::clone(&self.write_slots)
            .try_acquire_owned()
            .map_err(|_| EntryError::Unavailable)
    }

    fn start_delivery(
        &mut self,
        token: &str,
        now: Instant,
    ) -> Result<Option<Arc<tokio::sync::OwnedSemaphorePermit>>, EntryError> {
        let Some((pending, running)) = self.proofs.get_mut(&token_digest(token)) else {
            return Ok(None);
        };
        if now >= pending.expires_at || !pending.scope.starts_delivery() {
            return Ok(None);
        }
        if running.strong_count() != 0 {
            return Err(EntryError::Rejected);
        }
        let slot = Arc::new(
            Arc::clone(&self.write_slots)
                .try_acquire_owned()
                .map_err(|_| EntryError::Unavailable)?,
        );
        *running = Arc::downgrade(&slot);
        Ok(Some(slot))
    }

    fn open_reader(
        &mut self,
        scope: PreparedEntry,
        now: Instant,
        lifetime: Duration,
    ) -> Result<SecretString, EntryError> {
        self.readers.retain(|_, reader| now < reader.expires_at);
        if self.readers.len() >= self.capacity {
            return Err(EntryError::Unavailable);
        }
        let token = super::random_identifier().map_err(|_| EntryError::Unavailable)?;
        let expires_at = now.checked_add(lifetime).ok_or(EntryError::Unavailable)?;
        let Entry::Vacant(entry) = self.readers.entry(token_digest(&token)) else {
            return Err(EntryError::Unavailable);
        };
        entry.insert(PendingEntry { scope, expires_at });
        Ok(SecretString::from(token))
    }

    fn reader(&self, token: &str, now: Instant) -> Option<PreparedEntry> {
        let reader = self.readers.get(&token_digest(token))?;
        (now < reader.expires_at).then(|| reader.scope.clone())
    }

    pub(super) fn inspect(&self, token: &str, now: Instant) -> Option<PreparedEntry> {
        let (pending, _) = self.proofs.get(&token_digest(token))?;
        let Proof::Member(scope) = &pending.scope else {
            return None;
        };
        (now < pending.expires_at).then(|| scope.clone())
    }

    pub(super) fn consume(
        &mut self,
        token: &str,
        current: &PreparedEntry,
        now: Instant,
    ) -> Result<(), EntryError> {
        self.consume_matching(
            token,
            now,
            |scope| matches!(scope, Proof::Member(scope) if scope.same_scope(current)),
        )
    }

    fn consume_matching(
        &mut self,
        token: &str,
        now: Instant,
        matches: impl FnOnce(&Proof) -> bool,
    ) -> Result<(), EntryError> {
        let Entry::Occupied(entry) = self.proofs.entry(token_digest(token)) else {
            return Err(EntryError::Rejected);
        };
        let (prepared, _) = entry.get();
        if now >= prepared.expires_at || !matches(&prepared.scope) {
            return Err(EntryError::Rejected);
        }
        entry.remove();
        Ok(())
    }
}

fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn looks_like_formation_proof(token: &str) -> bool {
    token.len() == 64 && token.as_bytes().iter().all(u8::is_ascii_hexdigit)
}

use axum::http::{HeaderValue, header};
use azami_formation::RunId;
use azami_protocol::{
    FORMATION_ENTRY_CAPABILITY, FORMATION_ISSUER_HEADER, FORMATION_PREPARATION_HEADER,
    azami::v1::{FormationEntryActor, PrepareFormationEntryResponse},
    formation_entry::Authority,
};
use azami_storage::{LedgerError, MemberEntryAccess, MemberEntryAuthorization, MemberEntryQuery};

fn placement_access(route: Route) -> MemberEntryAccess {
    match route {
        Route::TeamList => MemberEntryAccess::ActiveDirectory,
        Route::TeamShow
        | Route::MemberShow
        | Route::MemberList
        | Route::TaskRead
        | Route::MessageRead
        | Route::MessageSent
        | Route::PaneList
        | Route::MemberRebindPreview
        | Route::MemberSeating
        | Route::TaskCreate
        | Route::TaskWrite
        | Route::TaskWait
        | Route::TaskWaitOpen => MemberEntryAccess::SharedReadSnapshot,
        Route::TaskList | Route::TaskClose => MemberEntryAccess::SharedWriterFence,
        _ => MemberEntryAccess::WriterFence,
    }
}
use connectrpc::{ConnectError, RequestContext, Response};
use secrecy::ExposeSecret as _;

use super::{WorkerTransport, discovery_revision, request_credential};

impl EntryError {
    fn rpc_error(self) -> ConnectError {
        let message = self.to_string();
        match self {
            Self::UnsupportedVersion => ConnectError::unimplemented(message),
            Self::InvalidScope => ConnectError::invalid_argument(message),
            Self::Rejected => ConnectError::permission_denied("formation_preparation_rejected"),
            Self::Unavailable => ConnectError::unavailable(message),
        }
    }
}

fn select_named_team(
    name: &azami_formation::TeamName,
    placements: &mut Vec<MemberPlacement>,
    infer_task: bool,
) -> Result<String, ConnectError> {
    placements
        .retain(|placement| !placement.ended && placement.seat.team_name.as_ref() == Some(name));
    if placements.is_empty() {
        return Err(ConnectError::failed_precondition("team_name_not_found"));
    }
    if infer_task {
        // Keep a seat that has multiple open Tasks so the caller must
        // disambiguate it. An empty seat cannot supply an inferred Task.
        placements.retain(|placement| {
            matches!(
                placement.inferred_task,
                Some(MemberTaskSelection::One(_) | MemberTaskSelection::Ambiguous(_))
            )
        });
        if placements.is_empty() {
            return Err(ConnectError::failed_precondition("task_selection_no_match"));
        }
    }
    let mut candidates: Vec<_> = placements
        .iter()
        .map(|placement| placement.seat.run.0.clone())
        .collect();
    candidates.sort();
    candidates.dedup();
    if candidates.len() == 1 {
        return Ok(candidates.remove(0));
    }
    candidates.truncate(5);
    let detail = azami_protocol::azami::v1::TeamNameCandidates {
        team_ids: candidates,
        ..Default::default()
    };
    Err(
        ConnectError::failed_precondition("team_name_ambiguous").with_detail(
            connectrpc::ErrorDetail::from_message("azami.v1.TeamNameCandidates", &detail),
        ),
    )
}

fn formation_entry_actor(placement: &MemberPlacement) -> FormationEntryActor {
    FormationEntryActor {
        team_id: placement.seat.run.0.clone(),
        team_name: placement
            .seat
            .team_name
            .as_ref()
            .map(|name| name.as_str().to_owned()),
        member_id: placement.seat.member.0.clone(),
        placement_event_id: placement.event_id.clone(),
        ..Default::default()
    }
}

fn preparation_response(
    proof: SecretString,
    issuer: Option<HeaderValue>,
    mut body: PrepareFormationEntryResponse,
) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
    let mut proof = HeaderValue::from_str(proof.expose_secret())
        .map_err(|_| EntryError::Unavailable.rpc_error())?;
    proof.set_sensitive(true);
    body.version = 1;
    body.capabilities
        .insert(0, FORMATION_ENTRY_CAPABILITY.to_owned());
    let mut response = Response::new(body)
        .with_header(FORMATION_PREPARATION_HEADER, proof)
        .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(issuer) = issuer {
        response = response.with_header(FORMATION_ISSUER_HEADER, issuer);
    }
    Ok(response)
}

fn resolve_entry_targets(
    scope: &mut RequestedEntry,
    placements: &mut [MemberPlacement],
) -> Result<(), ConnectError> {
    let authority = scope
        .route
        .authority(false)
        .ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
    if placements.is_empty() && !(scope.route == Route::MemberShow && scope.team.is_none()) {
        return Err(member_selection_no_match());
    }
    if matches!(authority, Authority::SingleSeat | Authority::ReportReader) && placements.len() > 1
    {
        let code = "member_selection_ambiguous";
        if matches!(scope.route, Route::TaskRead | Route::MessageRead) {
            let mut teams = placements
                .iter()
                .map(|placement| placement.seat.run.0.clone())
                .collect::<Vec<_>>();
            teams.sort_unstable();
            teams.dedup();
            return Err(read_selection_ambiguous(code, teams));
        }
        return Err(ConnectError::failed_precondition(code));
    }
    if scope.targets.is_empty() && matches!(scope.route, Route::TaskRead | Route::TaskWrite) {
        match placements[0].inferred_task.take() {
            Some(MemberTaskSelection::One(task)) => scope.targets.push(task.0),
            Some(MemberTaskSelection::None) => {
                return Err(ConnectError::failed_precondition("task_selection_no_match"));
            }
            Some(MemberTaskSelection::Ambiguous(tasks)) => {
                let code = "task_selection_ambiguous";
                if scope.route == Route::TaskRead {
                    return Err(read_selection_ambiguous(
                        code,
                        tasks.into_iter().map(|task| task.0).collect(),
                    ));
                }
                return Err(ConnectError::failed_precondition(code));
            }
            None => return Err(EntryError::InvalidScope.rpc_error()),
        }
    }
    Ok(())
}

fn read_selection_ambiguous(code: &'static str, mut ids: Vec<String>) -> ConnectError {
    ids.truncate(5);
    let detail = azami_protocol::azami::v1::ReadSelectionCandidates {
        ids,
        ..Default::default()
    };
    ConnectError::failed_precondition(code).with_detail(connectrpc::ErrorDetail::from_message(
        "azami.v1.ReadSelectionCandidates",
        &detail,
    ))
}

fn operation_authorized(
    scope: &RequestedEntry,
    run: &azami_formation::Run,
    placement: &MemberPlacement,
    binding: &SeatBinding,
    short_targets: Option<&[String]>,
) -> bool {
    use azami_application::RunIntent;
    use azami_formation::TaskId;

    let seat = &placement.seat;
    let principal = RunPrincipal::Member {
        placement_event: None,
        run: seat.run.clone(),
        member: seat.member.clone(),
        role: seat.role.clone(),
        binding: binding.clone(),
    };
    let permits = |intent| principal.authorize(run, intent).is_ok();
    let targets = short_targets.unwrap_or(&scope.targets);
    match scope.route {
        Route::TaskCreate => run
            .select_seated_member(&scope.targets[0])
            .is_some_and(|assignee| permits(RunIntent::CreateTask { assignee })),
        Route::TaskRead | Route::TaskWrite => {
            let target = match (targets, &placement.inferred_task) {
                ([task], _) => TaskId(task.clone()),
                ([], Some(MemberTaskSelection::One(task))) => task.clone(),
                _ => return false,
            };
            if scope.route == Route::TaskWrite {
                permits(RunIntent::Report { task: &target })
            } else {
                permits(RunIntent::ReadReports { task: &target })
            }
        }
        Route::TaskWait => targets.iter().all(|target| {
            principal
                .authorize(
                    run,
                    RunIntent::ReadReports {
                        task: &TaskId(target.clone()),
                    },
                )
                .is_ok()
        }),
        Route::TaskWaitOpen | Route::TaskClose => permits(RunIntent::CloseTask),
        Route::TaskCancel => permits(RunIntent::CancelTask),
        Route::MemberRebind | Route::MemberSeating => permits(RunIntent::Seat),
        Route::MemberRebindPreview => {
            permits(RunIntent::Seat)
                && targets
                    .first()
                    .is_some_and(|target| target != &seat.member.0)
        }
        Route::TaskList => permits(RunIntent::Inbox {
            recipient: &seat.member,
        }),
        Route::TeamShow if placement.ended => permits(RunIntent::ReadLateDeliveryReceipts),
        Route::TeamShow | Route::MemberShow | Route::MemberList | Route::PaneList => {
            permits(RunIntent::Status)
        }
        // TeamList aggregates the coordinator's owner across matching seats.
        Route::TeamList => false,
        Route::MessageRead
        | Route::MessageSent
        | Route::MessageWrite
        | Route::TeamRename
        | Route::TeamClose
        | Route::MemberRestart => true,
    }
}

fn rebind_target_unseated(scope: &RequestedEntry, run: &azami_formation::Run) -> bool {
    scope.route == Route::MemberRebindPreview
        && run
            .seat_binding(&azami_formation::MemberId(scope.targets[0].clone()))
            .is_none()
}

use azami_application::RunPrincipal;
use azami_protocol::{
    azami::v1::{
        ExecuteFormationEntryRequest, ExecuteFormationEntryResponse,
        execute_formation_entry_request::Command as WireCommand,
        execute_formation_entry_response::Result as WireResult,
    },
    formation_entry::Intent,
};
use azami_storage::MemberWriteAdmission;
use connectrpc::{Encodable, ServiceRequest, ServiceResult};

impl WorkerTransport {
    async fn reject_formation_proof(&self, origin: &str, digest: &[u8; 32]) -> ConnectError {
        if let Err(error) = self.authenticate_credential(origin, digest).await {
            return error;
        }
        self.formation_proof_rejection()
    }

    fn formation_proof_rejection(&self) -> ConnectError {
        let mut rejection = EntryError::Rejected.rpc_error();
        if let Some(issuer) = &self
            .formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .issuer
        {
            rejection
                .response_headers_mut()
                .insert(FORMATION_ISSUER_HEADER, issuer.clone());
        }
        rejection
    }

    async fn execute_operator_rebind(
        &self,
        command: WireCommand,
        pending: &OperatorEntry,
        token: &str,
    ) -> Result<WireResult, ConnectError> {
        use super::rebind::{rebind_error, rebind_result};
        use azami_formation::{MemberId, RunId};
        use azami_storage::RebindAuthority;

        let scope = &pending.request;
        let (team, member, id, intent) = match &command {
            WireCommand::PreviewMemberRebind(request) => (
                &request.team_id,
                &request.member_id,
                None,
                Intent::MemberRebindPreview {
                    member: &request.member_id,
                },
            ),
            WireCommand::RebindMember(request)
                if request.target.is_empty() == scope.reconcile_only =>
            {
                (
                    &request.team_id,
                    &request.member_id,
                    Some(request.command_id.as_str()),
                    Intent::MemberRebind {
                        member: &request.member_id,
                        target: &request.target,
                    },
                )
            }
            _ => return Err(EntryError::Rejected.rpc_error()),
        };
        if scope.route != intent.route()
            || scope.team.as_ref() != Some(team)
            || scope.targets.as_slice() != [member.as_str()]
            || scope.command_id.as_deref() != id
            || scope.payload_digest != intent.payload_digest()
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        self.consume_operator_entry_proof(pending, token)
            .map_err(rebind_error)?;
        let authority = RebindAuthority::Owner(&pending.operator);
        Ok(match command {
            WireCommand::PreviewMemberRebind(request) => WireResult::MemberRebindPreview(Box::new(
                self.preview_rebind(&RunId(request.team_id), &authority, request.member_id)
                    .await
                    .map_err(rebind_error)?,
            )),
            WireCommand::RebindMember(request) if scope.reconcile_only => {
                let member = MemberId(request.member_id);
                let result = self
                    .storage
                    .recorded_owner_rebind(
                        &RunId(request.team_id),
                        &member,
                        &pending.operator,
                        &request.command_id,
                    )
                    .await
                    .map_err(rebind_error)?;
                WireResult::MemberRebound(Box::new(rebind_result(result, &member)?))
            }
            WireCommand::RebindMember(request) => {
                WireResult::MemberRebound(Box::new(self.execute_rebind(*request, authority).await?))
            }
            _ => return Err(EntryError::Rejected.rpc_error()),
        })
    }

    pub(super) fn consume_operator_entry_proof(
        &self,
        scope: &OperatorEntry,
        token: &str,
    ) -> Result<(), LedgerError> {
        self.formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .consume_matching(
                token,
                Instant::now(),
                |current| matches!(current, Proof::Operator(current) if current == scope),
            )
            .map_err(|_| LedgerError::SeatBindingChanged)
    }

    pub(super) async fn prepare_formation_entry<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, PrepareFormationEntryRequest>,
    ) -> ServiceResult<impl Encodable<PrepareFormationEntryResponse> + Send + use<'a>> {
        self.prepare_formation_scope(&ctx, request.to_owned_message())
            .await
    }

    pub(crate) fn legacy_delivery_slot(
        &self,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, ConnectError> {
        self.formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .write_slot()
            .map_err(|error| error.rpc_error())
    }

    pub(super) async fn execute_formation_entry<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ExecuteFormationEntryRequest>,
    ) -> ServiceResult<impl Encodable<ExecuteFormationEntryResponse> + Send + use<'a>> {
        let request = request.to_owned_message();
        if matches!(
            request.command.as_ref(),
            Some(
                WireCommand::SubmitMessage(_)
                    | WireCommand::CreateTask(_)
                    | WireCommand::WriteTask(_)
            )
        ) && let Some(transport) = ctx.extensions().get::<Arc<Self>>().cloned()
            && let Some(token) = ctx
                .header(FORMATION_PREPARATION_HEADER)
                .and_then(|value| value.to_str().ok())
                .filter(|token| looks_like_formation_proof(token))
        {
            let slot = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex")
                .start_delivery(token, Instant::now())
                .map_err(|error| match error {
                    EntryError::Rejected => self.formation_proof_rejection(),
                    other => other.rpc_error(),
                })?;
            if let Some(slot) = slot {
                let ctx = crate::hold_delivery_slot(ctx, Some(slot));
                return crate::run_delivery_write(async move {
                    transport.execute_entry(ctx, request).await
                })
                .await;
            }
        }
        self.execute_entry(ctx, request).await
    }

    async fn execute_entry(
        &self,
        ctx: RequestContext,
        request: ExecuteFormationEntryRequest,
    ) -> ServiceResult<ExecuteFormationEntryResponse> {
        let command = request.command;
        let (origin, digest) = request_credential(&ctx)?;
        let admission = ctx.extensions().get::<crate::AdmittedRequest>();
        if let Some(reader) = ctx.header(azami_protocol::FORMATION_REPORT_READER_HEADER) {
            let command = command.ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
            let reader = reader
                .to_str()
                .ok()
                .filter(|reader| looks_like_formation_proof(reader))
                .ok_or_else(|| EntryError::Rejected.rpc_error())?;
            let pending = self.wait_reader(reader, origin, &digest).await?;
            let result = match command {
                WireCommand::ReadTask(request) => WireResult::TaskReports(Box::new(
                    self.prepared_report_page(&pending, *request).await?,
                )),
                command @ (WireCommand::ReadOpenWait(_) | WireCommand::ReadWaitBatch(_)) => {
                    self.read_held_wait(reader, &digest, pending, &command)
                        .await?
                }
                _ => return Err(EntryError::InvalidScope.rpc_error()),
            };
            return Response::ok(ExecuteFormationEntryResponse {
                result: Some(result),
                ..Default::default()
            });
        }
        let token = ctx
            .header(FORMATION_PREPARATION_HEADER)
            .and_then(|value| value.to_str().ok())
            .filter(|token| looks_like_formation_proof(token))
            .ok_or_else(|| EntryError::Rejected.rpc_error())?;
        let operator_scope = {
            let preparations = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex");
            preparations
                .proofs
                .get(&token_digest(token))
                .and_then(|(stored, _)| {
                    let Proof::Operator(scope) = &stored.scope else {
                        return None;
                    };
                    Some((stored.expires_at, scope.clone()))
                })
        };
        if let Some((expires_at, pending)) = operator_scope {
            let Ok(RunPrincipal::Operator { operator_id }) = self.operator_for_context(&ctx).await
            else {
                return Err(self.formation_proof_rejection());
            };
            if Instant::now() >= expires_at
                || pending.operator != operator_id
                || pending.origin != origin
            {
                return Err(self.formation_proof_rejection());
            }
            let command = command.ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
            let result = if matches!(
                pending.request.route,
                Route::MemberRebind | Route::MemberRebindPreview
            ) {
                self.execute_operator_rebind(command, &pending, token)
                    .await?
            } else {
                let message = self
                    .execute_operator_message(command, &pending, token, admission)
                    .await?;
                WireResult::Message(Box::new(message))
            };
            return Response::ok(ExecuteFormationEntryResponse {
                result: Some(result),
                ..Default::default()
            });
        }
        let pending = self
            .formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .inspect(token, Instant::now())
            .filter(|pending| pending.origin == origin && pending.worker_digest == digest);
        let Some(pending) = pending else {
            return Err(self.reject_formation_proof(origin, &digest).await);
        };
        let extensions = ctx.extensions();
        let result = if RequestedEntry::spends_write_proof_on_refusal(pending.request.route) {
            self.execute_single_use_write(command, &pending, token, origin, &digest, extensions)
                .await?
        } else {
            let command = command.ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
            match pending.request.route {
                Route::TaskCreate | Route::TaskWrite => {
                    self.execute_prepared_write(
                        command, &pending, token, origin, &digest, extensions,
                    )
                    .await?
                }
                Route::MessageRead | Route::MessageSent | Route::MessageWrite => {
                    WireResult::Message(Box::new(
                        self.execute_prepared_message(command, &pending, token, admission)
                            .await?,
                    ))
                }
                _ => {
                    return self.execute_prepared_read(command, pending, token).await;
                }
            }
        };
        Ok(Response::new(ExecuteFormationEntryResponse {
            result: Some(result),
            ..Default::default()
        }))
    }
}

impl PreparedEntry {
    fn check_write(
        &self,
        team: &str,
        command: &str,
        target: Option<&str>,
        intent: Intent<'_>,
    ) -> Result<(), ConnectError> {
        if self.request.route != intent.route()
            || self.request.command_id.as_deref() != Some(command)
            || !matches!(self.placements.as_slice(), [placement] if placement.seat.run.0 == team)
            || !self.request.targets.iter().map(String::as_str).eq(target)
            || self.request.payload_digest != intent.payload_digest()
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        Ok(())
    }
}

use azami_protocol::azami::v1::{
    FormationEntryStatuses, ListAssignmentReportsRequest, ListAssignmentReportsResponse,
};
use azami_storage::MemberReadScope;

fn prepared_principal(pending: &PreparedEntry, placement: &MemberPlacement) -> RunPrincipal {
    RunPrincipal::Member {
        placement_event: None,
        run: placement.seat.run.clone(),
        member: placement.seat.member.clone(),
        role: placement.seat.role.clone(),
        binding: pending.binding.clone(),
    }
}

fn read_scope<'a>(
    pending: &'a PreparedEntry,
    placement: &'a MemberPlacement,
    live: &'a (dyn Fn() -> Result<(), LedgerError> + Sync),
) -> MemberReadScope<'a> {
    MemberReadScope {
        placement,
        binding: &pending.binding,
        credential: (&pending.origin, &pending.worker_digest),
        confirm_live: live,
        proof_access: None,
    }
}

impl WorkerTransport {
    pub(super) fn confirm_entry_live(&self, pending: &PreparedEntry) -> Result<(), LedgerError> {
        let revision = if pending.is_owned() {
            self.connections.owned_revision(&pending.binding)
        } else {
            if permits_observation_gap(pending.request.route) {
                return self.confirm_recoverable_observation(pending);
            }
            discovery_revision(&self.connections, &pending.binding)
        };
        if revision.is_some() && revision == pending.observation {
            Ok(())
        } else {
            Err(LedgerError::SeatBindingChanged)
        }
    }

    pub(super) fn confirm_recoverable_observation(
        &self,
        pending: &PreparedEntry,
    ) -> Result<(), LedgerError> {
        if pending.is_owned() {
            return self.confirm_entry_live(pending);
        }
        let route = pending.request.route;
        match self.entry_observation(route, &pending.binding) {
            // These routes pin the Ledger placement and conversation, so
            // refreshing the independent Worker projection need not replace the proof.
            Ok(_) if permits_observation_gap(route) => Ok(()),
            Ok(Some(observation)) if pending.observation.as_ref() == Some(&observation) => Ok(()),
            Ok(_) => Err(LedgerError::MemberObservationUnavailable),
            Err(_) => Err(LedgerError::SeatBindingChanged),
        }
    }

    pub(super) fn consume_entry_proof(
        &self,
        scope: &PreparedEntry,
        token: &str,
    ) -> Result<(), EntryError> {
        self.formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .consume(token, scope, Instant::now())
    }

    fn finish_prepared_attempt<T>(
        &self,
        pending: &PreparedEntry,
        token: &str,
        result: Result<T, ConnectError>,
    ) -> Result<T, ConnectError> {
        if result.is_err() {
            // A refusal may precede the authority callback, or follow a
            // callback that already spent the proof.
            let _ = self.consume_entry_proof(pending, token);
        }
        result
    }
}

impl PreparedEntry {
    pub(super) fn check_payload(&self, intent: Intent<'_>) -> Result<(), ConnectError> {
        if self.request.route != intent.route()
            || self.request.payload_digest != intent.payload_digest()
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        Ok(())
    }
}

fn prepared_observation_error(error: LedgerError) -> ConnectError {
    match error {
        LedgerError::MemberObservationUnavailable => {
            ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
        }
        _ => EntryError::Rejected.rpc_error(),
    }
}

fn unknown_command_outcome() -> ConnectError {
    ConnectError::failed_precondition("formation_outcome_unknown")
}

fn validate_recorded_intent(
    scope: &RequestedEntry,
    team: &str,
    record: RecordedMemberCommand,
) -> Result<WireResult, ConnectError> {
    let matches_target = |target: &str| {
        scope.targets.is_empty()
            || matches!(scope.targets.as_slice(), [selected] if selected == target)
    };
    match record {
        RecordedMemberCommand::TeamClose
            if scope.route == Route::TeamClose
                && scope.payload_digest == Intent::TeamClose.payload_digest() =>
        {
            return Ok(WireResult::ClosedTeam(Box::new(
                azami_protocol::azami::v1::EndRunResponse {
                    run_id: team.into(),
                    closure_notices_reported: Some(false),
                    ..Default::default()
                },
            )));
        }
        RecordedMemberCommand::Create { task, role_alias } if scope.route == Route::TaskCreate => {
            let [recipient] = scope.targets.as_slice() else {
                return Err(ConnectError::failed_precondition("ledger_command_conflict"));
            };
            let digest = Intent::TaskCreate {
                recipient,
                summary: &task.summary,
                editable_paths: &task.touching,
                acceptance: &task.acceptance,
            }
            .payload_digest();
            if scope.payload_digest == digest
                && (recipient == &task.member.0
                    || role_alias.as_ref().is_some_and(|role| &role.0 == recipient))
            {
                return Ok(WireResult::CreatedTask(Box::new(
                    azami_protocol::azami::v1::CreateAssignmentResponse {
                        assignment_id: task.id.0.clone(),
                        ..Default::default()
                    },
                )));
            }
        }
        RecordedMemberCommand::Report {
            task,
            kind,
            body_sha256,
            report_id,
        } if scope.route == Route::TaskWrite => {
            let kind = match kind {
                azami_formation::ReportKind::Progress => {
                    azami_protocol::azami::v1::ReportKind::Progress
                }
                azami_formation::ReportKind::Result => {
                    azami_protocol::azami::v1::ReportKind::Result
                }
            };
            let digest = azami_protocol::formation_entry::report_payload_digest(kind, body_sha256);
            if scope.payload_digest == digest && matches_target(&task.0) {
                return Ok(WireResult::WrittenTask(Box::new(
                    azami_protocol::azami::v1::SubmitReportResponse {
                        report_id: report_id.0.clone(),
                        ..Default::default()
                    },
                )));
            }
        }
        RecordedMemberCommand::Rebind {
            member,
            previous_placement,
            destination,
            binding_revision,
            short_reference,
            outcome,
        } if scope.route == Route::MemberRebind && matches_target(&member.0) => {
            let target = match short_reference {
                Some(reference) => reference,
                None => super::rebind::recorded_rebind_reference(
                    team,
                    &member,
                    &previous_placement,
                    &destination,
                    &binding_revision,
                )?,
            };
            let intent = Intent::MemberRebind {
                member: &member.0,
                target: &target,
            };
            if scope.payload_digest == intent.payload_digest() {
                return Ok(WireResult::MemberRebound(Box::new(
                    super::rebind::rebind_result(*outcome, &member)?,
                )));
            }
        }
        _ => {}
    }
    Err(ConnectError::failed_precondition(
        LedgerError::CommandConflict.code(),
    ))
}

fn member_selection_no_match() -> ConnectError {
    ConnectError::failed_precondition("member_selection_no_match")
}

fn preparation_storage_error(error: LedgerError) -> ConnectError {
    match error {
        LedgerError::TaskFullIdRequired => ConnectError::failed_precondition(error.code()),
        LedgerError::Read
        | LedgerError::InvalidEvent
        | LedgerError::UnsupportedSchemaVersion(_) => {
            tracing::warn!(
                reason = error.code(),
                "Formation preparation could not read the Ledger"
            );
            ConnectError::unavailable(azami_protocol::LEDGER_READER_UNAVAILABLE)
        }
        error => entry_storage_error(error),
    }
}

pub(super) fn entry_storage_error(error: LedgerError) -> ConnectError {
    match error {
        LedgerError::CommitUnknown => unknown_command_outcome(),
        LedgerError::SeatBindingChanged => super::member_binding_rejected(),
        LedgerError::WorkerCredentialRejected => {
            ConnectError::unauthenticated("Worker credential rejected")
        }
        LedgerError::CommandConflict => {
            ConnectError::failed_precondition(LedgerError::CommandConflict.code())
        }
        _ => super::registry_unavailable(),
    }
}
#[cfg(test)]
mod tests {
    mod owned_commit;

    use super::*;
    use secrecy::ExposeSecret;

    use azami_application::{InitialSeating, RunCommand, RunLifecycle, SeatingCommand};
    use azami_formation::{
        FormationDefinition, MemberId, RoleId, RunStart, SeatingActor, SeatingChange, Task, TaskId,
        TeamName,
    };
    use azami_storage::{MigrationMode, Storage};
    use std::sync::Arc;

    const NAMED_ORIGIN: &str = "https://named-team-filter.invalid";
    const NAMED_WORKER_TOKEN: &str = "fixture-worker";
    const NAMED_CREDENTIAL: [u8; 32] = [
        0x49, 0xe9, 0x07, 0x71, 0x9f, 0xa5, 0x3f, 0x1b, 0x00, 0xe4, 0x3d, 0x87, 0x21, 0x62, 0x0f,
        0x42, 0x97, 0x9c, 0x31, 0x11, 0x7e, 0xd4, 0x6d, 0xaa, 0x3f, 0xad, 0xf3, 0x20, 0xae, 0xf9,
        0x4b, 0x4e,
    ];

    async fn named_team_fixture_with_session(
        storage: &Arc<Storage>,
        include_review: bool,
        session: &str,
        namespace: &str,
        credential: [u8; 32],
    ) -> (RunLifecycle, SeatBinding, TeamName) {
        let lifecycle = RunLifecycle::new(Arc::clone(storage));
        let binding = SeatBinding {
            node_id: format!("{namespace}-filter"),
            pane_id: "current".into(),
            window_id: None,
            session_id: session.into(),
        };
        let other = SeatBinding {
            pane_id: "other".into(),
            session_id: "other".into(),
            ..binding.clone()
        };
        let origin = NAMED_ORIGIN;
        azami_storage::test_fixtures::seed_enrolled_worker(
            storage,
            &binding.node_id,
            origin,
            &credential,
        )
        .await
        .unwrap();
        let name = TeamName::parse(if namespace == "named-team" {
            "same-name"
        } else {
            namespace
        })
        .unwrap();
        let definition = FormationDefinition::from_toml(
            "version = 1\nid = 'same'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'review'\n[[roles]]\nid = 'worker'\n"
        ).unwrap();
        for (id, role, seats_lead) in [
            (format!("run:{namespace}-lead"), "lead", true),
            (format!("run:{namespace}-review"), "review", false),
        ] {
            if !seats_lead && !include_review {
                continue;
            }
            let operator = SeatingActor::Operator {
                operator_id: id.clone(),
            };
            let mut seats = vec![
                SeatingChange::Add {
                    role: RoleId(role.into()),
                    member: MemberId("actor".into()),
                    binding: binding.clone(),
                },
                SeatingChange::Add {
                    role: RoleId("worker".into()),
                    member: MemberId("assignee".into()),
                    binding: other.clone(),
                },
            ];
            if !seats_lead {
                seats.push(SeatingChange::Add {
                    role: RoleId("lead".into()),
                    member: MemberId("another".into()),
                    binding: SeatBinding {
                        pane_id: "third".into(),
                        session_id: "third".into(),
                        ..binding.clone()
                    },
                });
            }
            lifecycle
                .start_named_with_seating(
                    &SeatingCommand {
                        run: &RunId(id.clone()),
                        command_id: &id,
                        occurred_at: 1,
                        actor: &operator,
                    },
                    InitialSeating {
                        start: RunStart {
                            definition: definition.clone(),
                            definition_digest: "fixture".into(),
                            azami_version: "0.0.3".into(),
                            policy_version: "1".into(),
                            enrolled_create: None,
                        },
                        operator_id: id.clone(),
                        communication_tag: None,
                        source_run: None,
                        seats,
                    },
                    name.clone(),
                    None,
                    |_| true,
                )
                .await
                .unwrap();
        }
        (lifecycle, binding, name)
    }

    async fn named_team_fixture(
        storage: &Arc<Storage>,
        include_review: bool,
    ) -> (RunLifecycle, SeatBinding, TeamName) {
        named_team_fixture_with_session(
            storage,
            include_review,
            "current",
            "named-team",
            NAMED_CREDENTIAL,
        )
        .await
    }

    #[tokio::test]
    async fn sqlite_owned_tools_pin_the_assignee_and_order_result_withdrawal() {
        let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
            .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
            .unwrap();
        let url = format!(
            "sqlite://{}?mode=rwc",
            directory.path().join("owned.sqlite").display()
        );
        owned_tools_authority(&url).await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_owned_tools_pin_the_assignee_and_order_result_withdrawal() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        owned_tools_authority(&url).await;
    }

    async fn owned_tools_authority(url: &str) {
        use azami_protocol::azami::v1::{
            InboxEntryKind, ObservationSnapshot, ObservedPane, ObservedSession,
            OwnedLaunchObservation, OwnedLaunchProvider, ReadInboxRequest, ReportKind,
            ReportObservationsRequest, SubmitReportRequest, WorkerResources,
        };

        const TOKEN: &str = "fixture-owned-tools-worker";
        let credential = super::super::digest(TOKEN);
        const LAUNCH: &str = "0123456789abcdef0123456789abcdef";
        let storage = Arc::new(Storage::connect(url).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let (lifecycle, binding, _) = named_team_fixture_with_session(
            &storage,
            true,
            &format!("owned:codex:{LAUNCH}"),
            "owned-tools",
            credential,
        )
        .await;
        let team = RunId("run:owned-tools-review".into());
        let other_team = RunId("run:owned-tools-lead".into());
        let coordinator_binding = SeatBinding {
            pane_id: "third".into(),
            session_id: "third".into(),
            ..binding.clone()
        };
        let operator = SeatingActor::Operator {
            operator_id: "owned-tools-operator".into(),
        };
        let start = lifecycle
            .load_run(&team)
            .await
            .unwrap()
            .unwrap()
            .start_facts()
            .clone();
        lifecycle
            .start_named_with_seating(
                &SeatingCommand {
                    run: &RunId("run:owned-tools-ambiguous".into()),
                    command_id: "start-owned-tools-ambiguous",
                    occurred_at: 1,
                    actor: &operator,
                },
                InitialSeating {
                    start,
                    operator_id: "owned-tools-operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        SeatingChange::Add {
                            role: RoleId("lead".into()),
                            member: MemberId("another".into()),
                            binding: coordinator_binding.clone(),
                        },
                        SeatingChange::Add {
                            role: RoleId("review".into()),
                            member: MemberId("other-actor".into()),
                            binding: binding.clone(),
                        },
                    ],
                },
                TeamName::parse("owned-tools-ambiguous").unwrap(),
                None,
                |_| true,
            )
            .await
            .unwrap();
        for (run, suffix, member, coordinator, coordinator_binding) in [
            (
                &team,
                "owned-assigned",
                "actor",
                "another",
                SeatBinding {
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    ..binding.clone()
                },
            ),
            (
                &team,
                "owned-other-member",
                "assignee",
                "another",
                SeatBinding {
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    ..binding.clone()
                },
            ),
            (
                &other_team,
                "owned-other-team",
                "actor",
                "actor",
                binding.clone(),
            ),
        ] {
            lifecycle
                .create_task(
                    &RunCommand {
                        run,
                        command_id: suffix,
                        occurred_at: 2,
                    },
                    &RunPrincipal::Member {
                        placement_event: None,
                        run: run.clone(),
                        member: MemberId(coordinator.into()),
                        role: RoleId("lead".into()),
                        binding: coordinator_binding,
                    },
                    Task {
                        id: TaskId(format!("task:{suffix}")),
                        member: MemberId(member.into()),
                        summary: "Fixture".into(),
                        touching: vec![],
                        acceptance: vec!["Check the fixture".into()],
                    },
                )
                .await
                .unwrap();
        }
        let transport = WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(60),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes::default(),
        );
        let connect = |generation| {
            transport.connections.connect(
                &binding.node_id,
                generation,
                WorkerResources::default(),
                azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                    .iter()
                    .copied()
                    .chain([
                        azami_protocol::WORKER_OBSERVATIONS_CAPABILITY,
                        azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY,
                    ])
                    .map(str::to_owned)
                    .collect(),
            );
            transport
                .connections
                .subscribe(&binding.node_id, generation)
                .unwrap()
        };
        let subscription = connect("generation");
        let observations = |generation: &str, sequence, panes| ReportObservationsRequest {
            connection_generation: generation.into(),
            sequence,
            report: Some(
                ObservationSnapshot {
                    panes,
                    ..Default::default()
                }
                .into(),
            ),
            ..Default::default()
        };
        let owned_pane = || ObservedPane {
            pane_id: binding.pane_id.clone(),
            session: ObservedSession {
                session_id: binding.session_id.clone(),
                agent_runtime_id: Some("codex".into()),
                owned_launch: OwnedLaunchObservation {
                    launch_id: LAUNCH.into(),
                    provider: OwnedLaunchProvider::Codex.into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        transport
            .connections
            .report_observations(
                &binding.node_id,
                observations("generation", 1, vec![owned_pane()]),
            )
            .unwrap();
        let placements = storage
            .with_member_entry(
                MemberEntryQuery {
                    binding: &binding,
                    team: Some(&team),
                    team_name: None,
                    authorize: None,
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                (NAMED_ORIGIN, &credential),
                Ok,
            )
            .await
            .unwrap();
        let [place] = placements.as_slice() else {
            panic!("expected one Member")
        };
        let actor = FormationEntryActor {
            team_id: team.0.clone(),
            member_id: place.seat.member.0.clone(),
            placement_event_id: place.event_id.clone(),
            ..Default::default()
        };
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {TOKEN}").parse().unwrap(),
        );
        let mut extensions = axum::http::Extensions::new();
        extensions.insert(super::super::RequestOrigin(NAMED_ORIGIN.into()));
        let ctx = RequestContext::new(headers).with_extensions(extensions);
        let owned_request =
            |intent: Intent<'_>,
             target: Option<&str>,
             command: &str,
             actor: FormationEntryActor,
             generation: &str| PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: actor.team_id.clone(),
                pane_id: binding.pane_id.clone(),
                session_id: binding.session_id.clone(),
                command_id: command.into(),
                target_ids: target.into_iter().map(str::to_owned).collect(),
                payload_digest: intent.payload_digest().to_vec(),
                owned_actor: actor.into(),
                owned_generation: generation.into(),
                ..Default::default()
            };
        let prepare = async |intent: Intent<'_>,
                             target: Option<&str>,
                             command: &str,
                             actor: FormationEntryActor,
                             generation: &str| {
            let request = owned_request(intent, target, command, actor, generation);
            transport.prepare_formation_scope(&ctx, request).await
        };
        let extract = |prepared: Response<PrepareFormationEntryResponse>| {
            let proof = prepared.headers[FORMATION_PREPARATION_HEADER]
                .to_str()
                .unwrap()
                .to_owned();
            let pending = transport
                .formation_preparations
                .lock()
                .unwrap()
                .inspect(&proof, Instant::now())
                .unwrap();
            (pending, proof)
        };
        let list = Intent::TaskList {
            cursor: None,
            open_only: true,
        };
        assert!(
            prepare(
                list,
                None,
                "",
                FormationEntryActor {
                    placement_event_id: "stale".into(),
                    ..actor.clone()
                },
                "generation",
            )
            .await
            .is_err()
        );
        assert!(
            prepare(list, None, "", FormationEntryActor::default(), "generation")
                .await
                .is_err()
        );
        let (selection, _) = extract(
            prepare(
                list,
                None,
                "",
                FormationEntryActor {
                    team_id: actor.team_id.clone(),
                    member_id: actor.member_id.clone(),
                    ..Default::default()
                },
                "generation",
            )
            .await
            .unwrap(),
        );
        assert_eq!(selection.placements[0].event_id, actor.placement_event_id);
        let (pending, proof) = extract(
            prepare(list, None, "", actor.clone(), "generation")
                .await
                .unwrap(),
        );
        let response = transport
            .execute_prepared_read(
                WireCommand::ListTasks(Box::new(ReadInboxRequest {
                    run_id: team.0.clone(),
                    open_only: true,
                    ..Default::default()
                })),
                pending,
                &proof,
            )
            .await
            .unwrap();
        let Some(WireResult::TaskList(listed)) = response.body.result else {
            panic!("expected a Task list")
        };
        let [inbox] = listed.contexts.as_slice() else {
            panic!("expected one Team")
        };
        assert_eq!(inbox.entries.len(), 1);
        assert_eq!(
            inbox.entries[0].kind.as_known(),
            Some(InboxEntryKind::AssignmentIssued)
        );
        assert_eq!(inbox.entries[0].assignment_id, "task:owned-assigned");

        let report = |task| Intent::TaskWrite {
            task: Some(task),
            kind: ReportKind::Result,
            body: b"owned result",
        };
        let before = storage.read_run_events(&team).await.unwrap();
        let other_before = storage.read_run_events(&other_team).await.unwrap();
        for task in ["task:owned-other-member", "task:owned-other-team"] {
            assert!(
                prepare(
                    report(task),
                    Some(task),
                    "owned-denied",
                    actor.clone(),
                    "generation"
                )
                .await
                .is_err()
            );
        }
        assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
        assert_eq!(
            storage.read_run_events(&other_team).await.unwrap(),
            other_before
        );

        let task = "task:owned-assigned";

        let mut general = owned_request(list, None, "", actor.clone(), "generation");
        general.owned_actor = Default::default();
        general.owned_generation.clear();
        let rejection = transport
            .prepare_formation_scope(&ctx, general)
            .await
            .unwrap_err();
        assert_eq!(
            rejection.message.as_deref(),
            Some("formation_preparation_rejected")
        );
        let command = |command_id: &str| {
            WireCommand::WriteTask(Box::new(SubmitReportRequest {
                command_id: command_id.into(),
                assignment_id: task.into(),
                body: "owned result".into(),
                kind: ReportKind::Result.into(),
                ..Default::default()
            }))
        };
        let (pending, proof) = extract(
            prepare(
                report(task),
                Some(task),
                "owned-committed",
                actor.clone(),
                "generation",
            )
            .await
            .unwrap(),
        );
        let gate = transport.connections.authorization_gate(&binding.node_id);
        let mut observations_lifetime = transport
            .connections
            .recovery_observations(&binding.node_id, "generation")
            .unwrap();
        let (at_commit, release_commit) = storage.pause_owned_commit_completion();
        storage.lose_next_prepared_commit_acknowledgement();
        let extensions = axum::http::Extensions::new();
        let write = transport.execute_prepared_write(
            command("owned-committed"),
            &pending,
            &proof,
            NAMED_ORIGIN,
            &credential,
            &extensions,
        );
        let check_gate = async {
            at_commit.await.unwrap();
            assert!(
                gate.try_lock().is_err(),
                "withdrawal must wait for completion"
            );
            drop(subscription);
            assert!(
                transport
                    .connections
                    .renew(&binding.node_id, "generation")
                    .is_err()
            );
            assert!(
                observations_lifetime.has_changed().is_ok(),
                "the gate retains the generation"
            );
            release_commit.send(()).unwrap();
        };
        let (lost, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(write, check_gate)
        })
        .await
        .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(5), observations_lifetime.changed())
                .await
                .unwrap()
                .is_err()
        );
        let lost = lost.unwrap_err();
        assert_eq!(
            lost.message.as_deref(),
            Some(LedgerError::CommitUnknown.code())
        );
        let committed = storage.read_run_events(&team).await.unwrap();
        let [new] = &committed[before.len()..] else {
            panic!("exactly one Result event")
        };
        let body = storage
            .read_report_bodies(&team, &[new.sequence])
            .await
            .unwrap();
        assert_eq!(
            body.get(&new.sequence).map(String::as_str),
            Some("owned result")
        );

        let subscription = connect("replacement");
        transport
            .connections
            .report_observations(
                &binding.node_id,
                observations("replacement", 1, vec![owned_pane()]),
            )
            .unwrap();
        let (pending, proof) = extract(
            prepare(
                report(task),
                Some(task),
                "owned-withdrawn",
                actor.clone(),
                "replacement",
            )
            .await
            .unwrap(),
        );
        let gate = transport.connections.authorization_gate(&binding.node_id);
        let guard = gate.lock().await;
        let extensions = axum::http::Extensions::new();
        let write = transport.execute_prepared_write(
            command("owned-withdrawn"),
            &pending,
            &proof,
            NAMED_ORIGIN,
            &credential,
            &extensions,
        );
        let coordinator_pane = ObservedPane {
            pane_id: "third".into(),
            session: ObservedSession {
                session_id: "third".into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let withdraw = async {
            loop {
                if transport
                    .formation_preparations
                    .lock()
                    .unwrap()
                    .inspect(&proof, Instant::now())
                    .is_none()
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
            drop(subscription);
            assert!(
                transport
                    .connections
                    .renew(&binding.node_id, "replacement")
                    .is_err()
            );
            drop(guard);
        };
        let (attempt, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(write, withdraw)
        })
        .await
        .unwrap();
        assert!(attempt.is_err());
        assert_eq!(storage.read_run_events(&team).await.unwrap(), committed);
        for (command, written) in [("owned-committed", true), ("owned-withdrawn", false)] {
            let stored = storage
                .with_member_command_reconciliation(
                    MemberEntryQuery {
                        binding: &binding,
                        team: Some(&team),
                        team_name: None,
                        authorize: None,
                        allow_ended_coordinator: false,
                        infer_task: false,
                    },
                    (NAMED_ORIGIN, &credential),
                    command,
                    None,
                    Ok,
                )
                .await
                .unwrap();
            assert_eq!(stored.is_some(), written, "{command}");
        }
        assert!(
            prepare(
                report(task),
                Some(task),
                "owned-committed",
                actor.clone(),
                "replacement"
            )
            .await
            .is_err()
        );
        let _coordinator_subscription = connect("coordinator");
        transport
            .connections
            .report_observations(
                &binding.node_id,
                observations("coordinator", 1, vec![coordinator_pane]),
            )
            .unwrap();

        // Use the same authorized Task history operation as the Coordinator CLI.
        let request = ListAssignmentReportsRequest {
            run_id: team.0.clone(),
            assignment_id: task.into(),
            ..Default::default()
        };
        let intent = Intent::TaskRead {
            task: Some(task),
            after: 0,
            page_size: 0,
            latest: false,
        };
        let coordinator = transport
            .prepare_formation_scope(
                &ctx,
                PrepareFormationEntryRequest {
                    version: 1,
                    route: i32::from(intent.route() as u8).into(),
                    team_id: team.0.clone(),
                    pane_id: "third".into(),
                    session_id: "third".into(),
                    target_ids: vec![task.into()],
                    payload_digest: intent.payload_digest().to_vec(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let (pending, proof) = extract(coordinator);
        let page = transport
            .execute_prepared_read(WireCommand::ReadTask(Box::new(request)), pending, &proof)
            .await
            .unwrap();
        let Some(WireResult::TaskReports(page)) = page.body.result else {
            panic!("expected the Coordinator's Report history");
        };
        let [recorded] = page.reports.as_slice() else {
            panic!("expected only the original Result")
        };
        assert_eq!(recorded.report_id, "report:owned-committed");
        assert_eq!(recorded.kind.as_known(), Some(ReportKind::Result));
        assert_eq!(recorded.body.as_deref(), Some("owned result"));
        assert_eq!(storage.read_run_events(&team).await.unwrap(), committed);

        let _new_subscription = connect("reassignment");
        transport
            .connections
            .report_observations(
                &binding.node_id,
                observations("reassignment", 1, vec![owned_pane()]),
            )
            .unwrap();
        let command_id = "owned-reassigned-write";
        let (pending, proof) = extract(
            prepare(
                report(task),
                Some(task),
                command_id,
                actor.clone(),
                "reassignment",
            )
            .await
            .unwrap(),
        );
        let successor = MemberId("successor".into());
        let transfer = [SeatingChange::Transfer {
            role: RoleId("review".into()),
            outgoing: MemberId(actor.member_id),
            successor: successor.clone(),
            binding: SeatBinding {
                pane_id: "successor".into(),
                session_id: "successor".into(),
                ..binding.clone()
            },
            tasks: vec![TaskId(task.into())],
        }];
        let projection = lifecycle.load_run(&team).await.unwrap().unwrap();
        lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run: &team,
                    command_id: "owned-transfer",
                    occurred_at: 4,
                    actor: &SeatingActor::Member {
                        member: MemberId("another".into()),
                        role: RoleId("lead".into()),
                        session_id: "third".into(),
                    },
                },
                &projection.seating_revision(&transfer),
                &transfer,
                |_| true,
            )
            .await
            .unwrap();
        let projected = lifecycle.load_run(&team).await.unwrap().unwrap();
        assert_eq!(
            projected.task(&TaskId(task.into())).unwrap().task().member,
            successor
        );
        let after_transfer = storage.read_run_events(&team).await.unwrap();
        assert!(
            transport
                .execute_prepared_write(
                    command(command_id),
                    &pending,
                    &proof,
                    NAMED_ORIGIN,
                    &credential,
                    &axum::http::Extensions::new(),
                )
                .await
                .is_err()
        );
        assert_eq!(
            storage.read_run_events(&team).await.unwrap(),
            after_transfer
        );
    }

    #[tokio::test]
    async fn named_task_create_excludes_a_seat_without_create_authority() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let (_lifecycle, binding, name) = named_team_fixture(&storage, true).await;
        let origin = NAMED_ORIGIN;
        let credential = NAMED_CREDENTIAL;
        let requested = RequestedEntry {
            route: Route::TaskCreate,
            targets: vec!["assignee".into()],
            ..scope().request
        };
        let authorize = |run: &azami_formation::Run, member: &MemberId, role: &RoleId| {
            requested.permits_named_team(run, member, role, &binding)
        };
        let query = MemberEntryQuery {
            binding: &binding,
            team: None,
            team_name: Some(&name),
            authorize: None,
            allow_ended_coordinator: false,
            infer_task: false,
        };
        let all = storage
            .with_member_entry(query, (origin, &credential), Ok)
            .await
            .unwrap();
        assert_eq!(all.len(), 2);
        let eligible = storage
            .with_member_entry(
                MemberEntryQuery {
                    authorize: Some(MemberEntryAuthorization::Require(&authorize)),
                    ..query
                },
                (origin, &credential),
                Ok,
            )
            .await
            .unwrap();
        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0].seat.run.0, "run:named-team-lead");
    }

    #[tokio::test]
    async fn sqlite_named_task_inference_counts_only_seats_with_open_tasks() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let storage = Storage::connect(sqlite_fixture.url()).await.unwrap();
        verify_named_task_inference(storage).await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_named_task_inference_counts_only_seats_with_open_tasks() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        verify_named_task_inference(Storage::connect(&url).await.unwrap()).await;
    }

    async fn verify_named_task_inference(storage: Storage) {
        let storage = Arc::new(storage);
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let (lifecycle, binding, name) = named_team_fixture(&storage, true).await;
        let lead = RunId("run:named-team-lead".into());
        let review = RunId("run:named-team-review".into());
        let actor = MemberId("actor".into());
        let create = async |run: &RunId, suffix: &str, member: &MemberId| {
            let (coordinator, coordinator_binding) = if run == &lead {
                (actor.clone(), binding.clone())
            } else {
                (
                    MemberId("another".into()),
                    SeatBinding {
                        window_id: None,
                        pane_id: "third".into(),
                        session_id: "third".into(),
                        ..binding.clone()
                    },
                )
            };
            lifecycle
                .create_task(
                    &RunCommand {
                        run,
                        command_id: suffix,
                        occurred_at: 2,
                    },
                    &RunPrincipal::Member {
                        placement_event: None,
                        run: run.clone(),
                        member: coordinator,
                        role: RoleId("lead".into()),
                        binding: coordinator_binding,
                    },
                    Task {
                        id: TaskId(format!("task:{suffix}")),
                        member: member.clone(),
                        summary: "Fixture".into(),
                        touching: vec![],
                        acceptance: vec!["Check the fixture".into()],
                    },
                )
                .await
                .unwrap();
        };
        let select = async |route| {
            let request = RequestedEntry {
                route,
                team: None,
                targets: vec![],
                ..scope().request
            };
            let query = MemberEntryQuery {
                binding: &binding,
                team: None,
                team_name: Some(&name),
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: request.infers_task(),
            };
            storage
                .with_member_entry(
                    query,
                    (NAMED_ORIGIN, &NAMED_CREDENTIAL),
                    |mut placements| {
                        assert_eq!(placements.len(), 2);
                        Ok(select_named_team(
                            &name,
                            &mut placements,
                            route == Route::TaskWrite && query.infer_task,
                        )
                        .map(|team| (team, placements)))
                    },
                )
                .await
                .unwrap()
        };
        let routes = [Route::TaskWrite];
        create(
            &review,
            "named-for-someone-else",
            &MemberId("assignee".into()),
        )
        .await;
        for route in routes {
            assert_eq!(
                select(route).await.unwrap_err().message.as_deref(),
                Some("task_selection_no_match")
            );
        }

        create(&lead, "named-lead-first", &actor).await;
        assert_eq!(
            select(Route::TaskRead)
                .await
                .unwrap_err()
                .message
                .as_deref(),
            Some("team_name_ambiguous")
        );
        for route in routes {
            let (team, placements) = select(route).await.unwrap();
            assert_eq!(team, lead.0);
            assert_eq!(placements.len(), 1);
            assert_eq!(
                placements[0].inferred_task,
                Some(MemberTaskSelection::One(TaskId(
                    "task:named-lead-first".into()
                )))
            );
        }

        create(&lead, "named-lead-second", &actor).await;
        for route in routes {
            let (team, placements) = select(route).await.unwrap();
            assert_eq!(team, lead.0);
            assert_eq!(
                placements[0].inferred_task,
                Some(MemberTaskSelection::Ambiguous(vec![
                    TaskId("task:named-lead-first".into()),
                    TaskId("task:named-lead-second".into()),
                ]))
            );
        }

        create(&review, "named-review-first", &actor).await;
        for route in routes {
            let error = select(route).await.unwrap_err();
            assert_eq!(error.message.as_deref(), Some("team_name_ambiguous"));
            let detail = connectrpc::ErrorDetail::from_message(
                "azami.v1.TeamNameCandidates",
                &azami_protocol::azami::v1::TeamNameCandidates {
                    team_ids: vec![lead.0.clone(), review.0.clone()],
                    ..Default::default()
                },
            );
            assert_eq!(error.details.len(), 1);
            assert_eq!(error.details[0].value, detail.value);
        }
    }

    #[tokio::test]
    async fn announcements_keep_seats_without_confirmed_replacement_sessions() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        use azami_protocol::azami::v1::{
            ObservationSnapshot, ObservedPane, ObservedSession, ReportObservationsRequest,
            WorkerResources,
        };
        use azami_storage::messages::{AnnouncementAudience, AnnouncementScope, MessageError};
        use sha2::{Digest as _, Sha256};

        const TEAM: &str = "run:named-team-lead";
        const BODY: &[u8] = b"Announcement fixture";
        let storage = Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let (_, binding, _) = named_team_fixture(&storage, false).await;
        let transport = WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(60),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        );
        transport.connections.connect(
            &binding.node_id,
            "generation",
            WorkerResources::default(),
            vec![azami_protocol::WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        for (sequence, (case, present, session, eligible)) in [
            ("no session", true, None, true),
            ("continuity only", true, Some(true), true),
            ("no pane", false, None, true),
            ("confirmed replacement", true, Some(false), false),
        ]
        .into_iter()
        .enumerate()
        {
            let panes = present
                .then(|| ObservedPane {
                    pane_id: binding.pane_id.clone(),
                    session: session
                        .map(|continuity_only| ObservedSession {
                            session_id: "replacement".into(),
                            continuity_only,
                            ..Default::default()
                        })
                        .into(),
                    ..Default::default()
                })
                .into_iter()
                .collect();
            transport
                .connections
                .report_observations(
                    &binding.node_id,
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
                        sequence: sequence as u64 + 1,
                        report: Some(
                            ObservationSnapshot {
                                panes,
                                ..Default::default()
                            }
                            .into(),
                        ),
                        ..Default::default()
                    },
                )
                .unwrap();
            let prepared = storage
                .prepare_operator_announcement(
                    TEAM,
                    None,
                    Sha256::digest(BODY).into(),
                    AnnouncementAudience {
                        response_limit: usize::MAX,
                        seat_absent: &|seat| transport.announcement_seat_absent(seat),
                    },
                    Ok::<_, MessageError>,
                )
                .await;
            if eligible {
                let id = prepared
                    .unwrap_or_else(|error| panic!("{case}: {error}"))
                    .unwrap();
                let receipt = storage
                    .submit_announcement(AnnouncementScope::Operator(TEAM), &id, BODY, || Ok(()))
                    .await
                    .unwrap();
                assert_eq!(receipt.recipients[0].endpoint.team.0, TEAM, "{case}");
                assert!(receipt.skipped_unseated_teams.is_empty(), "{case}");
            } else {
                assert_eq!(
                    prepared,
                    Err(MessageError::EmptyAudience(vec![TEAM.into()])),
                    "{case}"
                );
            }
        }
    }

    #[tokio::test]
    async fn sqlite_prepared_views_recheck_seat_set_and_remote_revocation() {
        let directory = tempfile::tempdir().unwrap();
        let url = format!(
            "sqlite://{}?mode=rwc",
            directory.path().join("ledger").display()
        );
        prepared_view_changes(&url).await;
    }

    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
    async fn postgres_prepared_views_recheck_seat_set_and_remote_revocation() {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        prepared_view_changes(&url).await;
    }

    async fn prepared_view_changes(url: &str) {
        use azami_protocol::{
            WORKER_OBSERVATIONS_CAPABILITY,
            azami::v1::{
                ObservationSnapshot, ObservedPane, ObservedSession, ReadInboxRequest,
                ReadRunStatusRequest, ReportObservationsRequest, WorkerResources,
            },
        };

        let storage = Arc::new(Storage::connect(url).await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let (lifecycle, binding, name) = named_team_fixture(&storage, false).await;
        let transport = Arc::new(WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(60),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        ));
        transport.connections.connect(
            &binding.node_id,
            "generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        transport
            .connections
            .report_observations(
                &binding.node_id,
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: binding.pane_id.clone(),
                                session: ObservedSession {
                                    session_id: binding.session_id.clone(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        }
                        .into(),
                    ),
                    ..Default::default()
                },
            )
            .unwrap();
        let list = Intent::TaskList {
            cursor: None,
            open_only: true,
        };
        let prepare = async |intent: Intent<'_>, team: Option<&RunId>| {
            let placements = storage
                .with_member_entry_authority(
                    MemberEntryQuery {
                        binding: &binding,
                        team_name: None,
                        authorize: None,
                        team,
                        allow_ended_coordinator: false,
                        infer_task: false,
                    },
                    (NAMED_ORIGIN, &NAMED_CREDENTIAL),
                    placement_access(intent.route()),
                    false,
                    |_, _| true,
                    |placements, _, _| Ok(placements),
                )
                .await
                .unwrap();
            let pending = PreparedEntry {
                request: RequestedEntry {
                    route: intent.route(),
                    team: team.map(|team| team.0.clone()),
                    targets: match intent.targets() {
                        azami_protocol::formation_entry::Targets::Task(Some(task)) => {
                            vec![task.to_owned()]
                        }
                        _ => vec![],
                    },
                    command_id: RequestedEntry::spends_write_proof_on_refusal(intent.route())
                        .then(|| "completion-command".into()),
                    payload_digest: intent.payload_digest(),
                    reconcile_only: false,
                    announcement: false,
                    cli_owned: false,
                },
                origin: NAMED_ORIGIN.into(),
                worker_digest: NAMED_CREDENTIAL,
                observation: discovery_revision(&transport.connections, &binding),
                binding: binding.clone(),
                placements,
            };
            let proof = transport
                .formation_preparations
                .lock()
                .unwrap()
                .issue(pending.clone(), Instant::now(), Duration::from_secs(30))
                .unwrap();
            (pending, proof)
        };
        let lead = RunId("run:named-team-lead".into());
        let (implicit, implicit_proof) = prepare(list, None).await;
        assert_eq!(implicit.placements.len(), 1);
        let (scoped, scoped_proof) = prepare(list, Some(&lead)).await;
        let second = RunId("run:another-team".into());
        let start = lifecycle
            .load_run(&lead)
            .await
            .unwrap()
            .unwrap()
            .start_facts()
            .clone();
        lifecycle
            .start_named_with_seating(
                &SeatingCommand {
                    run: &second,
                    command_id: &second.0,
                    occurred_at: 2,
                    actor: &SeatingActor::Operator {
                        operator_id: second.0.clone(),
                    },
                },
                InitialSeating {
                    start,
                    operator_id: second.0.clone(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: RoleId("lead".into()),
                        member: MemberId("actor".into()),
                        binding: binding.clone(),
                    }],
                },
                name.clone(),
                None,
                |_| true,
            )
            .await
            .unwrap();
        let list_command = |team: String| {
            WireCommand::from(ReadInboxRequest {
                run_id: team,
                open_only: true,
                ..Default::default()
            })
        };
        let denied = transport
            .execute_prepared_read(
                list_command(String::new()),
                implicit,
                implicit_proof.expose_secret(),
            )
            .await
            .expect_err("the new Team changed the complete placement set");
        assert_eq!(
            denied.message.as_deref(),
            Some("formation_preparation_rejected")
        );
        let scoped = transport
            .execute_prepared_read(
                list_command(lead.0.clone()),
                scoped,
                scoped_proof.expose_secret(),
            )
            .await
            .unwrap();
        let Some(WireResult::TaskList(inboxes)) = scoped.body.result else {
            panic!("expected the selected Team's inbox");
        };
        assert_eq!(inboxes.contexts.len(), 1);

        let (pending, proof) = prepare(list, Some(&lead)).await;
        let invalid = transport
            .execute_prepared_read(
                WireCommand::from(ReadInboxRequest {
                    run_id: lead.0.clone(),
                    open_only: true,
                    after_sequence: 1,
                    ..Default::default()
                }),
                pending.clone(),
                proof.expose_secret(),
            )
            .await
            .expect_err("an obsolete cursor must be rejected");
        assert_eq!(invalid.message.as_deref(), Some("invalid_task_list_cursor"));
        let reused = transport
            .execute_prepared_read(list_command(lead.0.clone()), pending, proof.expose_secret())
            .await
            .expect_err("the failed read must spend the proof");
        assert_eq!(
            reused.message.as_deref(),
            Some("formation_preparation_rejected")
        );

        let (pending_list, list_proof) = prepare(list, Some(&lead)).await;
        let (pending_show, show_proof) = prepare(Intent::TeamShow, Some(&lead)).await;
        let task = TaskId("task:single-use-cancel".into());
        lifecycle
            .create_task(
                &RunCommand {
                    run: &lead,
                    command_id: "single-use-cancel",
                    occurred_at: 3,
                },
                &RunPrincipal::Member {
                    placement_event: None,
                    run: lead.clone(),
                    member: MemberId("actor".into()),
                    role: RoleId("lead".into()),
                    binding: binding.clone(),
                },
                Task {
                    id: task.clone(),
                    member: MemberId("assignee".into()),
                    summary: "Fixture".into(),
                    touching: vec![],
                    acceptance: vec!["Check the fixture".into()],
                },
            )
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Arc::clone(&transport).router(true);
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let request = |method| {
            http.post(format!("http://{address}/azami.v1.WorkerService/{method}"))
                .header(header::HOST, NAMED_ORIGIN.strip_prefix("https://").unwrap())
                .header(header::CONTENT_TYPE, "application/proto")
                .header("connect-protocol-version", "1")
                .bearer_auth(NAMED_WORKER_TOKEN)
        };
        let missing = "task:absent";
        for (intent, target, command, expected) in [
            (
                Intent::TaskClose { task: missing },
                Some(missing),
                WireCommand::from(azami_protocol::azami::v1::CloseAssignmentRequest {
                    run_id: lead.0.clone(),
                    assignment_id: missing.into(),
                    command_id: "completion-command".into(),
                    ..Default::default()
                }),
                Some("assignment_not_found"),
            ),
            (
                Intent::TaskCancel {
                    task: &task.0,
                    reason: "original",
                },
                Some(&task.0),
                WireCommand::from(azami_protocol::azami::v1::CancelAssignmentRequest {
                    run_id: lead.0.clone(),
                    assignment_id: task.0.clone(),
                    command_id: "completion-command".into(),
                    reason: "changed".into(),
                    ..Default::default()
                }),
                Some("formation_preparation_rejected"),
            ),
            (
                Intent::TeamRename {
                    name: name.as_str(),
                },
                None,
                WireCommand::from(azami_protocol::azami::v1::RenameTeamRequest {
                    team_id: lead.0.clone(),
                    command_id: "completion-command".into(),
                    name: name.as_str().into(),
                    ..Default::default()
                }),
                Some("invalid_arguments"),
            ),
            (
                Intent::MemberSeating(b"[1,[],[],[]]"),
                None,
                WireCommand::from(azami_protocol::azami::v1::ApplySeatingPlanRequest {
                    run_id: lead.0.clone(),
                    command_id: "completion-command".into(),
                    seating_intent: Some(br#"[1,[],["other-member"],[]]"#.to_vec()),
                    ..Default::default()
                }),
                Some("formation_preparation_rejected"),
            ),
            (
                Intent::TeamClose,
                None,
                WireCommand::from(azami_protocol::azami::v1::EndRunRequest {
                    run_id: "run:unselected".into(),
                    command_id: "completion-command".into(),
                    ..Default::default()
                }),
                Some("formation_preparation_rejected"),
            ),
            (
                Intent::TaskCancel {
                    task: &task.0,
                    reason: "original",
                },
                Some(&task.0),
                WireCommand::from(azami_protocol::azami::v1::CancelAssignmentRequest {
                    run_id: lead.0.clone(),
                    assignment_id: task.0.clone(),
                    command_id: "completion-command".into(),
                    reason: "original".into(),
                    ..Default::default()
                }),
                None,
            ),
        ] {
            let prepared = request("PrepareFormationEntry")
                .body(
                    connectrpc::codec::encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        team_id: lead.0.clone(),
                        pane_id: binding.pane_id.clone(),
                        session_id: binding.session_id.clone(),
                        target_ids: target.map(str::to_owned).into_iter().collect(),
                        command_id: "completion-command".into(),
                        payload_digest: intent.payload_digest().to_vec(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let proof = prepared.headers()[FORMATION_PREPARATION_HEADER].clone();
            let body = connectrpc::codec::encode_proto(&ExecuteFormationEntryRequest {
                command: Some(command),
                ..Default::default()
            })
            .unwrap();
            let execute = || {
                request("ExecuteFormationEntry")
                    .header(FORMATION_PREPARATION_HEADER, proof.clone())
                    .body(body.clone())
                    .send()
            };
            let first = execute().await.unwrap();
            if let Some(expected) = expected {
                assert!(!first.status().is_success());
                let error: serde_json::Value =
                    serde_json::from_slice(&first.bytes().await.unwrap()).unwrap();
                assert_eq!(error["message"], expected);
            } else {
                assert!(first.status().is_success());
                let response: ExecuteFormationEntryResponse =
                    connectrpc::codec::decode_proto(&first.bytes().await.unwrap()).unwrap();
                assert!(matches!(response.result, Some(WireResult::CanceledTask(_))));
            }
            let replay = execute().await.unwrap();
            assert_eq!(replay.status(), axum::http::StatusCode::FORBIDDEN);
            let error: serde_json::Value =
                serde_json::from_slice(&replay.bytes().await.unwrap()).unwrap();
            assert_eq!(error["message"], "formation_preparation_rejected");
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        let before = storage.read_run_events(&lead).await.unwrap();
        assert_eq!(
            before
                .iter()
                .filter(|record| {
                    record.entry.command_id.as_deref() == Some("completion-command")
                        && matches!(
                            record.entry.event.transition,
                            azami_formation::RunTransition::CancelTask { .. }
                        )
                })
                .count(),
            1
        );
        let other = WorkerTransport::new(
            Arc::new(Storage::connect(url).await.unwrap()),
            Duration::from_secs(60),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        );
        let operator = [119; 32];
        azami_storage::test_fixtures::seed_enrolled_client(
            &storage,
            "revoking-client",
            NAMED_ORIGIN,
            &operator,
        )
        .await
        .unwrap();
        assert!(
            other
                .revoke_registered_worker(&binding.node_id, NAMED_ORIGIN, &operator)
                .await
                .unwrap()
        );
        assert_eq!(storage.read_run_events(&lead).await.unwrap(), before);
        assert_eq!(
            discovery_revision(&transport.connections, &binding),
            pending_list.observation.clone()
        );
        for (command, pending, proof) in [
            (list_command(lead.0.clone()), pending_list, list_proof),
            (
                WireCommand::from(ReadRunStatusRequest {
                    run_id: lead.0.clone(),
                    ..Default::default()
                }),
                pending_show,
                show_proof,
            ),
        ] {
            let denied = transport
                .execute_prepared_read(command, pending, proof.expose_secret())
                .await
                .expect_err("a revocation on another Server must reject the proof");
            assert_eq!(
                denied.message.as_deref(),
                Some("formation_preparation_rejected")
            );
        }
    }

    fn scope() -> PreparedEntry {
        PreparedEntry {
            request: RequestedEntry {
                route: Route::TaskCreate,
                team: Some("team".into()),
                targets: vec!["recipient".into()],
                command_id: Some("command".into()),
                payload_digest: [0; 32],
                reconcile_only: false,
                announcement: false,
                cli_owned: false,
            },
            origin: "https://fixture.invalid".into(),
            worker_digest: [1; 32],
            binding: SeatBinding {
                window_id: None,
                node_id: "node".into(),
                pane_id: "pane".into(),
                session_id: "fixture-session".into(),
            },
            observation: Some(("generation".into(), "revision".into())),
            placements: vec![],
        }
    }

    #[tokio::test]
    async fn exhausted_report_hold_slots_still_read_a_snapshot() {
        let sqlite_fixture = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        let transport = WorkerTransport::new(
            Arc::new(Storage::connect(sqlite_fixture.url()).await.unwrap()),
            Duration::from_secs(60),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        );
        let slots = &transport.connections.report_wait_slots;
        let _all = slots
            .acquire_many(u32::try_from(slots.available_permits()).unwrap())
            .await
            .unwrap();
        let (result, held) = transport
            .hold_report_read(
                "unused",
                &[0; 32],
                scope(),
                5_000,
                |_| true,
                |_| async { Ok(("snapshot", true)) },
            )
            .await
            .unwrap();
        assert_eq!(result, "snapshot");
        assert!(!held);
    }

    #[test]
    fn proof_is_issuer_local_and_used_only_once_for_current_scope() {
        let now = Instant::now();
        let mut issuer = FormationPreparations::default();
        let mut other = FormationPreparations::default();
        let mut scope = scope();
        scope.request.route = Route::TaskCancel;
        let token = issuer
            .issue(scope.clone(), now, Duration::from_secs(30))
            .unwrap();
        let mut changed = scope.clone();
        changed.observation.as_mut().unwrap().0 = "new-generation".into();
        assert!(
            issuer
                .consume(token.expose_secret(), &changed, now)
                .is_err()
        );
        changed = scope.clone();
        changed.origin = "https://different.invalid".into();
        assert!(
            issuer
                .consume(token.expose_secret(), &changed, now)
                .is_err()
        );
        changed = scope.clone();
        changed.request.targets = vec!["different-recipient".into()];
        assert!(
            issuer
                .consume(token.expose_secret(), &changed, now)
                .is_err()
        );
        assert!(other.consume(token.expose_secret(), &scope, now).is_err());
        assert!(issuer.consume(token.expose_secret(), &scope, now).is_ok());
        assert!(issuer.consume(token.expose_secret(), &scope, now).is_err());
    }

    #[test]
    fn correspondence_proof_survives_renewed_observation_for_the_same_binding() {
        let now = Instant::now();
        let mut issuer = FormationPreparations::default();
        let original = scope();
        let proof = issuer
            .issue(original.clone(), now, Duration::from_secs(30))
            .unwrap();
        let renewed = PreparedEntry {
            observation: Some(("new-generation".into(), "new-revision".into())),
            ..original
        };
        for binding in [
            SeatBinding {
                window_id: None,
                pane_id: "other-pane".into(),
                ..renewed.binding.clone()
            },
            SeatBinding {
                window_id: None,
                session_id: "other-session".into(),
                ..renewed.binding.clone()
            },
        ] {
            let other = PreparedEntry {
                binding,
                ..renewed.clone()
            };
            assert!(issuer.consume(proof.expose_secret(), &other, now).is_err());
        }
        assert!(issuer.consume(proof.expose_secret(), &renewed, now).is_ok());
        assert!(
            issuer
                .consume(proof.expose_secret(), &renewed, now)
                .is_err()
        );
    }

    #[test]
    fn proof_expires_at_the_smaller_lifetime() {
        let now = Instant::now();
        let mut issuer = FormationPreparations::default();
        for (configured, effective) in [(2, 2), (40, 30)] {
            let duration = Duration::from_secs(effective);
            let scope = scope();
            let token = issuer
                .issue(scope.clone(), now, Duration::from_secs(configured))
                .unwrap();
            assert!(
                issuer
                    .inspect(
                        token.expose_secret(),
                        now + duration - Duration::from_millis(1)
                    )
                    .is_some()
            );
            assert!(
                issuer
                    .consume(token.expose_secret(), &scope, now + duration)
                    .is_err()
            );
        }
    }
    #[test]
    fn configured_capacity_is_recovered_after_consumption_or_expiry() {
        let now = Instant::now();
        let lifetime = Duration::from_secs(2);
        let scope = scope();
        let mut issuer = FormationPreparations::new(1);
        let token = issuer.issue(scope.clone(), now, lifetime).unwrap();
        assert!(matches!(
            issuer.issue(scope.clone(), now, lifetime),
            Err(EntryError::Unavailable)
        ));
        let running = issuer
            .start_delivery(token.expose_secret(), now)
            .unwrap()
            .unwrap();
        assert!(issuer.start_delivery(token.expose_secret(), now).is_err());
        issuer.consume(token.expose_secret(), &scope, now).unwrap();
        let next = issuer.issue(scope.clone(), now, lifetime).unwrap();
        assert!(matches!(
            issuer.start_delivery(next.expose_secret(), now),
            Err(EntryError::Unavailable)
        ));
        let mut read = scope.clone();
        read.request.route = Route::TaskRead;
        assert!(issuer.issue(read, now, lifetime).is_ok());
        drop(running);
        assert!(
            issuer
                .start_delivery(next.expose_secret(), now)
                .unwrap()
                .is_some()
        );
        assert!(
            issuer
                .issue(scope.clone(), now + lifetime, lifetime)
                .is_ok()
        );
        issuer.open_reader(scope.clone(), now, lifetime).unwrap();
        assert!(matches!(
            issuer.open_reader(scope.clone(), now, lifetime),
            Err(EntryError::Unavailable)
        ));
        assert!(issuer.open_reader(scope, now + lifetime, lifetime).is_ok());
    }
}
