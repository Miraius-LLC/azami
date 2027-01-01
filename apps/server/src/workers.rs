//! Authentication and RPC transport for enrolled Workers.

mod continuation;
mod direct_delivery;
mod input_expiry;
pub(crate) use input_expiry::InputExpirySweep;
mod formation_entry;
mod managed_restart;
mod rebind;
mod reconnect;
mod registry;
mod team_messages;

pub use registry::WorkerConnections;
pub(crate) use registry::{SeatingBindingRejection, TaskOfferDispatch};

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use azami_protocol::{
    MEMBER_IDENTITY_CAPABILITY, MEMBER_OBSERVATION_CHANGED, MEMBER_OBSERVATION_UNAVAILABLE,
    MEMBER_PREPARATION_EXPIRED,
    azami::v1::{
        Delivery, DiscoverMemberSeatsRequest, DiscoverMemberSeatsResponse, DiscoveredMemberSeat,
    },
};
use connectrpc::{ConnectError, ErrorDetail, ServiceStream};
use tokio::{sync::watch, time::Instant};

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
};
use azami_application::{
    DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence, RunLifecycle, RunPrincipal,
};
use azami_config::{DEFAULT_DELIVERY_DEADLINE_MS, DeliveryInputTiming, ServerCredentialLifetimes};
use azami_formation::{
    DeliveryBindEvidence, DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId,
    DeliveryInputBinding, MemberId, RoleId, Run, RunId,
};
use azami_protocol::{
    MEMBER_CREDENTIAL_CAPABILITY, MEMBER_CREDENTIAL_HEADER, MEMBER_PREPARATION_HEADER,
    PICKER_VIEW_CAPABILITY, WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_INPUT_CAPABILITY,
    WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY,
    WORKER_DELIVERY_RECEIPTS_CAPABILITY, WORKER_DELIVERY_REOFFER_CAPABILITY,
    WORKER_OBSERVATIONS_CAPABILITY,
    azami::v1::{
        BeginDeliveryInputRequest, BeginDeliveryInputResponse, BindDeliverySessionRequest,
        BindDeliverySessionResponse, ExchangeMemberCredentialRequest,
        ExchangeMemberCredentialResponse, HandshakeRejection, HandshakeRequest, HandshakeResponse,
        HandshakeService, HandshakeServiceExt, MemberCredentialBinding, MemberCredentialRevision,
        PeerCompatibility, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
        RecordDeliveryReceiptResponse, ReportDeliveryDeferralRequest,
        ReportDeliveryDeferralResponse, ReportObservationsRequest, ReportObservationsResponse,
        SubscribeDeliveriesRequest, WorkerConnection, WorkerHeartbeatRequest,
        WorkerHeartbeatResponse, WorkerService, WorkerServiceExt, handshake_rejection,
        handshake_response,
    },
};
use azami_storage::{LedgerError, ObservedWindowRebind, Storage};
use connectrpc::{Encodable, RequestContext, Response, ServiceRequest, ServiceResult};
use secrecy::{ExposeSecret as _, SecretString};
use sha2::{Digest as _, Sha256};

use crate::{
    ServerPhase,
    observations::{ObservationProjection, WindowLossSeatRead},
    worker_access::{
        MemberBinding, MemberCredentials, PendingMemberCredential, PreparationRejection,
    },
};

#[derive(Clone)]
pub(crate) struct RequestOrigin(pub(crate) String);

pub(crate) mod code_enrollment;

#[derive(Debug)]
pub(crate) enum MemberAuthFailure {
    Rejected,
    RunEnded,
}

impl MemberAuthFailure {
    pub(crate) fn rpc_error(self) -> ConnectError {
        match self {
            Self::Rejected => ConnectError::unauthenticated("Caller credential rejected"),
            Self::RunEnded => {
                ConnectError::unauthenticated("run_ended").with_detail(ErrorDetail::from_message(
                    "azami.v1.MemberRunEnded",
                    &azami_protocol::azami::v1::MemberRunEnded::default(),
                ))
            }
        }
    }

    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::Rejected | Self::RunEnded => StatusCode::UNAUTHORIZED,
        }
    }
}

#[cfg_attr(test, derive(Clone))]
struct MemberSeatSnapshot {
    binding: MemberBinding,
    role: RoleId,
    ended: bool,
    run: Run,
    sequence: i64,
}

impl MemberSeatSnapshot {
    fn eligible_binding(
        run: &Run,
        member: &MemberId,
        placement_event: &str,
    ) -> Option<MemberBinding> {
        MemberBinding::from_run(run, member, placement_event)
            .or_else(|| MemberBinding::ended_coordinator(run, member, placement_event))
    }

    fn matches(run: &Run, binding: &MemberBinding, role: &RoleId, ended: bool) -> bool {
        let member = MemberId(binding.member_id.clone());
        run.is_ended() == ended
            && run.member_role(&member) == Some(role)
            && Self::eligible_binding(run, &member, &binding.placement_event).as_ref()
                == Some(binding)
    }
}

#[cfg(test)]
type WindowNoticeGate =
    tokio::sync::mpsc::UnboundedSender<(String, tokio::sync::oneshot::Sender<()>)>;

#[cfg(test)]
type WindowNoticeReadPause = tokio::sync::oneshot::Sender<(
    tokio::sync::oneshot::Sender<()>,
    tokio::sync::oneshot::Receiver<()>,
)>;

/// Handles the authenticated Worker protocol and its durable enrollment boundary.
pub(crate) struct WorkerTransport {
    pub(crate) formation_notice_renderer: Option<crate::FormationNoticeRenderer>,
    storage: Arc<Storage>,
    pub(crate) connections: Arc<WorkerConnections>,
    pub(crate) lifecycle: Arc<RunLifecycle>,
    members: Mutex<MemberCredentials>,
    formation_preparations: Mutex<formation_entry::FormationPreparations>,
    #[cfg(test)]
    before_owned_task_list_release: Mutex<Option<formation_entry::OwnedTaskListReleasePause>>,
    #[cfg(test)]
    before_message_observation_recheck: Mutex<Option<fn(&WorkerConnections)>>,
    #[cfg(test)]
    fail_next_direct_claim: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(test)]
    codex_heartbeat_reads: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    window_seating_reads: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    window_follow_reads: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    before_window_notice_write: Mutex<Option<WindowNoticeGate>>,
    #[cfg(test)]
    before_window_notice_read: Mutex<Option<WindowNoticeGate>>,
    #[cfg(test)]
    after_window_notice_read: Mutex<Option<WindowNoticeReadPause>>,
    direct_dispatch: Arc<direct_delivery::DirectDispatchState>,
    managed_launches: Mutex<managed_restart::ManagedLaunches>,
    lifetimes: ServerCredentialLifetimes,
    delivery_input_timing: DeliveryInputTiming,
    hashes: crate::config::TokenHashes,
    code_enrollment_key: Option<crate::config::TokenHash>,
    pub(crate) local_enrollment_authority: Option<crate::config::TokenHash>,
    enrollment_origin: Option<String>,
    pub(crate) enrollment_recovery_required: bool,
    admission: Arc<tokio::sync::Mutex<()>>,
    server_phase: Option<tokio::sync::watch::Receiver<crate::ServerPhase>>,
    report_header: Option<crate::ReportHeaderRenderer>,
    window_task_notice_renderer: Option<crate::WindowTaskNoticeRenderer>,
}

impl WorkerTransport {
    pub(crate) async fn remember_seating_windows(
        &self,
        team: &RunId,
        windows: &[(MemberId, String, String)],
    ) {
        if let Err(error) = self.storage.remember_seating_windows(team, windows).await {
            tracing::warn!(%error, "Could not record verified seating windows");
        }
    }

    pub(crate) fn new(
        storage: Arc<Storage>,
        lease_timeout: Duration,
        lifetimes: ServerCredentialLifetimes,
        hashes: crate::config::TokenHashes,
    ) -> Self {
        Self {
            formation_notice_renderer: None,
            lifecycle: Arc::new(RunLifecycle::new(Arc::clone(&storage))),
            storage,
            connections: Arc::new(WorkerConnections::new(lease_timeout)),
            members: Mutex::default(),
            formation_preparations: Mutex::default(),
            #[cfg(test)]
            before_owned_task_list_release: Mutex::default(),
            #[cfg(test)]
            before_message_observation_recheck: Mutex::default(),
            #[cfg(test)]
            fail_next_direct_claim: Arc::default(),
            #[cfg(test)]
            codex_heartbeat_reads: Default::default(),
            #[cfg(test)]
            window_seating_reads: Default::default(),
            #[cfg(test)]
            window_follow_reads: Default::default(),
            #[cfg(test)]
            before_window_notice_write: Mutex::default(),
            #[cfg(test)]
            before_window_notice_read: Mutex::default(),
            #[cfg(test)]
            after_window_notice_read: Mutex::default(),
            direct_dispatch: Arc::default(),
            managed_launches: Mutex::default(),
            lifetimes,
            delivery_input_timing: DeliveryInputTiming::default(),
            hashes,
            code_enrollment_key: None,
            local_enrollment_authority: None,
            enrollment_origin: None,
            enrollment_recovery_required: false,
            admission: Arc::new(tokio::sync::Mutex::new(())),
            server_phase: None,
            report_header: None,
            window_task_notice_renderer: None,
        }
    }

    pub(crate) fn with_formation_notice_renderer(
        mut self,
        renderer: Option<crate::FormationNoticeRenderer>,
    ) -> Self {
        self.formation_notice_renderer = renderer;
        self
    }

    pub(crate) fn with_report_header(
        mut self,
        renderer: Option<crate::ReportHeaderRenderer>,
    ) -> Self {
        self.report_header = renderer;
        self
    }

    pub(crate) fn with_window_task_notice_renderer(
        mut self,
        renderer: Option<crate::WindowTaskNoticeRenderer>,
    ) -> Self {
        self.window_task_notice_renderer = renderer;
        self
    }

    pub(crate) fn with_formation_entry_capacity(
        mut self,
        capacity: Option<std::num::NonZeroUsize>,
    ) -> Self {
        if let Some(capacity) = capacity {
            self.formation_preparations =
                Mutex::new(formation_entry::FormationPreparations::new(capacity.get()));
        }
        self
    }

    pub(crate) fn with_server_phase(
        mut self,
        phase: tokio::sync::watch::Receiver<crate::ServerPhase>,
    ) -> Self {
        self.server_phase = Some(phase);
        self
    }

    fn worker_connection_phase(&self) -> Result<Option<watch::Ref<'_, ServerPhase>>, ConnectError> {
        // Keep the guard through publication so Quiescing cannot race it.
        let phase = self.server_phase.as_ref().map(watch::Receiver::borrow);
        match phase.as_deref() {
            None | Some(ServerPhase::Ready) => Ok(phase),
            _ => Err(ConnectError::unavailable(
                azami_protocol::LEDGER_READER_UNAVAILABLE,
            )),
        }
    }

    fn subscribe_node_deliveries(
        &self,
        node: &str,
        generation: &str,
        credential: (&str, [u8; 32]),
        admission_wait: Duration,
    ) -> Result<ServiceStream<Delivery>, ConnectError> {
        let subscription = {
            let _ready = self.worker_connection_phase()?;
            self.connections.subscribe(node, generation)?
        };
        use futures_util::StreamExt as _;

        let mut recovery = self.connections.recover_deliveries(
            Arc::clone(&self.storage),
            Arc::clone(&self.lifecycle),
            node.to_owned(),
            generation.to_owned(),
            (credential.0.to_owned(), credential.1),
            admission_wait,
        );
        // A recovery reservation can hold the Ledger writer across an await.
        // The Worker pauses subscription reads while settling an overflow report,
        // which also needs the writer. Finish the reservation independently of
        // the next stream poll so the report can acquire the writer on either backend.
        // Start on demand and buffer at most one recovery offer.
        let (offers, receive) = tokio::sync::mpsc::channel(1);
        let start = Arc::new(tokio::sync::Notify::new());
        let demand = Arc::clone(&start);
        tokio::spawn(async move {
            tokio::select! {
                () = offers.closed() => return,
                () = start.notified() => {}
            }
            while let Ok(slot) = offers.reserve().await {
                let next = tokio::select! {
                    () = offers.closed() => return,
                    next = recovery.next() => next,
                };
                let Some(offer) = next else { return };
                slot.send(offer);
            }
        });
        let recovery = futures_util::stream::unfold(
            (receive, Some(demand)),
            |(mut receive, demand)| async move {
                if let Some(demand) = demand {
                    demand.notify_one();
                }
                receive.recv().await.map(|offer| (offer, (receive, None)))
            },
        );
        let connections = Arc::clone(&self.connections);
        let (node, generation) = (node.to_owned(), generation.to_owned());
        let recovery = recovery.inspect(move |offer| {
            if let Ok(offer) = offer {
                connections.finish_task_publication(
                    &node,
                    &generation,
                    &DeliveryId(offer.delivery_id.clone()),
                );
            }
        });
        let stream = futures_util::stream::select(subscription, Box::pin(recovery));
        if let Some(mut phase) = self.server_phase.clone() {
            // A normal stream end lets existing Workers reconnect before
            // the HTTP drain deadline can truncate the response body.
            let draining = async move {
                let _ = phase
                    .wait_for(|phase| *phase == crate::ServerPhase::Draining)
                    .await;
            };
            Ok(Box::pin(stream.take_until(draining)))
        } else {
            Ok(Box::pin(stream))
        }
    }

    pub(crate) fn with_delivery_input_timing(mut self, timing: DeliveryInputTiming) -> Self {
        self.delivery_input_timing = timing;
        self
    }

    pub(crate) fn with_code_enrollment(
        mut self,
        key: Option<crate::config::TokenHash>,
        recovery: bool,
    ) -> Self {
        self.code_enrollment_key = key;
        self.enrollment_recovery_required = recovery;
        self
    }

    pub(crate) fn with_local_enrollment_authority(
        mut self,
        admin: Option<&crate::config::EnrollmentAdmin>,
    ) -> Self {
        self.local_enrollment_authority = admin.map(|admin| admin.bootstrap);
        self.enrollment_origin = admin.map(|admin| admin.origin.clone());
        self
    }

    pub(crate) async fn context_principal(
        &self,
        headers: &HeaderMap,
        allow_ended: bool,
    ) -> Result<RunPrincipal, MemberAuthFailure> {
        match self.authenticate_member(headers, allow_ended).await {
            Err(MemberAuthFailure::Rejected) => crate::bearer_principal(self.hashes, headers)
                .map_err(|_| MemberAuthFailure::Rejected),
            outcome => outcome,
        }
    }

    pub(crate) fn router(self: Arc<Self>, tls: bool) -> Router {
        let service = HandshakeServiceExt::register(Arc::clone(&self), connectrpc::Router::new());
        let service = WorkerServiceExt::register(Arc::clone(&self), service);
        let service = azami_protocol::azami::v1::DirectDeliveryServiceExt::register(
            Arc::clone(&self),
            service,
        );
        let enable_codes = tls && self.code_enrollment_key.is_some();
        let service = if enable_codes {
            azami_protocol::azami::v1::CodeEnrollmentServiceExt::register(
                Arc::clone(&self),
                service,
            )
        } else {
            service
        }
        .into_axum_service();
        let router =
            Router::new().route_service("/azami.v1.HandshakeService/Handshake", service.clone());
        let router = if enable_codes {
            router.route_service("/azami.v1.CodeEnrollmentService/{method}", service.clone())
        } else {
            router
        };
        with_request_origin(
            router
                .route_service("/azami.v1.DirectDeliveryService/{method}", service.clone())
                .route_service("/azami.v1.WorkerService/{method}", service)
                .layer(axum::Extension(self)),
            tls,
        )
    }

    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    pub(crate) async fn revoke_worker_locally(
        &self,
        origin: &str,
        node: &str,
        authority: &[u8; 32],
    ) -> Result<Option<azami_storage::NodeRevocation>, azami_storage::LedgerError> {
        let _admission = self.admission.lock().await;
        let changed = self
            .storage
            .revoke_worker_as_bootstrap(node, origin, authority)
            .await?;
        if changed.is_some() {
            let _observations = self.connections.create_observations.write().await;
            let gate = self.connections.authorization_gate(node);
            let _gate = gate.lock().await;
            self.connections.revoke(node);
        }
        Ok(changed)
    }

    async fn authenticate(&self, ctx: &RequestContext) -> Result<String, ConnectError> {
        let (origin, credential) = request_credential(ctx)?;
        self.authenticate_credential(origin, &credential).await
    }

    async fn authenticate_credential(
        &self,
        origin: &str,
        digest: &[u8; 32],
    ) -> Result<String, ConnectError> {
        self.storage
            .authenticate_worker(origin, digest)
            .await
            .map_err(|_| registry_unavailable())?
            .ok_or_else(|| ConnectError::unauthenticated("Worker credential rejected"))
    }

    async fn current_member_seat(
        &self,
        node: &str,
        binding: MemberCredentialBinding,
    ) -> Result<MemberSeatSnapshot, ConnectError> {
        let member = MemberId(binding.member_id);
        let (run, sequence, placement_event) = self
            .storage
            .read_member_placement_snapshot(&RunId(binding.run_id), &member)
            .await
            .map_err(|_| registry_unavailable())?
            .ok_or_else(member_binding_rejected)?;
        let binding = MemberSeatSnapshot::eligible_binding(&run, &member, &placement_event)
            .filter(|seat| {
                seat.node_id == node
                    && seat.pane_id == binding.pane_id
                    && seat.session_id == binding.session_id
            })
            .ok_or_else(member_binding_rejected)?;
        let role = run
            .member_role(&member)
            .cloned()
            .ok_or_else(member_binding_rejected)?;
        Ok(MemberSeatSnapshot {
            binding,
            role,
            ended: run.is_ended(),
            run,
            sequence,
        })
    }

    async fn with_current_member_seat<T>(
        &self,
        (origin, digest): (&str, [u8; 32]),
        snapshot: MemberSeatSnapshot,
        operation: impl FnOnce(&MemberBinding, &str, &ObservationProjection) -> Result<T, ConnectError>
        + Send,
    ) -> Result<T, ConnectError> {
        let seat = &snapshot.binding;
        let member = MemberId(seat.member_id.clone());
        self.storage
            .with_member_credential_snapshot(
                (
                    snapshot.run,
                    snapshot.sequence,
                    (&member, &seat.placement_event),
                ),
                &seat.node_id,
                origin,
                &digest,
                |current| {
                    MemberSeatSnapshot::matches(current, seat, &snapshot.role, snapshot.ended)
                },
                || {
                    let observation_unavailable =
                        || ConnectError::unavailable(MEMBER_OBSERVATION_UNAVAILABLE);
                    self.connections
                        .with_active_projection(&seat.node_id, |generation, projection| {
                            if !projection.is_current() {
                                return Err(observation_unavailable());
                            }
                            operation(seat, generation, projection)
                        })
                        .ok_or_else(observation_unavailable)?
                },
            )
            .await
            .map_err(|error| match error {
                LedgerError::WorkerCredentialRejected => {
                    ConnectError::unauthenticated("Worker credential rejected")
                }
                LedgerError::SeatBindingChanged => {
                    ConnectError::permission_denied(MEMBER_OBSERVATION_CHANGED)
                }
                _ => registry_unavailable(),
            })?
    }

    #[tracing::instrument(name = "member_entry_auth", level = "trace", skip_all)]
    pub(crate) async fn authenticate_member(
        &self,
        headers: &HeaderMap,
        allow_ended_coordinator: bool,
    ) -> Result<RunPrincipal, MemberAuthFailure> {
        let token = crate::bearer_token(headers)
            .map(SecretString::from)
            .ok_or(MemberAuthFailure::Rejected)?;
        let binding = self
            .members
            .lock()
            .expect("Member credentials mutex")
            .binding(&token, std::time::Instant::now())
            .ok_or(MemberAuthFailure::Rejected)?;
        let run_id = RunId(binding.run_id);
        let member = MemberId(binding.member_id);
        let (run, _, placement_event) = self
            .storage
            .read_member_placement_snapshot(&run_id, &member)
            .await
            .map_err(|_| MemberAuthFailure::Rejected)?
            .ok_or(MemberAuthFailure::Rejected)?;
        let seat = MemberBinding::occupant_binding(&run, &member, &placement_event)
            .ok_or(MemberAuthFailure::Rejected)?;
        if !self.member_credential_is_current(&token, &seat) {
            return Err(MemberAuthFailure::Rejected);
        }
        if run.is_ended()
            && (!allow_ended_coordinator
                || MemberBinding::ended_coordinator(&run, &member, &placement_event).is_none())
        {
            return Err(MemberAuthFailure::RunEnded);
        }
        let role = run
            .member_role(&member)
            .cloned()
            .ok_or(MemberAuthFailure::Rejected)?;
        let binding = run
            .seat_binding(&member)
            .cloned()
            .ok_or(MemberAuthFailure::Rejected)?;
        Ok(RunPrincipal::Member {
            run: run_id,
            member,
            role,
            binding,
            placement_event: Some(placement_event),
        })
    }

    pub(crate) fn recheck_member_credential(
        &self,
        headers: &HeaderMap,
        seat: &MemberBinding,
    ) -> bool {
        crate::bearer_token(headers).is_some_and(|token| {
            self.member_credential_is_current(&SecretString::from(token), seat)
        })
    }

    pub(crate) fn member_worker_credential<'a>(
        &self,
        context: &'a RequestContext,
    ) -> Result<(&'a str, crate::config::TokenHash), ConnectError> {
        let rejected = || MemberAuthFailure::Rejected.rpc_error();
        let origin = &context
            .extensions()
            .get::<RequestOrigin>()
            .ok_or_else(rejected)?
            .0;
        let token = crate::bearer_token(context.headers()).ok_or_else(rejected)?;
        let digest = self
            .members
            .lock()
            .expect("Member credentials mutex")
            .worker_digest(token, origin, std::time::Instant::now())
            .ok_or_else(rejected)?;
        Ok((origin.as_str(), digest))
    }

    fn member_credential_is_current(&self, token: &SecretString, seat: &MemberBinding) -> bool {
        self.connections
            .with_active_projection(&seat.node_id, |_, projection| {
                self.members
                    .lock()
                    .expect("Member credentials mutex")
                    .authenticate(token, seat, projection, std::time::Instant::now())
            })
            == Some(true)
    }
}

fn discovery_revision(
    connections: &WorkerConnections,
    binding: &azami_formation::SeatBinding,
) -> Option<(String, String)> {
    connections
        .with_active_projection(&binding.node_id, |generation, projection| {
            projection
                .current_binding_revision(&binding.node_id, &binding.pane_id, &binding.session_id)
                .map(|revision| (generation.to_owned(), revision.opaque_token()))
        })
        .flatten()
}

pub(crate) fn caller_seating_proof(
    expected: &str,
    observed: Option<&str>,
    seatable: bool,
) -> Result<Option<bool>, ConnectError> {
    match observed {
        None => Ok(None),
        Some(session) if session == expected => Ok(Some(seatable)),
        Some(_) => Err(member_binding_rejected()),
    }
}

fn member_binding_rejected() -> ConnectError {
    ConnectError::permission_denied("Member binding is no longer current")
}

fn worker_peer(
    member_credentials_supported: bool,
    delivery_receipts_supported: bool,
) -> PeerCompatibility {
    let mut capabilities = vec![
        WORKER_CONNECTION_CAPABILITY.to_owned(),
        WORKER_OBSERVATIONS_CAPABILITY.to_owned(),
        azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY.to_owned(),
        azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY.to_owned(),
        azami_protocol::WORKER_OBSERVATION_CONTINUITY_CAPABILITY.to_owned(),
        PICKER_VIEW_CAPABILITY.to_owned(),
        azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY.to_owned(),
        azami_protocol::WORKER_ENROLLMENT_INSPECTION_CAPABILITY.to_owned(),
        azami_protocol::RUN_MEMBER_STATUS_CAPABILITY.to_owned(),
    ];
    if member_credentials_supported {
        capabilities.push(azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CODEX_AWAITING_PICKUP_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_FIRST_INPUT_CAPABILITY.to_owned());
        capabilities.push(MEMBER_CREDENTIAL_CAPABILITY.to_owned());
        capabilities.push(MEMBER_IDENTITY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::FORMATION_ENTRY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::EXACT_MESSAGE_RECIPIENT_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::ACTIVE_TEAM_DIRECTORY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::ROLE_ADDITION_CAPABILITY.to_owned());
    }
    if delivery_receipts_supported {
        capabilities.push(WORKER_DELIVERY_RECEIPTS_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_LATE_RECEIPTS_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_OFFERS_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_OWNED_MESSAGE_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_INPUT_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CONTINUATION_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_REOFFER_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_RETIREMENT_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY.to_owned());
    }
    PeerCompatibility {
        version: 1,
        minimum_supported_version: 1,
        capabilities,
        ..PeerCompatibility::default()
    }
}

impl HandshakeService for WorkerTransport {
    async fn handshake<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, HandshakeRequest>,
    ) -> ServiceResult<impl Encodable<HandshakeResponse> + Send + use<'a>> {
        let request = request.to_owned_message();
        let offered = request.peer.into_option().unwrap_or_default();
        let mut peer = worker_peer(
            self.storage.supports_member_credentials(),
            self.storage.supports_delivery_receipts(),
        );
        if self.code_enrollment_key.is_some()
            && ctx
                .extensions()
                .get::<RequestOrigin>()
                .is_some_and(|origin| origin.0.starts_with("https://"))
        {
            peer.capabilities
                .push(azami_protocol::CODE_ENROLLMENT_CAPABILITY.into());
        }
        if request.worker.as_option().is_none() {
            if offered.capabilities.iter().any(|capability| {
                capability == MEMBER_CREDENTIAL_CAPABILITY
                    || capability == MEMBER_IDENTITY_CAPABILITY
                    || capability == azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY
                    || capability == azami_protocol::WORKER_ENROLLMENT_INSPECTION_CAPABILITY
            }) {
                self.authenticate(&ctx).await?;
            } else if !offered
                .capabilities
                .iter()
                .any(|capability| capability == azami_protocol::CODE_ENROLLMENT_CAPABILITY)
            {
                // Negotiation carries no Run data. The ReadRunStatus route
                // alone can use an ended coordinator credential afterward.
                self.context_principal(ctx.headers(), true)
                    .await
                    .map_err(MemberAuthFailure::rpc_error)?;
            }
        }
        let rejection = |code: handshake_rejection::Code, next_command: &str| {
            Response::new(HandshakeResponse {
                peer: peer.clone().into(),
                outcome: Some(handshake_response::Outcome::Rejection(Box::new(
                    HandshakeRejection {
                        code: code.into(),
                        next_command: next_command.to_owned(),
                        ..HandshakeRejection::default()
                    },
                ))),
                ..HandshakeResponse::default()
            })
        };
        use handshake_rejection::Code;
        if offered.minimum_supported_version == 0
            || offered.minimum_supported_version > offered.version
        {
            return Ok(rejection(Code::InvalidVersionRange, "azami --version"));
        }
        if offered.minimum_supported_version > peer.version {
            return Ok(rejection(Code::IncompatibleVersion, "azami update"));
        }
        let mut response = HandshakeResponse {
            peer: peer.clone().into(),
            outcome: Some(handshake_response::Outcome::NegotiatedVersion(peer.version)),
            ..HandshakeResponse::default()
        };
        if let Some(worker) = request.worker.into_option() {
            let _admission = self.admission.lock().await;
            let (origin, credential) = request_credential(&ctx)?;
            let node_id = self.authenticate_credential(origin, &credential).await?;
            let heartbeat = Duration::from_millis(worker.heartbeat_interval_ms);
            if !offered
                .capabilities
                .iter()
                .any(|capability| capability == WORKER_CONNECTION_CAPABILITY)
            {
                return Ok(rejection(Code::IncompatibleVersion, "azami update"));
            }
            if heartbeat.is_zero() || heartbeat >= self.connections.lease_timeout {
                return Ok(rejection(
                    Code::InvalidWorkerHeartbeatInterval,
                    "azami config show",
                ));
            }
            let mut capabilities = offered.capabilities;
            if !azami_protocol::WORKER_NATIVE_INPUT_CAPABILITIES
                .iter()
                .all(|required| {
                    peer.capabilities
                        .iter()
                        .any(|supported| supported == required)
                })
            {
                capabilities.retain(|capability| capability != WORKER_DELIVERY_INPUT_CAPABILITY);
            }
            let generation = random_identifier()?;
            let _observations = self.connections.create_observations.write().await;
            let gate = self.connections.authorization_gate(&node_id);
            let guard = gate.lock().await;
            let _ready = self.worker_connection_phase()?;
            WorkerConnections::validate_worker_capabilities(&capabilities)?;
            self.connections.connect_generation(
                &node_id,
                &generation,
                Some((origin.to_owned(), credential)),
                worker.resources.into_option().unwrap_or_default(),
                capabilities,
            );
            drop(_ready);
            drop(guard);
            drop(_observations);
            drop(_admission);

            if let Some(name) = worker
                .display_name
                .filter(|name| azami_config::valid_worker_display_name(name))
                && self
                    .storage
                    .set_worker_display_name(
                        &node_id,
                        origin,
                        &credential,
                        (!name.is_empty()).then_some(name.as_str()),
                    )
                    .await
                    .is_err()
            {
                tracing::warn!(event = "worker_display_name_write_unavailable");
            }
            let terminal_placements = if worker.recover_ended_terminals {
                self.storage
                    .observed_window_seats(&node_id)
                    .await
                    .unwrap_or_else(|error| {
                        tracing::warn!(%error, "Could not read terminal placements");
                        Vec::new()
                    })
                    .into_iter()
                    .filter(|(_, window, _)| window.starts_with("tty::"))
                    .map(|(pane_id, window_id, session_id)| {
                        azami_protocol::azami::v1::ContinuationBinding {
                            pane_id,
                            window_id,
                            session_id,
                            ..Default::default()
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            response.worker = WorkerConnection {
                node_id,
                generation,
                terminal_placements,
                ..WorkerConnection::default()
            }
            .into();
        }
        Response::ok(response)
    }
}

impl WorkerService for WorkerTransport {
    async fn watch_managed_claude(
        &self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::ReportManagedClaudeRequest>,
    ) -> ServiceResult<
        ServiceStream<
            impl Encodable<azami_protocol::azami::v1::ManagedRestartStatus> + Send + use<>,
        >,
    > {
        WorkerTransport::watch_managed_claude(self, ctx, request.to_owned_message()).await
    }

    async fn report_managed_claude<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::ReportManagedClaudeRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::ManagedRestartStatus> + Send + use<'a>,
    > {
        WorkerTransport::report_managed_claude(self, ctx, request.to_owned_message())
            .await
            .map(Response::new)
    }

    async fn prepare_formation_entry<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::PrepareFormationEntryRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::PrepareFormationEntryResponse> + Send + use<'a>,
    > {
        WorkerTransport::prepare_formation_entry(self, ctx, request).await
    }

    async fn execute_formation_entry<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::ExecuteFormationEntryRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::ExecuteFormationEntryResponse> + Send + use<'a>,
    > {
        WorkerTransport::execute_formation_entry(self, ctx, request).await
    }

    async fn inspect_worker_enrollment<'a>(
        &'a self,
        ctx: RequestContext,
        _: ServiceRequest<'_, azami_protocol::azami::v1::InspectWorkerEnrollmentRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::InspectWorkerEnrollmentResponse> + Send + use<'a>,
    > {
        use azami_protocol::azami::v1::{InspectWorkerEnrollmentResponse, WorkerEnrollmentTeam};

        let node_id = self.authenticate(&ctx).await?;
        let teams = self
            .storage
            .worker_enrollment_teams(&node_id)
            .await
            .map_err(|_| registry_unavailable())?
            .into_iter()
            .map(|(run_id, seat_count)| WorkerEnrollmentTeam {
                run_id,
                seat_count,
                ..Default::default()
            })
            .collect();
        Ok(Response::new(InspectWorkerEnrollmentResponse {
            node_id,
            teams,
            ..Default::default()
        })
        .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
    }

    async fn subscribe_deliveries(
        &self,
        ctx: RequestContext,
        request: ServiceRequest<'_, SubscribeDeliveriesRequest>,
    ) -> ServiceResult<ServiceStream<impl Encodable<Delivery> + Send + use<>>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        let generation = request
            .connection_generation
            .as_deref()
            .ok_or_else(|| ConnectError::failed_precondition("Worker handshake required"))?;
        let capabilities = self.connections.capabilities(&node, generation)?;
        let has = |needed: &str| capabilities.iter().any(|capability| capability == needed);
        let refresh_owned = has(azami_protocol::WORKER_OWNED_DELIVERY_CAPABILITY);
        let (lease_ms, grace_ms) = self.delivery_input_timing.millis();
        // A Worker may already have a Delivery in progress when recovery offers
        // arrive. This wait assumes the default Worker deadline and adds the
        // admission lease and settlement grace. The server does not know the
        // connected Worker's configured deadline.
        let recovery_wait = Duration::from_millis(DEFAULT_DELIVERY_DEADLINE_MS.get())
            + Duration::from_millis((lease_ms + grace_ms).unsigned_abs());
        let subscription =
            self.subscribe_node_deliveries(&node, generation, (origin, digest), recovery_wait)?;
        drop(_admission);
        if refresh_owned {
            self.connections
                .refresh_owned_delivery_events(&self.storage)
                .await
                .map_err(|error| delivery_receipt_error(error.into()))?;
        }
        if has(azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY) {
            if let Some(windows) = self.connections.direct_windows(&node) {
                let dispatcher = self.direct_dispatcher();
                let seats = if windows.is_empty() {
                    None
                } else {
                    dispatcher.observation_seats(&node).await
                };
                for (pane, window) in &windows {
                    let work = seats.as_ref().map(|seats| {
                        direct_delivery::ObservedWindowWork::for_window(
                            seats.get(pane).map_or(&[], Vec::as_slice),
                            window,
                        )
                    });
                    dispatcher
                        .complete_observed_window(
                            &node,
                            generation,
                            pane,
                            window,
                            (origin, &digest),
                            work,
                        )
                        .await;
                }
            }
            self.push_direct_node(&node, None).await;
        }
        tracing::info!(event = "worker_connected", node_id = %node, connection_generation = %generation);
        Response::ok(subscription)
    }

    async fn worker_heartbeat<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, WorkerHeartbeatRequest>,
    ) -> ServiceResult<impl Encodable<WorkerHeartbeatResponse> + Send + use<'a>> {
        let admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let generation = request.to_owned_message().connection_generation;
        self.connections.renew(&node, &generation)?;
        let notice_transport = ctx
            .extensions()
            .get::<Arc<WorkerTransport>>()
            .filter(|transport| transport.window_task_notice_renderer.is_some())
            .and_then(|transport| {
                let (sequence, revision) = self
                    .connections
                    .with_active_projection(&node, |current, projection| {
                        if current == generation {
                            let sequence = projection.native_loss_retry_sequence()?;
                            Some((sequence, projection.window_loss_revision()))
                        } else {
                            None
                        }
                    })
                    .flatten()?;
                Some((transport, sequence, revision))
            });
        drop(admission);
        if let Some((transport, sequence, revision)) = notice_transport {
            let (transport, node, generation) =
                (Arc::clone(transport), node.clone(), generation.clone());
            tokio::spawn(async move {
                #[cfg(test)]
                {
                    let pause = transport.before_window_notice_read.lock().unwrap().clone();
                    if let Some(pause) = pause {
                        let (release, wait) = tokio::sync::oneshot::channel();
                        if pause.send((node.clone(), release)).is_ok() {
                            let _ = wait.await;
                        }
                    }
                }
                match transport.storage.seated_window_ids(&node).await {
                    Ok(seated) => {
                        #[cfg(test)]
                        let finished = {
                            let pause = transport.after_window_notice_read.lock().unwrap().take();
                            if let Some(pause) = pause {
                                let (release, wait) = tokio::sync::oneshot::channel();
                                let (finished, completed) = tokio::sync::oneshot::channel();
                                if pause.send((release, completed)).is_ok() {
                                    let _ = wait.await;
                                }
                                Some(finished)
                            } else {
                                None
                            }
                        };
                        if let Some((sequence, windows)) =
                            transport.connections.retry_native_window_losses(
                                &node,
                                &generation,
                                sequence,
                                WindowLossSeatRead::Read {
                                    revision,
                                    windows: &seated,
                                },
                            )
                        {
                            transport
                                .notice_lost_windows(&node, &generation, sequence, windows)
                                .await;
                        }
                        #[cfg(test)]
                        if let Some(finished) = finished {
                            let _ = finished.send(());
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Could not retry seated window loss checks")
                    }
                }
            });
        }
        // A ReportObservations RPC can be dropped after publishing the view
        // but before its seat writes finish. Check the current view even when
        // the next observation is identical.
        let (changed_panes, rebinds) = self
            .retry_window_sessions(&node, &generation, (origin, &digest))
            .await;
        self.maintain_direct_offers(&node, &generation).await;
        let recover_first_input = self.connections.supports_first_input(&node, &generation)
            && self
                .connections
                .direct_windows(&node)
                .is_some_and(|windows| {
                    windows
                        .values()
                        .any(|window| window.window_id.is_some() && window.permits_first_input)
                });
        self.queue_observed_direct_dispatch(
            &node,
            &generation,
            recover_first_input,
            &changed_panes,
            rebinds,
        );
        Response::ok(WorkerHeartbeatResponse::default())
    }

    async fn retire_worker_generation<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::RetireWorkerGenerationRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::RetireWorkerGenerationResponse> + Send + use<'a>,
    > {
        use azami_protocol::azami::v1::{
            RetireWorkerGenerationResponse, worker_retirement::Action,
        };
        let request = request.to_owned_message();
        let generation = &request.connection_generation;
        let retirement = request
            .retirement
            .into_option()
            .ok_or_else(|| ConnectError::invalid_argument("invalid_arguments"))?;
        // A reservation audit takes the ledger writer fence. Do not hold
        // the shared Worker admission lock across that work.
        let node = self.authenticate(&ctx).await?;
        let transition = &retirement.transition_id;
        let action = retirement
            .action
            .as_known()
            .ok_or_else(|| ConnectError::invalid_argument("invalid_arguments"))?;
        if transition.is_empty()
            || transition.len() > 128
            || !transition
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || action == Action::Unspecified
        {
            return Err(ConnectError::invalid_argument("invalid_arguments"));
        }
        if action == Action::Check {
            self.connections
                .require_retirement_capability(&node, generation)?;
            if !self
                .storage
                .delivery_reoffer_event_active()
                .await
                .map_err(|_| ConnectError::unavailable("worker_retirement_audit_failed"))?
            {
                return Err(ConnectError::failed_precondition(
                    "worker_retirement_unsupported",
                ));
            }
        } else if action == Action::Seal {
            self.connections
                .check_retirement_pause(&node, generation, transition)
                .map_err(|_| ConnectError::failed_precondition("worker_retirement_stale"))?;
            let ready = self
                .storage
                .delivery_retirement_ready(&node, generation, || {
                    self.connections
                        .update_retirement(&node, generation, transition, Action::Seal)
                        .map_err(|_| LedgerError::WorkerDeliveryConnectionExpired)
                })
                .await
                .map_err(|error| match error {
                    LedgerError::EventKindUnavailable => {
                        ConnectError::failed_precondition("worker_retirement_unsupported")
                    }
                    LedgerError::WorkerDeliveryConnectionExpired => {
                        ConnectError::failed_precondition("worker_retirement_stale")
                    }
                    _ => ConnectError::unavailable("worker_retirement_audit_failed"),
                })?;
            if !ready {
                return Err(ConnectError::failed_precondition(
                    "worker_retirement_pending",
                ));
            }
        } else {
            self.connections
                .update_retirement(&node, generation, transition, action)?;
        }
        self.connections.renew(&node, generation)?;
        Response::ok(RetireWorkerGenerationResponse {
            retirement: retirement.into(),
            ..Default::default()
        })
    }

    async fn discover_member_seats<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, DiscoverMemberSeatsRequest>,
    ) -> ServiceResult<impl Encodable<DiscoverMemberSeatsResponse> + Send + use<'a>> {
        let node = self.authenticate(&ctx).await?;
        let request = request.to_owned_message();
        let binding = azami_formation::SeatBinding {
            window_id: None,
            node_id: node.clone(),
            pane_id: request.pane_id,
            session_id: request.session_id,
        };
        let initial = self.formation_observation(&binding)?;
        let (origin, digest) = request_credential(&ctx)?;
        let mut observed = None;
        let seats = self
            .lifecycle
            .discover_member_seats(&binding, origin, &digest, || {
                observed = Some(self.formation_observation(&binding));
                Ok(())
            })
            .await
            .map_err(|error| match error {
                LedgerError::WorkerCredentialRejected => {
                    ConnectError::unauthenticated("Worker credential rejected")
                }
                LedgerError::SeatBindingChanged => {
                    ConnectError::permission_denied(MEMBER_OBSERVATION_CHANGED)
                }
                _ => registry_unavailable(),
            })?;
        let current = observed.expect("the Ledger checked the observation")?;
        let Some((caller, revision)) = current else {
            return Err(if seats.is_empty() {
                member_binding_rejected()
            } else {
                ConnectError::unavailable(MEMBER_OBSERVATION_UNAVAILABLE)
            });
        };
        if initial.is_some_and(|(original, _)| original != caller) {
            return Err(ConnectError::permission_denied(MEMBER_OBSERVATION_CHANGED));
        }
        Ok(Response::new(DiscoverMemberSeatsResponse {
            seats: seats
                .into_iter()
                .map(|seat| DiscoveredMemberSeat {
                    run_id: seat.run.0,
                    team_name: seat.team_name.map(Into::into),
                    member_id: seat.member.0,
                    role: seat.role.0,
                    ..Default::default()
                })
                .collect(),
            connection_generation: caller.generation,
            binding_revision: revision,
            ..Default::default()
        })
        .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
    }

    async fn prepare_member_credential<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, MemberCredentialBinding>,
    ) -> ServiceResult<impl Encodable<MemberCredentialRevision> + Send + use<'a>> {
        let node = self.authenticate(&ctx).await?;
        let snapshot = self
            .current_member_seat(&node, request.to_owned_message())
            .await?;
        self.members
            .lock()
            .expect("Member credentials mutex")
            .prune_expired(std::time::Instant::now());
        let (revision, proof) = self
            .with_current_member_seat(
                request_credential(&ctx)?,
                snapshot,
                |seat, generation, projection| {
                    let pending = PendingMemberCredential::prepare(&node, seat, projection)
                        .ok_or_else(|| {
                            ConnectError::permission_denied(MEMBER_OBSERVATION_UNAVAILABLE)
                        })?;
                    let revision = MemberCredentialRevision {
                        connection_generation: generation.to_owned(),
                        binding_token: pending.revision().opaque_token(),
                        ..Default::default()
                    };
                    let proof = self
                        .members
                        .lock()
                        .expect("Member credentials mutex")
                        .prepare_exchange(
                            pending,
                            std::time::Instant::now(),
                            self.lifetimes.member_credential(),
                        )
                        .map_err(|_| registry_unavailable())?
                        .ok_or_else(member_binding_rejected)?;
                    Ok::<_, ConnectError>((revision, proof))
                },
            )
            .await?;
        let mut header =
            HeaderValue::from_str(proof.expose_secret()).map_err(|_| registry_unavailable())?;
        header.set_sensitive(true);
        Ok(Response::new(revision)
            .with_header(MEMBER_PREPARATION_HEADER, header)
            .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
    }

    async fn exchange_member_credential<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ExchangeMemberCredentialRequest>,
    ) -> ServiceResult<impl Encodable<ExchangeMemberCredentialResponse> + Send + use<'a>> {
        let request = request.to_owned_message();
        let node = self.authenticate(&ctx).await?;
        let proof = ctx
            .header(MEMBER_PREPARATION_HEADER)
            .and_then(|header| header.to_str().ok())
            .ok_or_else(member_binding_rejected)?;
        let binding = request
            .binding
            .into_option()
            .ok_or_else(member_binding_rejected)?;
        let revision = request
            .revision
            .into_option()
            .ok_or_else(member_binding_rejected)?;
        let snapshot = self.current_member_seat(&node, binding).await?;
        let credential = request_credential(&ctx)?;
        let token = self
            .with_current_member_seat(credential, snapshot, |seat, generation, projection| {
                if generation != revision.connection_generation {
                    return Err(member_binding_rejected());
                }
                let now = std::time::Instant::now();
                let mut members = self.members.lock().expect("Member credentials mutex");
                let pending = members
                    .take_preparation(seat, proof, now)
                    .map_err(|error| match error {
                        PreparationRejection::Unrecognized => member_binding_rejected(),
                        PreparationRejection::Expired => {
                            ConnectError::permission_denied(MEMBER_PREPARATION_EXPIRED)
                        }
                    })?;
                if revision.binding_token != pending.revision().opaque_token() {
                    return Err(member_binding_rejected());
                }
                let authorization = pending
                    .confirm(&node, seat, seat, projection, now, self.lifetimes)
                    .ok_or_else(|| ConnectError::permission_denied(MEMBER_OBSERVATION_CHANGED))?;
                members
                    .issue(authorization, credential, seat, projection, now)
                    .map_err(|_| registry_unavailable())?
                    .ok_or_else(member_binding_rejected)
            })
            .await?;
        let mut header =
            HeaderValue::from_str(token.expose_secret()).map_err(|_| registry_unavailable())?;
        header.set_sensitive(true);
        Ok(Response::new(ExchangeMemberCredentialResponse::default())
            .with_header(MEMBER_CREDENTIAL_HEADER, header)
            .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
    }

    async fn report_observations<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ReportObservationsRequest>,
    ) -> ServiceResult<impl Encodable<ReportObservationsResponse> + Send + use<'a>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        let generation = request.connection_generation.clone();
        let sequence = request.sequence;
        use azami_protocol::azami::v1::report_observations_request::Report;
        let snapshot = match &request.report {
            Some(Report::Snapshot(snapshot)) => Some(snapshot),
            _ => None,
        };
        let notice_transport = (snapshot.is_some() || request.native_window_closed)
            .then(|| ctx.extensions().get::<Arc<WorkerTransport>>())
            .flatten()
            .filter(|transport| transport.window_task_notice_renderer.is_some());
        let seat_revision = notice_transport.and_then(|_| {
            self.connections
                .with_active_projection(&node, |current, projection| {
                    (current == generation
                        && (request.native_window_closed
                            || snapshot.is_some_and(|snapshot| {
                                projection.snapshot_may_lose_window(
                                    snapshot
                                        .panes
                                        .iter()
                                        .filter_map(|pane| pane.window_id.as_deref()),
                                )
                            })))
                    .then(|| projection.window_loss_revision())
                })
                .flatten()
        });
        let seated = if let Some(revision) = seat_revision {
            match self.storage.seated_window_ids(&node).await {
                Ok(seated) => Some((revision, seated)),
                Err(error) => {
                    tracing::warn!(%error, "Could not read seated windows for a loss notice");
                    None
                }
            }
        } else {
            None
        };
        let _observations = self.connections.create_observations.write().await;
        let gate = self.connections.authorization_gate(&node);
        let authorization = gate.lock().await;
        let before = self.connections.direct_windows(&node);
        let response = self.connections.report_observations(&node, request)?;
        let after = self.connections.direct_windows(&node);
        let lost_windows = notice_transport.and_then(|_| match response.outcome {
            Some(
                azami_protocol::azami::v1::report_observations_response::Outcome::AcceptedSequence(
                    _,
                ),
            ) => self.connections.reconcile_window_report(
                &node,
                &generation,
                sequence,
                match &seated {
                    Some((revision, windows)) => WindowLossSeatRead::Read {
                        revision: *revision,
                        windows,
                    },
                    None if seat_revision.is_some() => WindowLossSeatRead::Unavailable,
                    None => WindowLossSeatRead::Skipped,
                },
            ),
            _ => None,
        });
        drop(authorization);
        drop(_observations);
        drop(_admission);
        let _observation_response = notice_transport
            .zip(lost_windows.filter(|windows| !windows.is_empty()))
            .map(|(transport, windows)| {
                let transport = Arc::clone(transport);
                let node = node.clone();
                let generation = generation.clone();
                let (response, wait) = tokio::sync::oneshot::channel::<()>();
                tokio::spawn(async move {
                    // Normal observation handling goes first. Dropping the
                    // RPC also releases this already accepted loss decision.
                    let _ = wait.await;
                    transport
                        .notice_lost_windows(&node, &generation, sequence, windows)
                        .await;
                });
                response
            });
        if let Some(after) = &after {
            let dispatcher = self.direct_dispatcher();
            let seats = if before.is_none() && !after.is_empty() {
                dispatcher.observation_seats(&node).await
            } else {
                None
            };
            let mut lost_windows = HashSet::new();
            let mut changed_panes = HashSet::new();
            let mut rebinds = ObservedWindowRebind::default();
            for pane in after.keys().chain(
                before
                    .iter()
                    .flat_map(|panes| panes.keys())
                    .filter(|pane| !after.contains_key(*pane)),
            ) {
                let previous = before.as_ref().and_then(|panes| panes.get(pane));
                let current = after.get(pane);
                if previous == current {
                    continue;
                }
                if let Some(window_id) = previous.and_then(|window| window.window_id.as_deref())
                    && current.and_then(|window| window.window_id.as_deref()) != Some(window_id)
                {
                    lost_windows.insert(window_id);
                }
                if let Some(window) = current {
                    let work = seats.as_ref().map(|seats| {
                        direct_delivery::ObservedWindowWork::for_window(
                            seats.get(pane).map_or(&[], Vec::as_slice),
                            window,
                        )
                    });
                    dispatcher
                        .complete_observed_window(
                            &node,
                            &generation,
                            pane,
                            window,
                            (origin, &digest),
                            work,
                        )
                        .await;
                    if let Some(session) = &window.session
                        && work.is_none_or(|work| work.rebind)
                        && previous.is_none_or(|prior| {
                            prior.session != window.session
                                || prior.window_id != window.window_id
                                || prior.follow != window.follow
                        })
                    {
                        rebinds.extend(
                            self.rebind_observed_window(
                                &node,
                                &generation,
                                pane,
                                session,
                                (origin, &digest),
                                work.is_some(),
                            )
                            .await,
                        );
                    }
                }
                self.connections
                    .retry_direct_window(&node, &generation, pane);
                changed_panes.insert(pane.clone());
            }
            // A removed window can also establish absence for a seat in an
            // unchanged pane. Do this on a layout change, without polling.
            let previously_unidentified = before.as_ref().is_some_and(|panes| {
                panes.values().any(|pane| {
                    pane.window_id.is_none()
                        && pane.target_kind
                            != azami_protocol::azami::v1::ObservedTargetKind::IndependentLaunch
                })
            });
            if (previously_unidentified || !lost_windows.is_empty())
                && let Some(current) = self.connections.observed_window_ids(&node, &generation)
                && (previously_unidentified
                    || lost_windows.iter().any(|window| !current.contains(*window)))
            {
                let (panes, retries) = self
                    .retry_window_sessions(&node, &generation, (origin, &digest))
                    .await;
                changed_panes.extend(panes);
                rebinds.extend(retries);
            }
            // Removing a duplicate can restore a unique match at an unchanged pane.
            for window_id in lost_windows {
                let mut matches = after
                    .iter()
                    .filter(|(_, window)| window.window_id.as_deref() == Some(window_id));
                if let Some((pane, window)) = matches.next()
                    && matches.next().is_none()
                    && let Some(session) = &window.session
                    && before.as_ref().and_then(|panes| panes.get(pane)) == Some(window)
                {
                    rebinds.extend(
                        self.rebind_observed_window(
                            &node,
                            &generation,
                            pane,
                            session,
                            (origin, &digest),
                            false,
                        )
                        .await,
                    );
                    self.connections
                        .retry_direct_window(&node, &generation, pane);
                    changed_panes.insert(pane.clone());
                }
            }
            // After restart no old subscriptions remain to withdraw. Each Node
            // recovers its durable waiting Messages and notices on its first snapshot.
            self.queue_observed_direct_dispatch(
                &node,
                &generation,
                before.is_none(),
                &changed_panes,
                rebinds,
            );
        }
        Response::ok(response)
    }

    async fn claim_continuation_seat<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::ClaimContinuationSeatRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::ClaimContinuationSeatResponse> + Send + use<'a>,
    > {
        Response::ok(self.claim_seat(&ctx, request.to_owned_message()).await?)
    }

    async fn reconnect_member_seat<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::ReconnectMemberSeatRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::ReconnectMemberSeatResponse> + Send + use<'a>,
    > {
        Response::ok(
            self.reconnect_seat(&ctx, request.to_owned_message())
                .await?,
        )
    }

    async fn move_coordinator<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::MoveCoordinatorRequest>,
    ) -> ServiceResult<impl Encodable<azami_protocol::azami::v1::MemberRebindResult> + Send + use<'a>>
    {
        Response::ok(
            self.move_enrolled_coordinator(&ctx, request.to_owned_message())
                .await?,
        )
    }

    async fn bind_delivery_session<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, BindDeliverySessionRequest>,
    ) -> ServiceResult<impl Encodable<BindDeliverySessionResponse> + Send + use<'a>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        self.connections
            .require_receipt_connection(&node, &request.connection_generation, true)?;
        let delivery = DeliveryId(request.delivery_id);
        let command = DeliveryCommand {
            command_id: &request.command_id,
            delivery: &delivery,
            occurred_at: now_ms()?,
        };
        let session = azami_protocol::owned_session::ExternalSession::classify(&request.session_id);
        if !session.is_native() {
            use sha2::{Digest as _, Sha256};

            let invalid = || ConnectError::failed_precondition("delivery_receipt_evidence_invalid");
            let revision = request
                .owned_binding_revision
                .as_deref()
                .ok_or_else(invalid)?;
            if !session.is_owned_codex()
                || request.native_session_id.is_some()
                || !request.token_digest.is_empty()
                || !request.short_reference_digest.is_empty()
            {
                return Err(invalid());
            }
            let confirm = || {
                self.connections.confirm_owned_bind(
                    &node,
                    &request.connection_generation,
                    &request.session_id,
                    revision,
                )
            };
            let binding_error = |error| match error {
                LedgerError::TargetSessionIneligible => {
                    ConnectError::failed_precondition("delivery_destination_changed")
                }
                error => delivery_receipt_error(error.into()),
            };
            confirm().map_err(binding_error)?;
            let event_id = self
                .lifecycle
                .bind_delivery_session_with_credential(
                    (&node, Some((origin, &digest))),
                    &command,
                    DeliveryBindEvidence::Owned {
                        session_id: request.session_id.clone(),
                        revision_digest: Sha256::digest(revision).into(),
                    },
                    false,
                    Some(&request.connection_generation),
                    confirm,
                )
                .await
                .map_err(|error| match error {
                    DeliveryReceiptError::Ledger(error) => binding_error(error),
                    error => delivery_receipt_error(error),
                })?;
            return Response::ok(BindDeliverySessionResponse {
                event_id,
                ..Default::default()
            });
        }
        if request.owned_binding_revision.is_some() {
            return Err(ConnectError::failed_precondition(
                "delivery_receipt_evidence_invalid",
            ));
        }
        let bind = async |evidence, register_reference| {
            self.lifecycle
                .bind_delivery_session_with_credential(
                    (&node, Some((origin, &digest))),
                    &command,
                    DeliveryBindEvidence::native(evidence, request.native_session_id.clone()),
                    register_reference,
                    Some(&request.connection_generation),
                    || {
                        self.connections
                            .confirm_delivery_generation(&node, &request.connection_generation)
                    },
                )
                .await
        };
        if !request.short_reference_digest.is_empty() {
            let short = hook_evidence(request.session_id.clone(), &request.short_reference_digest)?;
            match bind(short, true).await {
                Ok(event_id) => {
                    return Response::ok(BindDeliverySessionResponse {
                        event_id,
                        short_reference_registered: true,
                        ..Default::default()
                    });
                }
                Err(DeliveryReceiptError::Ledger(LedgerError::DeliveryReferenceConflict)) => {}
                Err(error) => return Err(delivery_receipt_error(error)),
            }
        }
        let evidence = hook_evidence(request.session_id, &request.token_digest)?;
        let event_id = bind(evidence, false)
            .await
            .map_err(delivery_receipt_error)?;
        Response::ok(BindDeliverySessionResponse {
            event_id,
            ..Default::default()
        })
    }

    async fn begin_delivery_input<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, BeginDeliveryInputRequest>,
    ) -> ServiceResult<impl Encodable<BeginDeliveryInputResponse> + Send + use<'a>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        self.connections
            .require_native_input_connection(&node, &request.connection_generation)?;
        if request.delivery_id.trim().is_empty()
            || request.expected_session_id.trim().is_empty()
            || request.bind_event_id.trim().is_empty()
        {
            return Err(delivery_receipt_error(DeliveryReceiptError::InvalidCommand));
        }
        let timing = self.delivery_input_timing.millis();
        let delivery = DeliveryId(request.delivery_id);
        let mut observed = None;
        let mark_observed = &mut observed;
        let id = &delivery;
        let committed = self
            .storage
            .append_delivery_input_with_guard(
                &delivery,
                &node,
                DeliveryInputBinding {
                    generation: &request.connection_generation,
                    expected_session_id: &request.expected_session_id,
                    bind_event_id: &request.bind_event_id,
                },
                timing,
                Some((origin, &digest)),
                |destination, owned_revision| {
                    let node = &node;
                    let generation = &request.connection_generation;
                    async move {
                        let gate = if owned_revision.is_some() {
                            Some(self.connections.authorization_gate(node).lock_owned().await)
                        } else {
                            None
                        };
                        self.connections
                            .confirm_input_subscription(node, generation)?;
                        let destination = destination.ok_or(LedgerError::DeliveryTransition(
                            azami_formation::TransitionError::InvalidDeliveryDestination,
                        ))?;
                        if let Some(revision) = owned_revision {
                            self.connections.confirm_owned_input_binding(
                                &destination,
                                generation,
                                revision,
                            )?;
                        } else {
                            self.connections
                                .confirm_input_binding(&destination, generation)?;
                        }
                        // The Worker starts its lease before Begin. This sample
                        // is later, and the writer still excludes abandonment
                        // until the reservation and this observation are visible.
                        self.connections.note_input_admission(id, Instant::now());
                        *mark_observed = Some(destination);
                        Ok(gate)
                    }
                },
            )
            .await;
        if observed.is_some() && committed.is_err() {
            // A failed Begin cannot return a usable permit. A later Begin
            // samples its own time, and an uncertain commit can rediscover
            // the durable reservation through the normal conservative check.
            self.connections.forget_input_admission(&delivery);
        }
        let admission = committed
            .map_err(|error| match error {
                LedgerError::DeliveryTransition(
                    azami_formation::TransitionError::InvalidDeliveryDestination,
                ) => ConnectError::failed_precondition("delivery_destination_changed"),
                error => delivery_receipt_error(error.into()),
            })?
            .ok_or_else(|| delivery_receipt_error(DeliveryReceiptError::UnknownDelivery))?;
        if let Some(binding) = &observed {
            self.connections.wake_observation_order(Some(binding));
        }
        // The Worker anchors this duration before requesting admission. The
        // notice deadline already caps it. A requested body's remaining lifetime
        // can only shorten it further.
        let mut validity_ms = admission.validity_ms;
        let private_message_body = if request.accepts_private_message_body {
            self.storage
                .admitted_message_notice_body(&delivery, &node)
                .await
                .unwrap_or_default()
                .map(|(body, remaining_ms)| {
                    validity_ms = validity_ms.min(remaining_ms);
                    body
                })
        } else {
            None
        };
        Response::ok(BeginDeliveryInputResponse {
            private_message_body,
            admission_event_id: admission.event_id,
            validity_ms,
            ..Default::default()
        })
    }

    async fn report_delivery_recovery<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, azami_protocol::azami::v1::ReportDeliveryRecoveryRequest>,
    ) -> ServiceResult<
        impl Encodable<azami_protocol::azami::v1::ReportDeliveryRecoveryResponse> + Send + use<'a>,
    > {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        let capabilities = self
            .connections
            .capabilities(&node, &request.connection_generation)?;
        if !capabilities
            .iter()
            .any(|cap| cap == azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY)
        {
            return Err(delivery_receipt_error(DeliveryReceiptError::InvalidCommand));
        }
        use azami_formation::DeliveryRecoveryOutcome as D;
        use azami_protocol::azami::v1::DeliveryRecoveryOutcome as W;
        let outcome = match request.outcome.as_known() {
            Some(W::Ready) => D::Ready,
            Some(W::Unavailable) => D::Unavailable,
            Some(W::AtCapacity) => D::AtCapacity,
            Some(W::ObservationUnavailable) => D::ObservationUnavailable,
            Some(W::BindingChanged) => D::BindingChanged,
            Some(W::InvalidIdentity) => D::InvalidIdentity,
            Some(W::UnsupportedRuntime) => D::UnsupportedRuntime,
            Some(W::PayloadTooLarge)
                if capabilities
                    .iter()
                    .any(|cap| cap == WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY) =>
            {
                D::PayloadTooLarge
            }
            _ => return Err(delivery_receipt_error(DeliveryReceiptError::InvalidCommand)),
        };
        let notice = self
            .connections
            .complete_recovery_check(
                &self.storage,
                &node,
                (
                    &request.connection_generation,
                    &request.check_id,
                    &request.delivery_id,
                ),
                outcome,
                (origin, &digest),
            )
            .await
            .inspect_err(|error| {
                if registry::recovery_failure_details(error)
                    .0
                    .starts_with("recovery_reply_")
                {
                    registry::warn_recovery_failure(&node, error);
                }
            })?;
        drop(_admission);
        if let Some(notice) = notice {
            self.push_direct_to(&notice).await;
        }
        Ok(Response::new(
            azami_protocol::azami::v1::ReportDeliveryRecoveryResponse {
                check_id: request.check_id,
                ..Default::default()
            },
        ))
    }

    async fn report_delivery_deferral<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, ReportDeliveryDeferralRequest>,
    ) -> ServiceResult<impl Encodable<ReportDeliveryDeferralResponse> + Send + use<'a>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        let capabilities = self
            .connections
            .capabilities(&node, &request.connection_generation)
            .map_err(|_| {
                delivery_receipt_error(LedgerError::WorkerDeliveryConnectionExpired.into())
            })?;
        if !capabilities
            .iter()
            .any(|id| id == WORKER_DELIVERY_OFFERS_CAPABILITY)
        {
            return Err(ConnectError::failed_precondition(
                "Worker Delivery offer capability required",
            ));
        }
        use azami_protocol::azami::v1::DeliveryDeferralReason as WireReason;
        use azami_protocol::azami::v1::DeliveryWaitingDetail as Detail;
        let reason = match request.reason.as_known() {
            Some(WireReason::WorkerUnavailable)
                if request.waiting_detail.as_known() == Some(Detail::WorkerMaintenance)
                    && request.notice_retry_attempt == 0 =>
            {
                DeliveryDeferralReason::WorkerMaintenance
            }
            Some(WireReason::NoEligibleNativeRoute) => {
                DeliveryDeferralReason::NoEligibleNativeRoute
            }
            Some(WireReason::ObservationUnavailable) => {
                DeliveryDeferralReason::ObservationUnavailable
            }
            Some(WireReason::BindingChanged) => DeliveryDeferralReason::BindingChanged,
            Some(WireReason::WorkerAtCapacity) => DeliveryDeferralReason::WorkerAtCapacity,
            Some(WireReason::PayloadTooLarge)
                if capabilities
                    .iter()
                    .any(|id| id == WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY) =>
            {
                DeliveryDeferralReason::PayloadTooLarge
            }
            _ => {
                return Err(ConnectError::invalid_argument(
                    "Invalid Delivery deferral reason",
                ));
            }
        };
        let admission_event_id =
            (!request.admission_event_id.is_empty()).then_some(request.admission_event_id.as_str());
        let admission_generation = (!request.admission_generation.is_empty())
            .then_some(request.admission_generation.as_str());
        let non_submission = match request.non_submission.as_option() {
            Some(details) if reason == DeliveryDeferralReason::NoEligibleNativeRoute => {
                use azami_formation::{
                    DeliveryNativeRoute as Route, DeliveryNonSubmissionReason as Reason,
                };
                use azami_protocol::azami::v1::{
                    DeliveryNativeRoute as WireRoute,
                    DeliveryNonSubmissionReason as WireNonSubmission,
                };
                let invalid = || delivery_receipt_error(DeliveryReceiptError::InvalidCommand);
                let route = match details.route.as_known() {
                    Some(WireRoute::SessionQueue) => Route::SessionQueue,
                    Some(WireRoute::SessionSocket) => Route::SessionSocket,
                    Some(WireRoute::OwnedCodex) => Route::Owned,
                    _ => return Err(invalid()),
                };
                let reason = match details.reason.as_known() {
                    Some(WireNonSubmission::DeadlineExpired) => Reason::DeadlineExpired,
                    Some(WireNonSubmission::SessionMismatch) => Reason::SessionMismatch,
                    Some(WireNonSubmission::RejectedBeforeInput) => Reason::RejectedBeforeInput,
                    Some(WireNonSubmission::Unavailable) => Reason::Unavailable,
                    Some(WireNonSubmission::NoticeExpired) => Reason::NoticeExpired,
                    _ => return Err(invalid()),
                };
                if admission_event_id.is_some_and(|id| id.trim().is_empty())
                    || (admission_event_id.is_none() && reason != Reason::DeadlineExpired)
                    || ((admission_generation.is_some() || reason == Reason::NoticeExpired)
                        && (admission_event_id.is_none()
                            || route != Route::SessionSocket
                            || !matches!(reason, Reason::DeadlineExpired | Reason::NoticeExpired)))
                {
                    return Err(invalid());
                }
                Some(azami_formation::DeliveryNonSubmissionReport {
                    admission_event_id,
                    admission_generation,
                    details: azami_formation::DeliveryNonSubmission { route, reason },
                })
            }
            None if admission_event_id.is_none() && admission_generation.is_none() => None,
            _ => return Err(delivery_receipt_error(DeliveryReceiptError::InvalidCommand)),
        };
        // Details report earlier route selection only. An older server ignores
        // the additive field and records the same base reason.
        let reason = if reason == DeliveryDeferralReason::NoEligibleNativeRoute
            && non_submission.is_none()
        {
            match request.waiting_detail.as_known() {
                Some(Detail::NativeExecutableMissing) => {
                    DeliveryDeferralReason::NativeExecutableMissing
                }
                Some(Detail::NativeAgentUnsupported) => {
                    DeliveryDeferralReason::NativeAgentUnsupported
                }
                Some(Detail::NativeSocketMissing) => DeliveryDeferralReason::NativeSocketMissing,
                Some(Detail::CodexThreadMissing) => DeliveryDeferralReason::CodexThreadMissing,
                _ => reason,
            }
        } else {
            reason
        };
        let id = DeliveryId(request.delivery_id);
        if request.notice_retry_attempt != 0 {
            if non_submission.is_some()
                || !matches!(
                    reason,
                    DeliveryDeferralReason::ObservationUnavailable
                        | DeliveryDeferralReason::NoEligibleNativeRoute
                        | DeliveryDeferralReason::NativeExecutableMissing
                        | DeliveryDeferralReason::NativeSocketMissing
                        | DeliveryDeferralReason::CodexThreadMissing
                        | DeliveryDeferralReason::WorkerAtCapacity
                )
            {
                return Err(delivery_receipt_error(DeliveryReceiptError::InvalidCommand));
            }
            let event_id = self
                .storage
                .retry_message_notice(
                    &id,
                    (&node, &request.connection_generation),
                    request.notice_retry_attempt,
                    reason == DeliveryDeferralReason::CodexThreadMissing,
                    (origin, &digest),
                    || {
                        self.connections
                            .confirm_delivery_generation(&node, &request.connection_generation)
                    },
                )
                .await
                .map_err(|error| match error {
                    LedgerError::DeliveryTransition(
                        azami_formation::TransitionError::InvalidDeliveryDestination,
                    ) => ConnectError::failed_precondition("delivery_destination_changed"),
                    error => delivery_receipt_error(error.into()),
                })?
                .ok_or_else(|| delivery_receipt_error(DeliveryReceiptError::UnknownDelivery))?;
            return Response::ok(ReportDeliveryDeferralResponse {
                event_id,
                ..Default::default()
            });
        }
        let command = DeliveryCommand {
            delivery: &id,
            command_id: &request.command_id,
            occurred_at: now_ms()?,
        };
        let recoverable_observation_wait = reason == DeliveryDeferralReason::ObservationUnavailable
            || non_submission.as_ref().is_some_and(|non_submission| {
                non_submission.details.reason
                    != azami_formation::DeliveryNonSubmissionReason::SessionMismatch
            });
        let destination = std::sync::OnceLock::new();
        let (event_id, notice) = self
            .lifecycle
            .defer_delivery_with_credential(
                (&node, Some((origin, &digest))),
                &command,
                &request.connection_generation,
                reason,
                (
                    non_submission,
                    Some(&|binding| {
                        let route = self
                            .connections
                            .verify_delivery_route(binding, &request.connection_generation)?;
                        let _ = destination.set(binding.clone());
                        Ok(route)
                    }),
                ),
                || {
                    self.connections
                        .confirm_delivery_generation(&node, &request.connection_generation)
                },
            )
            .await
            .map_err(delivery_receipt_error)?;
        if admission_event_id.is_some() {
            self.connections.forget_input_admission(&id);
        }
        let worker_at_capacity = reason == DeliveryDeferralReason::WorkerAtCapacity;
        if worker_at_capacity {
            let sequence = self
                .storage
                .delivery_registration_sequence(&id)
                .await
                .unwrap_or(None);
            self.connections.remember_worker_capacity_waiter(
                &node,
                &request.connection_generation,
                sequence,
            );
        }
        self.connections.delivery_capacity_progress(
            &node,
            &request.connection_generation,
            &id,
            worker_at_capacity,
        );
        if !worker_at_capacity {
            let wake_target = if let Some(binding) = destination.get().cloned() {
                let sequence = if recoverable_observation_wait {
                    self.storage
                        .delivery_registration_sequence(&id)
                        .await
                        .unwrap_or(None)
                } else {
                    None
                };
                Some((sequence, binding))
            } else {
                self.storage
                    .delivery_recovery_wake_target(&id)
                    .await
                    .unwrap_or(None)
                    .map(|(sequence, binding)| {
                        (recoverable_observation_wait.then_some(sequence), binding)
                    })
            };
            if let Some((sequence, binding)) = wake_target {
                self.connections.wake_observation_order(Some(&binding));
                if let Some(sequence) = sequence {
                    self.connections
                        .wake_observation_task_recovery(&binding, sequence);
                }
            }
        }
        drop(_admission);
        if let Some(notice) = notice {
            self.push_direct_to(&notice).await;
        }
        match self
            .storage
            .record_legacy_delivery_failure(&id, reason)
            .await
        {
            Ok(Some(sender)) => self.push_direct_to(&sender).await,
            Ok(None) => {}
            Err(error) => tracing::debug!(%error, "Could not queue the legacy delivery failure"),
        }
        Response::ok(ReportDeliveryDeferralResponse {
            event_id,
            ..Default::default()
        })
    }

    async fn record_delivery_receipt<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, RecordDeliveryReceiptRequest>,
    ) -> ServiceResult<impl Encodable<RecordDeliveryReceiptResponse> + Send + use<'a>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        let request = request.to_owned_message();
        let generation = request
            .connection_generation
            .as_deref()
            .ok_or_else(|| ConnectError::failed_precondition("Worker handshake required"))?;
        let receipt = request
            .receipt
            .into_option()
            .ok_or_else(|| ConnectError::invalid_argument("Delivery receipt is required"))?;
        let short_reference = azami_formation::ShortReference::parse(&receipt.delivery_id);
        let evidence = match (
            receipt.stage.as_known(),
            receipt.source.as_known(),
            request.hook_evidence.into_option(),
            request.owned_evidence.into_option(),
        ) {
            (Some(ReceiptStage::Received), Some(ReceiptSource::Worker), None, None) => request
                .socket_process
                .as_deref()
                .filter(|process| azami_storage::messages::valid_socket_process(process))
                .map_or(
                    DeliveryReceiptEvidence::PaneHandoff,
                    DeliveryReceiptEvidence::SocketHandoff,
                ),
            (Some(ReceiptStage::TurnStarted), Some(ReceiptSource::AgentHook), Some(hook), None) => {
                let evidence = hook_evidence(hook.session_id, &hook.token_digest)?;
                if request.require_input_admission {
                    DeliveryReceiptEvidence::LateAgentHook(evidence)
                } else {
                    DeliveryReceiptEvidence::AgentHook(evidence)
                }
            }
            (
                Some(ReceiptStage::TurnStarted),
                Some(ReceiptSource::OwnedProvider),
                None,
                Some(proof),
            ) if [
                &proof.session_id,
                &proof.bind_event_id,
                &proof.admission_event_id,
                &proof.admission_generation,
                &proof.turn_id,
            ]
            .iter()
            .all(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)) =>
            {
                DeliveryReceiptEvidence::OwnedProvider(azami_formation::OwnedDeliveryEvidence {
                    session_id: proof.session_id,
                    bind_event_id: proof.bind_event_id,
                    admission_event_id: proof.admission_event_id,
                    admission_generation: proof.admission_generation,
                    turn_id: proof.turn_id,
                })
            }
            _ => {
                return Err(ConnectError::invalid_argument(
                    "Invalid Delivery receipt evidence",
                ));
            }
        };
        self.connections.require_receipt_connection(
            &node,
            generation,
            receipt.stage.as_known() != Some(ReceiptStage::Received),
        )?;
        let source_at = receipt
            .source_at
            .into_option()
            .map(|timestamp| {
                let invalid = || ConnectError::invalid_argument("Invalid receipt source timestamp");
                if !(0..1_000_000_000).contains(&timestamp.nanos)
                    || !(-62_135_596_800..=253_402_300_799).contains(&timestamp.seconds)
                {
                    return Err(invalid());
                }
                timestamp
                    .seconds
                    .checked_mul(1_000)
                    .and_then(|ms| ms.checked_add(i64::from(timestamp.nanos / 1_000_000)))
                    .ok_or_else(invalid)
            })
            .transpose()?;
        let delivery = if let Some(reference) = short_reference {
            use sha2::{Digest as _, Sha256};

            let reference_digest: [u8; 32] = Sha256::digest(reference.to_string()).into();
            let (DeliveryReceiptEvidence::AgentHook(hook)
            | DeliveryReceiptEvidence::LateAgentHook(hook)) = &evidence
            else {
                return Err(reject_receipt_reference("hook_evidence_required"));
            };
            if hook.token_digest != reference_digest {
                return Err(reject_receipt_reference("reference_digest_mismatch"));
            }
            match self
                .storage
                .record_direct_start(
                    &reference_digest,
                    &node,
                    &hook.session_id,
                    (origin, &digest),
                    |window| self.connections.direct_window_session(&node, window),
                )
                .await
            {
                Ok(Some((delivery, true))) => {
                    drop(_admission);
                    self.withdraw_confirmed_direct_offer(&delivery, true).await;
                    tracing::info!(event = "direct_delivery_started", delivery_id = %delivery);
                    return Response::ok(RecordDeliveryReceiptResponse {
                        event_id: format!("direct-started:{delivery}"),
                        ..Default::default()
                    });
                }
                Ok(Some((delivery, false))) => {
                    return Response::ok(RecordDeliveryReceiptResponse {
                        event_id: format!("direct-superseded:{delivery}"),
                        ..Default::default()
                    });
                }
                Ok(None) => {}
                Err(azami_storage::messages::MessageError::OutcomeUnavailable) => {
                    return Err(ConnectError::failed_precondition(
                        "delivery_observation_unavailable",
                    ));
                }
                Err(azami_storage::messages::MessageError::Source) => {
                    return Err(ConnectError::failed_precondition(
                        "delivery_receipt_evidence_invalid",
                    ));
                }
                Err(error) => return Err(team_messages::message_error(error)),
            }
            self.storage
                .delivery_for_reference(&reference_digest)
                .await
                .map_err(|_| registry_unavailable())?
                .ok_or_else(|| reject_receipt_reference("reference_not_registered"))?
        } else {
            DeliveryId(receipt.delivery_id)
        };
        let command = DeliveryCommand {
            command_id: &request.command_id,
            delivery: &delivery,
            occurred_at: now_ms()?,
        };
        let destination = std::sync::OnceLock::new();
        let event_id = self
            .lifecycle
            .record_delivery_receipt_with_credential(
                (&node, Some((origin, &digest))),
                &command,
                source_at,
                evidence,
                Some(&|binding| {
                    let route = self
                        .connections
                        .verify_delivery_route(binding, generation)?;
                    let _ = destination.set(binding.clone());
                    Ok(route)
                }),
                || {
                    self.connections
                        .confirm_delivery_generation(&node, generation)
                },
            )
            .await
            .map_err(|error| match error {
                DeliveryReceiptError::Ledger(LedgerError::DeliveryTransition(
                    azami_formation::TransitionError::InvalidReceiptEvidence,
                )) => ConnectError::failed_precondition("delivery_receipt_evidence_invalid"),
                error => delivery_receipt_error(error),
            })?;
        if receipt.stage.as_known() == Some(ReceiptStage::TurnStarted) {
            drop(_admission);
            self.withdraw_confirmed_direct_offer(&delivery.0, false)
                .await;
        }
        self.connections.forget_input_admission(&delivery);
        self.connections
            .delivery_capacity_progress(&node, generation, &delivery, false);
        if let Some(binding) = destination.get() {
            self.connections.wake_observation_order(Some(binding));
        }
        Response::ok(RecordDeliveryReceiptResponse {
            event_id,
            ..Default::default()
        })
    }
}

fn reject_receipt_reference(reason: &'static str) -> ConnectError {
    tracing::warn!(
        event = "delivery_receipt_rejected",
        stage = "short_reference",
        reason,
    );
    ConnectError::failed_precondition("delivery_receipt_evidence_invalid")
}

fn hook_evidence(
    session_id: String,
    token_digest: &[u8],
) -> Result<DeliveryHookEvidence, ConnectError> {
    if session_id.trim().is_empty() {
        return Err(ConnectError::invalid_argument(
            "A hook session ID is required",
        ));
    }
    let token_digest = token_digest
        .try_into()
        .map_err(|_| ConnectError::invalid_argument("A 32-byte receipt digest is required"))?;
    Ok(DeliveryHookEvidence {
        session_id,
        token_digest,
    })
}

fn delivery_receipt_error(error: DeliveryReceiptError) -> ConnectError {
    match error {
        DeliveryReceiptError::InvalidCommand => {
            ConnectError::invalid_argument("Invalid Delivery command")
        }
        DeliveryReceiptError::UnknownDelivery => ConnectError::not_found("Delivery is unavailable"),
        DeliveryReceiptError::Ledger(error) => match error {
            LedgerError::CommandConflict => ConnectError::already_exists(error.code()),
            LedgerError::DeliveryTransition(_)
            | LedgerError::EventKindUnavailable
            | LedgerError::DeliveryObservationUnavailable
            | LedgerError::DeliveryWorkerMaintenance
            | LedgerError::WorkerDeliveryConnectionExpired => {
                ConnectError::failed_precondition(error.code())
            }
            LedgerError::WorkerCredentialRejected => {
                ConnectError::unauthenticated("Worker credential rejected")
            }
            LedgerError::ContainsSecret => ConnectError::invalid_argument(error.code()),
            _ => ConnectError::unavailable("Delivery ledger is unavailable"),
        },
    }
}

pub(crate) fn with_request_origin(router: Router, tls: bool) -> Router {
    router.layer(middleware::from_fn(
        move |mut request: Request, next: Next| async move {
            let authority = request.uri().authority().cloned().or_else(|| {
                request
                    .headers()
                    .get(header::HOST)?
                    .to_str()
                    .ok()?
                    .parse()
                    .ok()
            });
            if let Some(authority) = authority {
                let scheme = if tls { "https" } else { "http" };
                if let Some(origin) =
                    azami_config::canonical_worker_origin(&format!("{scheme}://{authority}"))
                {
                    request.extensions_mut().insert(RequestOrigin(origin));
                }
            }
            next.run(request).await
        },
    ))
}

pub(crate) fn request_credential(ctx: &RequestContext) -> Result<(&str, [u8; 32]), ConnectError> {
    let rejected = || ConnectError::unauthenticated("Worker credential required");
    let origin = ctx
        .extensions()
        .get::<RequestOrigin>()
        .ok_or_else(rejected)?;
    let (scheme, value) = ctx
        .header(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .ok_or_else(rejected)?;
    if !scheme.eq_ignore_ascii_case("bearer") || value.is_empty() {
        return Err(rejected());
    }
    Ok((&origin.0, digest(value)))
}

fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

fn random_identifier() -> Result<String, ConnectError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| registry_unavailable())?;
    Ok(hex::encode(bytes))
}

fn now_ms() -> Result<i64, ConnectError> {
    worker_epoch_ms(SystemTime::now())
}

fn worker_epoch_ms(time: SystemTime) -> Result<i64, ConnectError> {
    crate::unix_epoch_milliseconds(time).ok_or_else(registry_unavailable)
}

fn registry_unavailable() -> ConnectError {
    ConnectError::unavailable("Worker registration is unavailable")
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod team_directory_tests;
