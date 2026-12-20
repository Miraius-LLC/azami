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
}

impl RequestedEntry {
    fn spends_write_proof_on_refusal(route: Route) -> bool {
        matches!(
            route,
            Route::TaskClose
                | Route::TaskCancel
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
        use azami_formation::{MemberId, TaskId};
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
                permits(RunIntent::CreateTask {
                    assignee: &MemberId(recipient.clone()),
                })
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
            Route::MemberRebind | Route::MemberRebindPreview => permits(RunIntent::Seat),
            Route::TaskList
            | Route::MemberShow
            | Route::TeamShow
            | Route::TeamList
            | Route::MemberList
            | Route::PaneList
            | Route::MessageRead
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
            Route::TaskCreate | Route::TaskWrite | Route::MemberRebind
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
        })
    }
}

fn valid_id(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct PreparedEntry {
    pub(super) request: RequestedEntry,
    pub(super) origin: String,
    pub(super) worker_digest: [u8; 32],
    pub(super) binding: SeatBinding,
    pub(super) observation: (String, String),
    pub(super) placements: Vec<MemberPlacement>,
}

impl PreparedEntry {
    fn is_owned(&self) -> bool {
        !ExternalSession::classify(&self.binding.session_id).is_native()
    }

    fn same_scope(&self, current: &Self) -> bool {
        self.request == current.request
            && self.origin == current.origin
            && self.worker_digest == current.worker_digest
            && self.binding == current.binding
            && self.observation == current.observation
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
    issuer: Option<HeaderValue>,
    proofs: HashMap<[u8; 32], PendingEntry<Proof>>,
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
        self.proofs.retain(|_, pending| now < pending.expires_at);
        if self.proofs.len() >= self.capacity {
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
        entry.insert(PendingEntry { scope, expires_at });
        Ok(SecretString::from(token))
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
        let pending = self.proofs.get(&token_digest(token))?;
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
        let prepared = entry.get();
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
        | Route::MessageRead
        | Route::MemberList
        | Route::PaneList
        | Route::MemberRebindPreview
        | Route::TaskWaitOpen => MemberEntryAccess::ReadSnapshot,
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

impl WorkerTransport {
    pub(super) fn formation_observation(
        &self,
        binding: &SeatBinding,
    ) -> Result<Option<(String, String)>, ConnectError> {
        use crate::observations::PaneView;

        if self.connections.stock_codex_retired()
            && azami_storage::is_stock_codex_session(&binding.session_id)
        {
            return Err(super::stock_codex_rejected());
        }
        self.connections
            .with_active_projection(&binding.node_id, |generation, projection| match projection
                .pane(&binding.pane_id)
            {
                PaneView::Current(pane) => {
                    let Some(session) = &pane.observation.session else {
                        return Ok(None);
                    };
                    if self.connections.stock_codex_retired() && session.is_stock_codex() {
                        return Err(super::stock_codex_rejected());
                    }
                    if session.session_id != binding.session_id {
                        return Err(super::member_binding_rejected());
                    }
                    Ok(Some((generation.to_owned(), pane.revision.opaque_token())))
                }
                PaneView::Stale(pane)
                    if pane
                        .observation
                        .session
                        .as_ref()
                        .is_some_and(|session| session.session_id != binding.session_id) =>
                {
                    Err(super::member_binding_rejected())
                }
                PaneView::Unavailable if projection.is_current() => {
                    Err(super::member_binding_rejected())
                }
                _ => Ok(None),
            })
            .unwrap_or(Ok(None))
    }

    pub(super) async fn prepare_formation_scope(
        &self,
        ctx: &RequestContext,
        mut request: PrepareFormationEntryRequest,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        let placement_only =
            request.version == azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION;
        if placement_only {
            if request.owned_actor.as_option().is_none() {
                return Err(EntryError::Rejected.rpc_error());
            }
            request.version = 1;
        }
        let scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;
        if !ExternalSession::classify(&request.session_id).is_native()
            || request.owned_actor.as_option().is_some()
            || !request.owned_generation.is_empty()
        {
            return self
                .prepare_owned_scope(ctx, request, scope, placement_only)
                .await;
        }
        if request.operator_message {
            return self.prepare_operator_scope(ctx, request, scope).await;
        }
        if matches!(
            scope.route,
            Route::MemberRebind | Route::MemberRebindPreview
        ) && matches!(
            self.operator_for_context(ctx).await,
            Ok(RunPrincipal::Operator { .. })
        ) {
            return self.prepare_operator_scope(ctx, request, scope).await;
        }
        let team_name = request
            .team_name
            .as_deref()
            .map(azami_formation::TeamName::parse)
            .transpose()
            .map_err(|_| EntryError::InvalidScope.rpc_error())?;
        let (origin, digest) = request_credential(ctx)?;
        let binding = SeatBinding {
            node_id: self.authenticate_credential(origin, &digest).await?,
            pane_id: request.pane_id,
            session_id: request.session_id,
        };
        let selected_team = scope.team.as_ref().map(|value| RunId(value.clone()));
        let authorization_scope = team_name.as_ref().map(|_| scope.clone());
        let missing_task_coordinators = AtomicUsize::new(0);
        let unseated_rebind_target = AtomicBool::new(false);
        let full_task = match (scope.route, scope.targets.as_slice()) {
            (Route::TaskRead, [task]) if azami_formation::ShortReference::parse(task).is_none() => {
                Some(azami_formation::TaskId(task.clone()))
            }
            _ => None,
        };
        let record_missing_task = |run: &azami_formation::Run, role: &azami_formation::RoleId| {
            if role == &run.start_facts().definition.coordinator
                && full_task
                    .as_ref()
                    .is_some_and(|task| run.task(task).is_none())
            {
                missing_task_coordinators.fetch_add(1, Ordering::Relaxed);
            }
        };
        let authorize = |run: &azami_formation::Run,
                         member: &azami_formation::MemberId,
                         role: &azami_formation::RoleId| {
            authorization_scope.as_ref().is_none_or(|scope| {
                let permitted = scope.permits_named_team(run, member, role, &binding);
                if !permitted {
                    // Keep named Team eligibility unchanged. An existing match
                    // takes precedence over a missing Task in another Team.
                    record_missing_task(run, role);
                }
                permitted
            })
        };
        let short_targets = matches!(
            scope.route,
            Route::TaskRead | Route::TaskWrite | Route::TaskWait
        ) && scope
            .targets
            .iter()
            .any(|id| azami_formation::ShortReference::parse(id).is_some());
        let query = MemberEntryQuery {
            binding: &binding,
            authorize: team_name
                .as_ref()
                .filter(|_| !short_targets)
                .map(|_| match scope.route {
                    Route::TaskWait => MemberEntryAuthorization::Prefer(&authorize),
                    _ => MemberEntryAuthorization::Require(&authorize),
                }),
            team_name: team_name.as_ref(),
            team: selected_team.as_ref(),
            allow_ended_coordinator: scope.route == Route::TeamShow,
            infer_task: scope.infers_task(),
        };
        if let Some(message) = request.message_write.into_option() {
            use super::team_messages::{message_destination, message_error};
            use azami_storage::messages::MessageEntryIntent;

            let body = message
                .body_sha256
                .as_slice()
                .try_into()
                .map_err(|_| EntryError::InvalidScope.rpc_error())?;
            if scope.payload_digest != Intent::MessageWrite(body).payload_digest() {
                return Err(EntryError::InvalidScope.rpc_error());
            }
            let intent = match &scope.command_id {
                Some(id) if message.destination.is_none() => MessageEntryIntent::Resume(id.clone()),
                None => MessageEntryIntent::Fresh(message_destination(message.destination)?),
                Some(_) => return Err(EntryError::InvalidScope.rpc_error()),
            };
            return self
                .storage
                .prepare_entry_message(
                    query,
                    (origin, &digest),
                    intent,
                    body,
                    |mut placements| {
                        if let Some(name) = &team_name {
                            select_named_team(name, &mut placements, false)?;
                        }
                        let [placement] = placements.as_slice() else {
                            return Err(ConnectError::permission_denied(
                                "message_source_seat_required",
                            ));
                        };
                        let observation =
                            self.formation_observation(&binding)?.ok_or_else(|| {
                                ConnectError::unavailable(
                                    azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
                                )
                            })?;
                        Ok((placement.clone(), observation))
                    },
                    |placement, observation, command_id, announcement| {
                        #[cfg(test)]
                        if let Some(update) = self
                            .before_message_observation_recheck
                            .lock()
                            .unwrap()
                            .take()
                        {
                            update(&self.connections);
                        }
                        if self.formation_observation(&binding)?.as_ref() != Some(&observation) {
                            return Err(ConnectError::unavailable(
                                azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
                            ));
                        }
                        let mut scope = scope.clone();
                        scope.team = Some(placement.seat.run.0.clone());
                        scope.command_id = Some(command_id.clone());
                        scope.announcement = announcement;
                        let mut response = self.prepare_observed_scope(
                            scope,
                            vec![placement],
                            origin,
                            digest,
                            &binding,
                            observation,
                        )?;
                        response.body.message_command_id = command_id;
                        Ok(response)
                    },
                )
                .await
                .map_err(message_error)?;
        }
        let replay = scope
            .reconcile_only
            .then(|| scope.command_id.clone())
            .flatten();
        let issue = |mut scope: RequestedEntry,
                     mut placements: Vec<MemberPlacement>,
                     unseated,
                     authorized| {
            let observation = match self.formation_observation(&binding) {
                Ok(observation) => observation,
                Err(error) => return Ok(Err(error)),
            };
            if unseated {
                return Ok(Err(ConnectError::failed_precondition(
                    "member_pane_unseated",
                )));
            }
            if placements.len() == 1 && unseated_rebind_target.load(Ordering::Relaxed) {
                return Ok(Err(super::rebind::rebind_error(
                    LedgerError::TargetSessionIneligible,
                )));
            }
            let Some(observation) = observation else {
                return Ok(Err(if authorized && !placements.is_empty() {
                    ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
                } else {
                    super::member_binding_rejected()
                }));
            };
            // Both callbacks count only current seats verified by the storage
            // query. Match one coordinator without weakening Team selection.
            let solely_missing = if team_name.is_some() {
                placements.is_empty()
            } else {
                placements.len() == 1
            };
            if solely_missing && missing_task_coordinators.load(Ordering::Relaxed) == 1 {
                return Ok(Err(ConnectError::failed_precondition(
                    "assignment_not_found",
                )));
            }
            if let Some(name) = &team_name {
                match select_named_team(
                    name,
                    &mut placements,
                    scope.route == Route::TaskWrite && query.infer_task,
                ) {
                    Ok(team) => scope.team = Some(team),
                    Err(error) => return Ok(Err(error)),
                }
            }
            if let Err(error) = resolve_entry_targets(&mut scope, &mut placements) {
                return Ok(Err(error));
            }
            Ok(self.prepare_observed_scope(
                scope,
                placements,
                origin,
                digest,
                &binding,
                observation,
            ))
        };
        match replay {
            Some(command) => {
                self.storage
                    .with_member_command_reconciliation(
                        query,
                        (origin, &digest),
                        &command,
                        |record| {
                            let Some((placement, record)) = record else {
                                return Ok(Err(unknown_command_outcome()));
                            };
                            let observation = match self.formation_observation(&binding) {
                                Ok(Some(observation)) => observation,
                                Ok(None) => {
                                    // The recorded seat matched, but a replacement
                                    // Server may still be waiting for observations.
                                    return Ok(Err(ConnectError::unavailable(
                                        azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
                                    )));
                                }
                                Err(_) => return Ok(Err(unknown_command_outcome())),
                            };
                            let mut scope = scope;
                            scope.team = Some(placement.seat.run.0.clone());
                            if let RecordedMemberCommand::Report { task, .. } = &record {
                                // Preserve explicit targets during validation.
                                let inferred = scope.targets.is_empty().then(|| task.0.clone());
                                if let Some(task) = inferred {
                                    scope.targets.push(task);
                                }
                            }
                            if let Err(error) = validate_recorded_intent(&scope, record) {
                                return Ok(Err(error));
                            }
                            Ok(self.prepare_observed_scope(
                                scope,
                                vec![placement],
                                origin,
                                digest,
                                &binding,
                                observation,
                            ))
                        },
                    )
                    .await
            }
            None => {
                let distinguish_unseated = matches!(
                    scope.route,
                    Route::TeamShow
                        | Route::MemberShow
                        | Route::MemberList
                        | Route::TeamList
                        | Route::PaneList
                );
                let has_directory_owner = AtomicBool::new(false);
                self.storage
                    .with_member_entry_task_targets(
                        (query, if short_targets { &scope.targets } else { &[] }),
                        (origin, &digest),
                        placement_access(scope.route),
                        distinguish_unseated,
                        |run, placement, short_targets| {
                            if scope.route == Route::TeamList {
                                let Ok((_, coordinator)) =
                                    azami_application::member_team_directory_owner(
                                        run,
                                        &placement.seat.role,
                                    )
                                else {
                                    return false;
                                };
                                has_directory_owner.fetch_or(coordinator, Ordering::Relaxed);
                                true
                            } else {
                                if team_name.is_none() {
                                    record_missing_task(run, &placement.seat.role);
                                }
                                let authorized = operation_authorized(
                                    &scope,
                                    run,
                                    placement,
                                    &binding,
                                    short_targets,
                                );
                                if authorized && rebind_target_unseated(&scope, run) {
                                    unseated_rebind_target.store(true, Ordering::Relaxed);
                                }
                                authorized
                            }
                        },
                        |placements, unseated, authorized, targets| {
                            let authorized = authorized
                                && (scope.route != Route::TeamList
                                    || has_directory_owner.load(Ordering::Relaxed));
                            let mut scope = scope.clone();
                            if let Some(targets) = targets {
                                scope.targets = targets;
                                scope.team = placements
                                    .first()
                                    .map(|placement| placement.seat.run.0.clone());
                            }
                            issue(scope, placements, unseated, authorized)
                        },
                    )
                    .await
            }
        }
        .map_err(preparation_storage_error)?
    }

    async fn prepare_owned_scope(
        &self,
        ctx: &RequestContext,
        request: PrepareFormationEntryRequest,
        mut scope: RequestedEntry,
        placement_only: bool,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        let Some(actor) = request.owned_actor.into_option() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        let task = match (scope.route, scope.targets.as_slice()) {
            (Route::TaskList, []) => None,
            (Route::TaskWrite, [task]) => Some(azami_formation::TaskId(task.clone())),
            _ => return Err(EntryError::Rejected.rpc_error()),
        };
        let selecting = actor.placement_event_id.is_empty();
        if request.owned_generation.is_empty()
            || (selecting && scope.route != Route::TaskList)
            || (!selecting && (actor.team_id.is_empty() || actor.member_id.is_empty()))
            || scope.team.as_deref().unwrap_or_default() != actor.team_id
            || request.team_name.is_some()
            || request.operator_message
            || scope.reconcile_only
            || (placement_only && scope.route != Route::TaskList)
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let (origin, digest) = request_credential(ctx)?;
        let binding = SeatBinding {
            node_id: self.authenticate_credential(origin, &digest).await?,
            pane_id: request.pane_id,
            session_id: request.session_id,
        };
        let team = (!actor.team_id.is_empty()).then_some(RunId(actor.team_id));
        let matches_member = |run: &azami_formation::Run,
                              member: &azami_formation::MemberId,
                              role: &azami_formation::RoleId| {
            (actor.member_id.is_empty() || member.0 == actor.member_id)
                && role != &run.start_facts().definition.coordinator
                && task.as_ref().is_none_or(|task| {
                    run.task(task)
                        .is_some_and(|task| &task.task().member == member)
                })
        };
        self.storage
            .with_member_entry_authority(
                MemberEntryQuery {
                    binding: &binding,
                    team: team.as_ref(),
                    team_name: None,
                    authorize: Some(MemberEntryAuthorization::Require(&matches_member)),
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                (origin, &digest),
                if placement_only {
                    MemberEntryAccess::ReadSnapshot
                } else {
                    placement_access(scope.route)
                },
                false,
                |_, _| true,
                |placements, _, _| {
                    let [placement] = placements.as_slice() else {
                        return Err(LedgerError::SeatBindingChanged);
                    };
                    if !selecting && placement.event_id != actor.placement_event_id {
                        return Err(LedgerError::SeatBindingChanged);
                    }
                    let observation = self
                        .connections
                        .owned_revision(&binding)
                        .filter(|(generation, _)| generation == &request.owned_generation)
                        .ok_or(LedgerError::SeatBindingChanged)?;
                    if placement_only {
                        return Ok(Ok(Response::new(PrepareFormationEntryResponse {
                            version: azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION,
                            actors: vec![formation_entry_actor(placement)],
                            ..Default::default()
                        })
                        .with_header(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static("no-store"),
                        )));
                    }
                    scope.team = Some(placement.seat.run.0.clone());
                    Ok(self.prepare_observed_scope(
                        scope,
                        placements,
                        origin,
                        digest,
                        &binding,
                        observation,
                    ))
                },
            )
            .await
            .map_err(preparation_storage_error)?
    }

    fn prepare_observed_scope(
        &self,
        scope: RequestedEntry,
        placements: Vec<MemberPlacement>,
        origin: &str,
        digest: [u8; 32],
        binding: &SeatBinding,
        observation: (String, String),
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        let actors = placements.iter().map(formation_entry_actor).collect();
        let (proof, issuer) = {
            let mut preparations = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex");
            let proof = preparations
                .issue(
                    PreparedEntry {
                        request: scope.clone(),
                        origin: origin.to_owned(),
                        worker_digest: digest,
                        binding: binding.clone(),
                        observation,
                        placements,
                    },
                    Instant::now(),
                    self.lifetimes.member_credential(),
                )
                .map_err(EntryError::rpc_error)?;
            (proof, preparations.issuer.clone())
        };
        preparation_response(
            proof,
            issuer,
            PrepareFormationEntryResponse {
                actors,
                target_ids: scope.targets,
                capabilities: match scope.route {
                    Route::TaskWait | Route::TaskWaitOpen => {
                        vec![azami_protocol::formation_entry::WAIT_BATCH_CAPABILITY.to_owned()]
                    }
                    Route::TaskRead => {
                        vec![
                            azami_protocol::formation_entry::LATEST_TASK_REPORT_CAPABILITY
                                .to_owned(),
                        ]
                    }
                    _ => Vec::new(),
                },
                ..Default::default()
            },
        )
    }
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
    use azami_formation::{MemberId, TaskId};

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
        Route::TaskCreate => permits(RunIntent::CreateTask {
            assignee: &MemberId(scope.targets[0].clone()),
        }),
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
        Route::MemberRebind => permits(RunIntent::Seat),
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

    async fn prepare_operator_scope(
        &self,
        ctx: &RequestContext,
        request: PrepareFormationEntryRequest,
        scope: RequestedEntry,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        use super::team_messages::message_error;
        use azami_protocol::azami::v1::prepare_team_message::Destination;

        let (origin, _) = request_credential(ctx)?;
        let Ok(RunPrincipal::Operator { operator_id }) = self.operator_for_context(ctx).await
        else {
            return Err(ConnectError::unauthenticated(
                "Operator credential required",
            ));
        };
        let invalid = || EntryError::InvalidScope.rpc_error();
        let rebind = matches!(
            scope.route,
            Route::MemberRebind | Route::MemberRebindPreview
        );
        if request.team_name.is_some()
            || !request.pane_id.is_empty()
            || !request.session_id.is_empty()
            || if rebind {
                request.operator_message
                    || !scope
                        .team
                        .as_deref()
                        .is_some_and(|team| team.starts_with("run:") && team.len() > 4)
            } else {
                scope.team.is_some()
                    || !matches!(scope.route, Route::MessageRead | Route::MessageWrite)
            }
        {
            return Err(invalid());
        }
        let issue = |command_id: Option<String>| {
            let mut scope = scope.clone();
            if !rebind {
                scope.command_id = command_id.clone();
            }
            let mut registry = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex");
            let proof = registry
                .issue_proof(
                    Proof::Operator(OperatorEntry {
                        request: scope,
                        operator: operator_id.clone(),
                        origin: origin.to_owned(),
                    }),
                    Instant::now(),
                    self.lifetimes.member_credential(),
                )
                .map_err(EntryError::rpc_error)?;
            preparation_response(
                proof,
                registry.issuer.clone(),
                PrepareFormationEntryResponse {
                    message_command_id: command_id.unwrap_or_default(),
                    ..Default::default()
                },
            )
        };
        let Some(message) = request.message_write.into_option() else {
            return issue(None);
        };
        if !matches!(
            (&scope.command_id, message.destination),
            (None, Some(Destination::AllCoordinators(true))) | (Some(_), None)
        ) {
            return Err(invalid());
        }
        let body = message
            .body_sha256
            .as_slice()
            .try_into()
            .map_err(|_| invalid())?;
        if scope.payload_digest != Intent::MessageWrite(body).payload_digest() {
            return Err(invalid());
        }
        self.storage
            .prepare_operator_announcement(
                &operator_id,
                scope.command_id.as_deref(),
                body,
                connectrpc::service::DEFAULT_MAX_MESSAGE_SIZE,
                |id| issue(Some(id)),
            )
            .await
            .map_err(message_error)?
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

    pub(super) async fn execute_formation_entry<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ExecuteFormationEntryRequest>,
    ) -> ServiceResult<impl Encodable<ExecuteFormationEntryResponse> + Send + use<'a>> {
        let request = request.to_owned_message();
        let command = request.command;
        let (origin, digest) = request_credential(&ctx)?;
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
                .and_then(|stored| {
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
                    .execute_operator_message(command, &pending, token)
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
        let result = if RequestedEntry::spends_write_proof_on_refusal(pending.request.route) {
            self.execute_single_use_write(command, &pending, token, origin, &digest)
                .await?
        } else {
            let command = command.ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
            match pending.request.route {
                Route::TaskCreate | Route::TaskWrite => {
                    self.execute_prepared_write(command, &pending, token, origin, &digest)
                        .await?
                }
                Route::MessageRead | Route::MessageWrite => WireResult::Message(Box::new(
                    self.execute_prepared_message(command, &pending, token)
                        .await?,
                )),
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

impl WorkerTransport {
    async fn execute_single_use_write(
        &self,
        command: Option<WireCommand>,
        pending: &PreparedEntry,
        token: &str,
        origin: &str,
        digest: &[u8; 32],
    ) -> Result<WireResult, ConnectError> {
        let result = match command {
            Some(command) => {
                self.execute_prepared_write(command, pending, token, origin, digest)
                    .await
            }
            None => Err(EntryError::InvalidScope.rpc_error()),
        };
        self.finish_prepared_attempt(pending, token, result)
    }

    async fn reconcile_prepared_write(
        &self,
        pending: &PreparedEntry,
        admission: MemberWriteAdmission<'_>,
        command: &str,
    ) -> Result<WireResult, ConnectError> {
        let outcome = self
            .storage
            .with_member_command_reconciliation(
                admission.query,
                admission.credential,
                command,
                |record| {
                    let Some((placement, record)) = record else {
                        return Ok(Err(unknown_command_outcome()));
                    };
                    (admission.consume)(std::slice::from_ref(&placement))?;
                    (admission.confirm_live)()?;
                    Ok(validate_recorded_intent(&pending.request, record))
                },
            )
            .await
            .map_err(|error| match error {
                LedgerError::SeatBindingChanged => unknown_command_outcome(),
                error => entry_storage_error(error),
            })??;
        (admission.record_outcome)(azami_storage::MemberWriteOutcome::Replayed);
        Ok(outcome)
    }

    async fn execute_prepared_write(
        &self,
        command: WireCommand,
        pending: &PreparedEntry,
        token: &str,
        origin: &str,
        digest: &[u8; 32],
    ) -> Result<WireResult, ConnectError> {
        use crate::run_commands::{
            cancel_task_with_authority, close_task_with_authority, create_task_with_authority,
            end_run_with_authority, rename_team_with_authority, submit_report_with_authority,
        };

        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::InvalidScope.rpc_error());
        };
        let seat = &placement.seat;
        let principal = RunPrincipal::Member {
            placement_event: None,
            run: seat.run.clone(),
            member: seat.member.clone(),
            role: seat.role.clone(),
            binding: pending.binding.clone(),
        };
        let correlation = super::random_identifier()?;
        let owned = pending.is_owned();
        let commit_gate = owned.then(|| {
            self.connections
                .authorization_gate(&pending.binding.node_id)
        });
        let recheck_observation = || self.confirm_entry_live(pending);
        let owned_task = if owned {
            let WireCommand::WriteTask(request) = &command else {
                return Err(EntryError::Rejected.rpc_error());
            };
            if request.kind.as_known() != Some(azami_protocol::azami::v1::ReportKind::Result) {
                return Err(EntryError::Rejected.rpc_error());
            }
            Some(azami_formation::TaskId(request.assignment_id.clone()))
        } else {
            None
        };
        let owned_assignee = |run: &azami_formation::Run,
                              member: &azami_formation::MemberId,
                              role: &azami_formation::RoleId| {
            member == &seat.member
                && role != &run.start_facts().definition.coordinator
                && owned_task.as_ref().is_some_and(|task| {
                    run.task(task)
                        .is_some_and(|task| &task.task().member == member)
                })
        };
        let consume = |placements: &[MemberPlacement]| {
            let result = (|| {
                let current = PreparedEntry {
                    placements: placements.to_vec(),
                    ..pending.clone()
                };
                if !pending.request.reconcile_only
                    && matches!(
                        pending.request.route,
                        Route::TaskCreate | Route::TaskClose | Route::TaskCancel
                    )
                    && pending.same_scope(&current)
                {
                    self.confirm_recoverable_observation(&current)?;
                } else {
                    recheck_observation()?;
                }
                self.consume_entry_proof(&current, token)
                    .map_err(|_| LedgerError::SeatBindingChanged)
            })();
            tracing::debug!(request = %correlation, consumed = result.is_ok(), "Formation proof decision");
            result
        };
        let confirm_live = || recheck_observation().map(|_| ());
        let record_outcome = |outcome| {
            tracing::debug!(request = %correlation, ?outcome, "Formation write outcome");
        };
        let team = pending
            .request
            .team
            .as_ref()
            .map(|team| RunId(team.clone()));
        let admission = MemberWriteAdmission {
            query: MemberEntryQuery {
                binding: &pending.binding,
                team_name: None,
                authorize: owned.then_some(MemberEntryAuthorization::Require(&owned_assignee)),
                team: team.as_ref(),
                allow_ended_coordinator: false,
                infer_task: false,
            },
            credential: (origin, digest),
            consume: &consume,
            confirm_live: &confirm_live,
            commit_gate,
            record_outcome: &record_outcome,
        };

        match command {
            WireCommand::RebindMember(request) => {
                pending.check_write(
                    &request.team_id,
                    &request.command_id,
                    Some(&request.member_id),
                    Intent::MemberRebind {
                        member: &request.member_id,
                        target: &request.target,
                    },
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let result = self
                    .execute_rebind(
                        *request,
                        azami_storage::RebindAuthority::Coordinator {
                            placement,
                            admission: Some(admission),
                        },
                    )
                    .await?;
                Ok(WireResult::MemberRebound(Box::new(result)))
            }
            WireCommand::RestartMember(request) => {
                pending.check_write(
                    &request.team_id,
                    &request.command_id,
                    Some(&request.member_id),
                    Intent::MemberRestart {
                        member: &request.member_id,
                        fresh: request.fresh,
                    },
                )?;
                let response = self
                    .request_managed_restart(pending, placement, token, *request)
                    .await?;
                Ok(WireResult::ManagedRestart(Box::new(response)))
            }
            WireCommand::RenameTeam(request) => {
                pending.check_write(
                    &request.team_id,
                    &request.command_id,
                    None,
                    Intent::TeamRename {
                        name: &request.name,
                    },
                )?;
                let response = rename_team_with_authority(
                    &self.lifecycle,
                    &principal,
                    *request,
                    || Ok(()),
                    Some((&placement.event_id, admission)),
                )
                .await?;
                Ok(WireResult::RenamedTeam(Box::new(response.body)))
            }
            WireCommand::CloseTeam(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    None,
                    Intent::TeamClose,
                )?;
                let response =
                    end_run_with_authority(&self.lifecycle, &principal, *request, Some(admission))
                        .await?;
                Ok(WireResult::ClosedTeam(Box::new(response.body)))
            }
            WireCommand::CloseTask(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    Some(&request.assignment_id),
                    Intent::TaskClose {
                        task: &request.assignment_id,
                    },
                )?;
                let response = close_task_with_authority(
                    &self.lifecycle,
                    &self.connections,
                    principal,
                    *request,
                    Some(admission),
                )
                .await?;
                Ok(WireResult::ClosedTask(Box::new(response.body)))
            }
            WireCommand::CancelTask(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    Some(&request.assignment_id),
                    Intent::TaskCancel {
                        task: &request.assignment_id,
                        reason: &request.reason,
                    },
                )?;
                if request.team_name.is_some() {
                    return Err(EntryError::InvalidScope.rpc_error());
                }
                let response = cancel_task_with_authority(
                    &self.lifecycle,
                    principal,
                    *request,
                    Some(admission),
                )
                .await?;
                Ok(WireResult::CanceledTask(Box::new(response.body)))
            }
            WireCommand::CreateTask(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    Some(&request.member_id),
                    Intent::TaskCreate {
                        recipient: &request.member_id,
                        summary: &request.summary,
                        editable_paths: &request.editable_paths,
                        acceptance: &request.acceptance_criteria,
                    },
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let response = create_task_with_authority(
                    &self.lifecycle,
                    &self.connections,
                    principal,
                    *request,
                    Some(admission),
                )
                .await?;
                Ok(WireResult::CreatedTask(Box::new(response.body)))
            }
            WireCommand::WriteTask(request) => {
                let kind = request
                    .kind
                    .as_known()
                    .ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
                pending.check_write(
                    &seat.run.0,
                    &request.command_id,
                    Some(&request.assignment_id),
                    Intent::TaskWrite {
                        task: Some(&request.assignment_id),
                        kind,
                        body: request.body.as_bytes(),
                    },
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let response = submit_report_with_authority(
                    &self.lifecycle,
                    principal,
                    *request,
                    Some(admission),
                    &self.connections,
                )
                .await?;
                Ok(WireResult::WrittenTask(Box::new(response.body)))
            }
            _ => Err(EntryError::InvalidScope.rpc_error()),
        }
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
            discovery_revision(&self.connections, &pending.binding)
        };
        if revision.as_ref() == Some(&pending.observation) {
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
        match self.formation_observation(&pending.binding) {
            Ok(Some(observation)) if observation == pending.observation => Ok(()),
            // A matching session with newer evidence still requires a fresh proof.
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

    async fn consume_prepared_read(
        &self,
        pending: &PreparedEntry,
        token: &str,
    ) -> Result<(), ConnectError> {
        let team = pending
            .request
            .team
            .as_ref()
            .map(|team| RunId(team.clone()));
        let check_operation_authority = matches!(
            pending.request.route,
            Route::TaskRead | Route::TaskWait | Route::TaskWaitOpen | Route::MemberRebindPreview
        );
        let unseated_rebind_target = AtomicBool::new(false);
        let result = self
            .storage
            .with_member_entry_authority(
                MemberEntryQuery {
                    binding: &pending.binding,
                    team_name: None,
                    authorize: None,
                    team: team.as_ref(),
                    allow_ended_coordinator: pending.request.route == Route::TeamShow,
                    infer_task: false,
                },
                (&pending.origin, &pending.worker_digest),
                placement_access(pending.request.route),
                false,
                |run, placement| {
                    // Prepare has already resolved any short references in this scope.
                    let authorized = !check_operation_authority
                        || operation_authorized(
                            &pending.request,
                            run,
                            placement,
                            &pending.binding,
                            None,
                        );
                    if authorized && rebind_target_unseated(&pending.request, run) {
                        unseated_rebind_target.store(true, Ordering::Relaxed);
                    }
                    authorized
                },
                |placements, _, authorized| {
                    let current = PreparedEntry {
                        placements,
                        ..pending.clone()
                    };
                    if unseated_rebind_target.load(Ordering::Relaxed) {
                        self.consume_entry_proof(&current, token)
                            .map_err(|_| LedgerError::SeatBindingChanged)?;
                        self.formation_observation(&current.binding)
                            .map_err(|_| LedgerError::SeatBindingChanged)?;
                        Err(LedgerError::TargetSessionIneligible)
                    } else if authorized {
                        self.consume_read_proof(&current, token)
                    } else {
                        // Preserve the read path's specific denial after proof validation.
                        self.confirm_entry_live(&current)?;
                        self.consume_entry_proof(&current, token)
                            .map_err(|_| LedgerError::SeatBindingChanged)
                    }
                },
            )
            .await
            .map_err(|error| match error {
                LedgerError::WorkerCredentialRejected
                | LedgerError::SeatBindingChanged
                | LedgerError::Read
                | LedgerError::InvalidEvent
                | LedgerError::UnsupportedSchemaVersion(_) => EntryError::Rejected.rpc_error(),
                LedgerError::MemberObservationUnavailable => prepared_observation_error(error),
                LedgerError::TargetSessionIneligible => super::rebind::rebind_error(error),
                _ => super::registry_unavailable(),
            });
        self.finish_prepared_attempt(pending, token, result)
    }

    fn consume_read_proof(&self, current: &PreparedEntry, token: &str) -> Result<(), LedgerError> {
        // Reject an invalid proof or changed seat before reporting a transient gap.
        self.consume_entry_proof(current, token)
            .map_err(|_| LedgerError::SeatBindingChanged)?;
        self.confirm_recoverable_observation(current)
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

    async fn prepared_team_directory(
        &self,
        pending: &PreparedEntry,
        token: &str,
        request: &azami_protocol::azami::v1::ListActiveTeamsRequest,
    ) -> Result<azami_protocol::azami::v1::ListActiveTeamsResponse, ConnectError> {
        use crate::formation_reads::{read_error, team_directory_limit, team_directory_response};
        use azami_application::{LoadRunError, ReadRunError};

        let limit = self.finish_prepared_attempt(pending, token, team_directory_limit(request))?;
        let placement = pending
            .placements
            .first()
            .ok_or_else(member_selection_no_match)?;
        let teams = self
            .storage
            .read_member_directory_snapshot(
                MemberEntryQuery {
                    binding: &pending.binding,
                    team: None,
                    team_name: None,
                    authorize: None,
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                (&pending.origin, &pending.worker_digest),
                |placements| {
                    self.consume_entry_proof(
                        &PreparedEntry {
                            placements,
                            ..pending.clone()
                        },
                        token,
                    )
                    .map_err(|_| LedgerError::SeatBindingChanged)
                },
            )
            .await
            .map_err(|error| read_error(ReadRunError::Load(LoadRunError::from(error))));
        let teams = self.finish_prepared_attempt(pending, token, teams)?;
        let directory = azami_application::authorize_team_directory(
            &teams,
            &prepared_principal(pending, placement),
            request.machine_id.as_deref(),
        )
        .map_err(|error| read_error(ReadRunError::Load(LoadRunError::from(error))))?;
        self.confirm_recoverable_observation(pending)
            .map_err(prepared_observation_error)?;
        team_directory_response(directory, request, limit)
    }

    async fn execute_prepared_read(
        &self,
        command: WireCommand,
        pending: PreparedEntry,
        token: &str,
    ) -> Result<Response<ExecuteFormationEntryResponse>, ConnectError> {
        use crate::formation_reads::{
            read_inbox_with_entry, read_status_with_entry, report_page_position,
        };

        let route = pending.request.route;
        let live = || self.confirm_recoverable_observation(&pending);
        // Implicit selection must still compare the complete set of seated Teams.
        let single_team = pending.request.team.is_some() && pending.placements.len() == 1;
        let consume = || self.consume_read_proof(&pending, token);
        let view_scope = |placement| {
            let mut scope = read_scope(
                &pending,
                placement,
                if single_team { &consume } else { &live },
            );
            scope.proof_access =
                (single_team && !pending.is_owned()).then(|| placement_access(route));
            scope
        };
        let result = match command {
            WireCommand::PreviewMemberRebind(request) if route == Route::MemberRebindPreview => {
                let [placement] = pending.placements.as_slice() else {
                    return Err(EntryError::InvalidScope.rpc_error());
                };
                pending.check_payload(Intent::MemberRebindPreview {
                    member: &request.member_id,
                })?;
                if placement.seat.run.0 != request.team_id
                    || pending.request.targets.as_slice() != [request.member_id.as_str()]
                {
                    return Err(EntryError::Rejected.rpc_error());
                }
                self.consume_prepared_read(&pending, token).await?;
                let result = self
                    .preview_rebind(
                        &placement.seat.run,
                        &azami_storage::RebindAuthority::Coordinator {
                            placement,
                            admission: None,
                        },
                        request.member_id,
                    )
                    .await
                    .map_err(super::rebind::rebind_error)?;
                self.confirm_entry_live(&pending)
                    .map_err(super::rebind::rebind_error)?;
                WireResult::MemberRebindPreview(Box::new(result))
            }
            WireCommand::ReadTask(request) if route == Route::TaskRead => {
                let after = report_page_position(&request.page_token)?;
                pending.check_payload(Intent::TaskRead {
                    task: Some(&request.assignment_id),
                    after,
                    page_size: request.page_size,
                    latest: request.latest,
                })?;
                if pending.request.targets.as_slice() != [request.assignment_id.as_str()] {
                    return Err(EntryError::Rejected.rpc_error());
                }
                self.consume_prepared_read(&pending, token).await?;
                WireResult::TaskReports(Box::new(
                    self.prepared_report_page(&pending, *request).await?,
                ))
            }
            WireCommand::ListTasks(request) if route == Route::TaskList => {
                pending.check_payload(Intent::TaskList {
                    cursor: request.cursor.as_deref(),
                    open_only: request.open_only,
                })?;
                if (request.cursor.is_some() && request.run_id.is_empty())
                    || !request.member_id.is_empty()
                    || pending.request.team.as_deref().unwrap_or_default() != request.run_id
                {
                    return Err(EntryError::Rejected.rpc_error());
                }
                if !single_team {
                    self.consume_prepared_read(&pending, token).await?;
                }
                let mut contexts = Vec::with_capacity(pending.placements.len());
                for placement in &pending.placements {
                    let request = azami_protocol::azami::v1::ReadInboxRequest {
                        run_id: placement.seat.run.0.clone(),
                        member_id: placement.seat.member.0.clone(),
                        after_sequence: request.after_sequence,
                        cursor: request.cursor.clone(),
                        open_only: request.open_only,
                        ..Default::default()
                    };
                    let response = read_inbox_with_entry(
                        &self.lifecycle,
                        &self.connections,
                        &prepared_principal(&pending, placement),
                        request,
                        Some(view_scope(placement)),
                    )
                    .await;
                    let mut response = self
                        .finish_prepared_attempt(&pending, token, response)?
                        .body;
                    if pending.is_owned() {
                        response
                            .entries
                            .retain(|entry| entry.assignee_member_id == placement.seat.member.0);
                    }
                    contexts.push(response);
                }
                live().map_err(prepared_observation_error)?;
                WireResult::TaskList(Box::new(azami_protocol::azami::v1::FormationEntryInboxes {
                    contexts,
                    ..Default::default()
                }))
            }
            WireCommand::ListTeams(request) if route == Route::TeamList => {
                pending.check_payload(Intent::TeamList(&request))?;
                WireResult::Teams(Box::new(
                    self.prepared_team_directory(&pending, token, &request)
                        .await?,
                ))
            }
            WireCommand::ListPanes(_) if route == Route::PaneList => {
                pending.check_payload(Intent::PaneList)?;
                self.consume_prepared_read(&pending, token).await?;
                let panes = crate::run_commands::member_pane_inventory(&self.connections);
                live().map_err(prepared_observation_error)?;
                WireResult::Panes(Box::new(panes))
            }
            WireCommand::Show(request)
                if matches!(
                    route,
                    Route::TeamShow | Route::MemberShow | Route::MemberList
                ) =>
            {
                if route == Route::MemberList {
                    pending.check_payload(Intent::MemberList)?;
                    if request.message_recipients_only != pending.request.team.is_some() {
                        return Err(EntryError::Rejected.rpc_error());
                    }
                }
                if pending.request.team.as_deref().unwrap_or_default() != request.run_id {
                    return Err(EntryError::Rejected.rpc_error());
                }
                if !single_team {
                    self.consume_prepared_read(&pending, token).await?;
                }
                let mut contexts = Vec::with_capacity(pending.placements.len());
                for placement in &pending.placements {
                    let mut request = (*request).clone();
                    request.run_id.clone_from(&placement.seat.run.0);
                    let response = read_status_with_entry(
                        &self.lifecycle,
                        &self.connections,
                        &prepared_principal(&pending, placement),
                        request,
                        Some(view_scope(placement)),
                    )
                    .await;
                    let response = self.finish_prepared_attempt(&pending, token, response)?;
                    contexts.push(response.body);
                }
                crate::member_status::add_worker_display_names(&self.lifecycle, &mut contexts)
                    .await;
                live().map_err(prepared_observation_error)?;
                WireResult::Statuses(Box::new(FormationEntryStatuses {
                    contexts,
                    ..Default::default()
                }))
            }
            command
                if matches!(
                    (&command, route),
                    (
                        WireCommand::OpenReportReader(_),
                        Route::TaskWait | Route::TaskWaitOpen
                    ) | (WireCommand::ReadOpenWait(_), Route::TaskWaitOpen)
                ) =>
            {
                self.consume_prepared_read(&pending, token).await?;
                let result = match command {
                    WireCommand::ReadOpenWait(request) => {
                        let snapshot = self.open_wait_snapshot(&pending, &request).await?;
                        if snapshot.report.as_option().is_some() {
                            return Response::ok(ExecuteFormationEntryResponse {
                                result: Some(WireResult::OpenWait(Box::new(snapshot))),
                                ..Default::default()
                            });
                        }
                        WireResult::OpenWait(Box::new(snapshot))
                    }

                    _ => WireResult::ReportReader(Box::default()),
                };
                let lifetime = self.lifetimes.member_credential();
                let reader = self
                    .formation_preparations
                    .lock()
                    .expect("Formation preparation mutex")
                    .open_reader(pending, Instant::now(), lifetime)
                    .map_err(EntryError::rpc_error)?;
                let mut header = HeaderValue::from_str(reader.expose_secret())
                    .map_err(|_| EntryError::Unavailable.rpc_error())?;
                header.set_sensitive(true);
                return Ok(Response::new(ExecuteFormationEntryResponse {
                    result: Some(result),
                    ..Default::default()
                })
                .with_header(azami_protocol::FORMATION_REPORT_READER_HEADER, header)
                .with_header(
                    azami_protocol::FORMATION_REPORT_READER_TTL_HEADER,
                    lifetime.as_millis().to_string(),
                )
                .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")));
            }
            _ => return Err(EntryError::Rejected.rpc_error()),
        };
        let gate = pending.is_owned().then(|| {
            self.connections
                .authorization_gate(&pending.binding.node_id)
        });
        let _guard = match &gate {
            Some(gate) => {
                #[cfg(test)]
                if let WireResult::TaskList(inboxes) = &result {
                    let pause = self.before_owned_task_list_release.lock().unwrap().take();
                    if let Some((buffered, resume)) = pause {
                        buffered.send(inboxes.as_ref().clone()).unwrap();
                        resume.await.unwrap();
                    }
                }
                let guard = gate.lock().await;
                self.confirm_entry_live(&pending)
                    .map_err(prepared_observation_error)?;
                Some(guard)
            }
            None => None,
        };
        Ok(Response::new(ExecuteFormationEntryResponse {
            result: Some(result),
            ..Default::default()
        }))
    }

    async fn wait_reader(
        &self,
        reader: &str,
        origin: &str,
        digest: &[u8; 32],
    ) -> Result<PreparedEntry, ConnectError> {
        let pending = self
            .formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .reader(reader, Instant::now())
            .filter(|pending| pending.origin == origin && &pending.worker_digest == digest);
        match pending {
            Some(pending) => Ok(pending),
            None => Err(self.reject_formation_proof(origin, digest).await),
        }
    }

    async fn read_held_wait(
        &self,
        reader: &str,
        digest: &[u8; 32],
        pending: PreparedEntry,
        command: &WireCommand,
    ) -> Result<WireResult, ConnectError> {
        use azami_protocol::azami::v1::wait_report_visit_result::Outcome;
        let hold = match command {
            WireCommand::ReadOpenWait(request) => request.hold_ms,
            WireCommand::ReadWaitBatch(batch)
                if batch.visits.len() == pending.request.targets.len() =>
            {
                batch.hold_ms
            }
            _ => 0,
        };
        let (mut result, held) = self.hold_report_read(
            reader, digest, pending, hold,
            |task| match command {
                WireCommand::ReadWaitBatch(batch) => batch.visits.iter().any(|visit| visit.task_id == task),
                _ => true,
            },
            |pending| async move {
                match command {
                    WireCommand::ReadOpenWait(request) => {
                        let snapshot = self.open_wait_snapshot(&pending, request).await?;
                        let idle = snapshot.report.as_option().is_none();
                        Ok((WireResult::OpenWait(Box::new(snapshot)), idle))
                    }
                    WireCommand::ReadWaitBatch(request) => {
                        let batch = self.prepared_wait_batch(&pending, request).await?;
                        let idle = batch.visits.len() == request.visits.len() && batch.visits.iter().all(|visit| {
                            matches!(&visit.outcome, Some(Outcome::Page(page)) if page.reports.is_empty() && page.next_page_token.is_empty())
                        });
                        Ok((WireResult::WaitBatch(Box::new(batch)), idle))
                    }
                    _ => unreachable!("held wait command"),
                }
            },
        ).await?;
        match &mut result {
            WireResult::OpenWait(reply) => reply.held = held,
            WireResult::WaitBatch(reply) => reply.held = held,
            _ => unreachable!("held wait response"),
        }
        Ok(result)
    }

    async fn open_wait_snapshot(
        &self,
        pending: &PreparedEntry,
        request: &azami_protocol::azami::v1::ReadOpenTaskWait,
    ) -> Result<azami_protocol::azami::v1::OpenTaskWait, ConnectError> {
        if pending.request.route != Route::TaskWaitOpen
            || request.after < 0
            || request.checkpoint.is_set() && request.after != 0
        {
            return Err(EntryError::InvalidScope.rpc_error());
        }
        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        let live = || self.confirm_recoverable_observation(pending);
        let snapshot = self
            .lifecycle
            .read_open_task_wait(
                &prepared_principal(pending, placement),
                &placement.seat.run,
                request.after,
                request.progress,
                request
                    .checkpoint
                    .as_option()
                    .map(|position| (position.sequence, position.history_proof.as_slice())),
                read_scope(pending, placement, &live),
            )
            .await
            .map_err(crate::formation_reads::read_error)?;
        live().map_err(prepared_observation_error)?;
        let mut response = azami_protocol::azami::v1::OpenTaskWait {
            has_open_tasks: snapshot.has_open_tasks,
            history_proof: snapshot
                .history_proof
                .map_or_else(Vec::new, |proof| proof.to_vec()),
            ..Default::default()
        };
        if let Some((task, entry, predecessor)) = snapshot.matched {
            response.report = crate::formation_reads::wire_report(&task, entry)?.into();
            response.previous_sequence = predecessor.unsigned_abs();
        }
        Ok(response)
    }

    async fn hold_report_read<T, F>(
        &self,
        reader: &str,
        digest: &[u8; 32],
        pending: PreparedEntry,
        hold_ms: u32,
        relevant: impl Fn(&str) -> bool,
        read: impl Fn(PreparedEntry) -> F,
    ) -> Result<(T, bool), ConnectError>
    where
        F: std::future::Future<Output = Result<(T, bool), ConnectError>> + Send,
    {
        let hold_ms = hold_ms.min(azami_protocol::formation_entry::WAIT_HOLD_MS);
        let Some(_slot) = (hold_ms != 0)
            .then(|| self.connections.report_wait_slots.try_acquire().ok())
            .flatten()
        else {
            return read(pending).await.map(|(result, _)| (result, false));
        };
        let team = pending
            .placements
            .first()
            .map_or("", |placement| placement.seat.run.0.as_str());
        let mut commits = self.connections.subscribe_reports(team);
        let until = tokio::time::Instant::now() + std::time::Duration::from_millis(hold_ms.into());
        let origin = pending.origin.clone();
        let mut phase = self.server_phase.clone();
        let quiescing = async {
            if let Some(phase) = &mut phase {
                let _ = phase
                    .wait_for(|phase| *phase != crate::ServerPhase::Ready)
                    .await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        let hold_read = async {
            let (mut result, mut idle) = read(pending).await?;
            while idle {
                let recheck = async {
                    while let Ok(task) = commits.recv().await {
                        if relevant(&task) {
                            break;
                        }
                    }
                    let pending = self.wait_reader(reader, &origin, digest).await?;
                    read(pending).await
                };
                match tokio::time::timeout_at(until, recheck).await {
                    Ok(next) => (result, idle) = next?,
                    Err(_) => break,
                }
            }
            Ok((result, true))
        };
        tokio::select! {
            biased;
            () = quiescing => Err(ConnectError::unavailable("Server is quiescing")),
            result = hold_read => result,
        }
    }

    async fn prepared_wait_batch(
        &self,
        pending: &PreparedEntry,
        request: &azami_protocol::azami::v1::ReadWaitReportBatch,
    ) -> Result<azami_protocol::azami::v1::WaitReportBatch, ConnectError> {
        use azami_application::WaitReportItemError;
        use azami_formation::TaskId;
        use azami_protocol::{
            azami::v1::{
                WaitReportBatch, WaitReportRejection, WaitReportVisitResult,
                wait_report_visit_result::Outcome,
            },
            formation_entry::{WAIT_BATCH_RESPONSE_BYTES, WAIT_BATCH_SIZE, wait_visit_size},
        };

        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        if pending.request.route != Route::TaskWait
            || request.team_id != placement.seat.run.0
            || request.visits.is_empty()
            || request.visits.len() > WAIT_BATCH_SIZE
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let mut ids = std::collections::HashSet::new();
        let mut visits = Vec::with_capacity(request.visits.len());
        for visit in &request.visits {
            if !pending.request.targets.contains(&visit.task_id) || !ids.insert(&visit.task_id) {
                return Err(EntryError::Rejected.rpc_error());
            }
            let after = if visit.page_token.is_empty() {
                Some(0)
            } else {
                visit.page_token.parse().ok()
            };
            visits.push((TaskId(visit.task_id.clone()), after));
        }
        let pages = self
            .lifecycle
            .read_wait_report_batch(
                &prepared_principal(pending, placement),
                &placement.seat.run,
                &visits,
                read_scope(pending, placement, &|| {
                    self.confirm_recoverable_observation(pending)
                }),
            )
            .await
            .map_err(crate::formation_reads::read_error)?;
        self.confirm_recoverable_observation(pending)
            .map_err(prepared_observation_error)?;
        let mut result = WaitReportBatch::default();
        let mut remaining = WAIT_BATCH_RESPONSE_BYTES - 6;
        for ((task, _), page) in visits.into_iter().zip(pages) {
            let task_id = task.0.clone();
            let outcome = match page {
                Ok(page) => Outcome::Page(Box::new(crate::formation_reads::report_page(
                    task, page, 0,
                )?)),
                Err(WaitReportItemError::Denied) => {
                    Outcome::Rejection(WaitReportRejection::Denied.into())
                }
                Err(WaitReportItemError::InvalidPosition) => {
                    Outcome::Rejection(WaitReportRejection::InvalidPosition.into())
                }
            };
            let mut visit = WaitReportVisitResult {
                task_id,
                outcome: Some(outcome),
                ..Default::default()
            };
            let size = wait_visit_size(&visit);
            if size > remaining {
                if result.visits.is_empty() {
                    visit.outcome =
                        Some(Outcome::Rejection(WaitReportRejection::PageTooLarge.into()));
                    if wait_visit_size(&visit) > remaining {
                        return Err(ConnectError::resource_exhausted(
                            "Wait response limit exceeded",
                        ));
                    }
                    result.visits.push(visit);
                }
                break;
            }
            remaining -= size;
            result.visits.push(visit);
        }
        Ok(result)
    }

    async fn prepared_report_page(
        &self,
        pending: &PreparedEntry,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ConnectError> {
        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        if request.run_id != placement.seat.run.0
            || !pending.request.targets.contains(&request.assignment_id)
            || !matches!(pending.request.route, Route::TaskRead | Route::TaskWait)
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let live = || self.confirm_recoverable_observation(pending);
        let response = crate::formation_reads::list_reports_with_entry(
            &self.lifecycle,
            &prepared_principal(pending, placement),
            request,
            Some(read_scope(pending, placement, &live)),
        )
        .await?;
        live().map_err(prepared_observation_error)?;
        Ok(response.body)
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
    record: RecordedMemberCommand,
) -> Result<WireResult, ConnectError> {
    let matches_target = |target: &str| {
        scope.targets.is_empty()
            || matches!(scope.targets.as_slice(), [selected] if selected == target)
    };
    match record {
        RecordedMemberCommand::Create(task) if scope.route == Route::TaskCreate => {
            let digest = Intent::TaskCreate {
                recipient: &task.member.0,
                summary: &task.summary,
                editable_paths: &task.touching,
                acceptance: &task.acceptance,
            }
            .payload_digest();
            if scope.payload_digest == digest && matches_target(&task.member.0) {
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
            short_reference: Some(target),
            outcome,
            ..
        } if scope.route == Route::MemberRebind && matches_target(&member.0) => {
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
        | LedgerError::UnsupportedSchemaVersion(_) => member_selection_no_match(),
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
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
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
        let write = transport.execute_prepared_write(
            command("owned-committed"),
            &pending,
            &proof,
            NAMED_ORIGIN,
            &credential,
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
        let write = transport.execute_prepared_write(
            command("owned-withdrawn"),
            &pending,
            &proof,
            NAMED_ORIGIN,
            &credential,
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
        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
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
        let storage = Storage::connect("sqlite://:memory:").await.unwrap();
        verify_named_task_inference(storage).await;
    }

    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL service supplied by CI"]
    async fn postgres_named_task_inference_counts_only_seats_with_open_tasks() {
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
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
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_ENTRY_LOCKS_URL").unwrap();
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
                },
                origin: NAMED_ORIGIN.into(),
                worker_digest: NAMED_CREDENTIAL,
                observation: discovery_revision(&transport.connections, &binding).unwrap(),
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
        );
        let operator = crate::workers::digest("fixture-view-revoking-operator");
        azami_storage::test_fixtures::seed_enrolled_client(
            &storage,
            "fixture-client",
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
            Some(pending_list.observation.clone())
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
            },
            origin: "https://fixture.invalid".into(),
            worker_digest: [1; 32],
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: "pane".into(),
                session_id: "fixture-session".into(),
            },
            observation: ("generation".into(), "revision".into()),
            placements: vec![],
        }
    }

    #[tokio::test]
    async fn exhausted_report_hold_slots_still_read_a_snapshot() {
        let transport = WorkerTransport::new(
            Arc::new(Storage::connect("sqlite://:memory:").await.unwrap()),
            Duration::from_secs(60),
            azami_config::ServerCredentialLifetimes::resolve(None).unwrap(),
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
        let scope = scope();
        let token = issuer
            .issue(scope.clone(), now, Duration::from_secs(30))
            .unwrap();
        let mut changed = scope.clone();
        changed.observation.0 = "new-generation".into();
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
        issuer.consume(token.expose_secret(), &scope, now).unwrap();
        issuer.issue(scope.clone(), now, lifetime).unwrap();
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
