//! Authentication and RPC transport for enrolled Workers.

mod continuation;
mod direct_delivery;
mod formation_entry;
mod managed_restart;
mod rebind;
mod reconnect;
mod registry;
mod team_messages;

pub use registry::WorkerConnections;
pub(crate) use registry::{SeatingBindingRejection, TaskOfferDispatch};

use std::{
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
    ENROLLMENT_CAPABILITY, ENROLLMENT_CREDENTIAL_HEADER, MEMBER_CREDENTIAL_CAPABILITY,
    MEMBER_CREDENTIAL_HEADER, MEMBER_PREPARATION_HEADER, PICKER_VIEW_CAPABILITY,
    WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_INPUT_CAPABILITY,
    WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY,
    WORKER_DELIVERY_RECEIPTS_CAPABILITY, WORKER_DELIVERY_REOFFER_CAPABILITY,
    WORKER_OBSERVATIONS_CAPABILITY,
    azami::v1::{
        BeginDeliveryInputRequest, BeginDeliveryInputResponse, BindDeliverySessionRequest,
        BindDeliverySessionResponse, EnrollRequest, EnrollResponse, Enrollment,
        EnrollmentRejection, EnrollmentScope, EnrollmentService, EnrollmentServiceExt,
        ExchangeMemberCredentialRequest, ExchangeMemberCredentialResponse, HandshakeRejection,
        HandshakeRequest, HandshakeResponse, HandshakeService, HandshakeServiceExt,
        MemberCredentialBinding, MemberCredentialRevision, PeerCompatibility, ReceiptSource,
        ReceiptStage, RecordDeliveryReceiptRequest, RecordDeliveryReceiptResponse,
        ReportDeliveryDeferralRequest, ReportDeliveryDeferralResponse, ReportObservationsRequest,
        ReportObservationsResponse, SubscribeDeliveriesRequest, WorkerConnection,
        WorkerHeartbeatRequest, WorkerHeartbeatResponse, WorkerService, WorkerServiceExt,
        enroll_response, enrollment_rejection, handshake_rejection, handshake_response,
    },
};
use azami_storage::{LedgerError, Storage, WorkerPairingOutcome};
use connectrpc::{Encodable, RequestContext, Response, ServiceRequest, ServiceResult};
use secrecy::{ExposeSecret as _, SecretString};
use sha2::{Digest as _, Sha256};

use crate::{
    ServerPhase,
    observations::ObservationProjection,
    worker_access::{
        MemberBinding, MemberCredentials, PendingMemberCredential, PreparationRejection,
        WorkerManagement,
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
type WindowNoticeWriteGate =
    tokio::sync::mpsc::UnboundedSender<(String, tokio::sync::oneshot::Sender<()>)>;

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
    before_window_notice_write: Mutex<Option<WindowNoticeWriteGate>>,
    direct_dispatch: Arc<direct_delivery::DirectDispatchState>,
    managed_launches: Mutex<managed_restart::ManagedLaunches>,
    lifetimes: ServerCredentialLifetimes,
    delivery_input_timing: DeliveryInputTiming,
    hashes: crate::config::TokenHashes,
    rebind_epoch: Option<String>,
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
            before_window_notice_write: Mutex::default(),
            direct_dispatch: Arc::default(),
            managed_launches: Mutex::default(),
            lifetimes,
            delivery_input_timing: DeliveryInputTiming::default(),
            hashes,
            rebind_epoch: random_identifier().ok(),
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
        let recovery = self.connections.recover_deliveries(
            Arc::clone(&self.storage),
            Arc::clone(&self.lifecycle),
            node.to_owned(),
            generation.to_owned(),
            (credential.0.to_owned(), credential.1),
            admission_wait,
        );
        let stream =
            futures_util::stream::select_with_strategy(subscription, recovery, |_: &mut ()| {
                futures_util::stream::PollNext::Left
            });
        if let Some(mut phase) = self.server_phase.clone() {
            use futures_util::StreamExt as _;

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

    pub(crate) fn has_local_enrollment_authority(&self) -> bool {
        self.local_enrollment_authority.is_some()
    }

    fn enrolled_client_bearer(&self, headers: &HeaderMap) -> Option<[u8; 32]> {
        use subtle::ConstantTimeEq as _;
        let credential = digest(crate::bearer_token(headers)?);
        (!self
            .hashes
            .client
            .is_some_and(|legacy| bool::from(legacy.ct_eq(&credential))))
        .then_some(credential)
    }

    pub(crate) async fn enrolled_operator(
        &self,
        headers: &HeaderMap,
        extensions: &axum::http::Extensions,
    ) -> Result<RunPrincipal, MemberAuthFailure> {
        let origin = extensions
            .get::<RequestOrigin>()
            .ok_or(MemberAuthFailure::Rejected)?;
        let token = crate::bearer_token(headers).ok_or(MemberAuthFailure::Rejected)?;
        let credential = digest(token);
        if self
            .storage
            .authenticate_enrolled_client(&origin.0, &credential)
            .await
            == Ok(true)
        {
            Ok(RunPrincipal::deployment_operator())
        } else {
            Err(MemberAuthFailure::Rejected)
        }
    }

    async fn operator_for_context(
        &self,
        ctx: &RequestContext,
    ) -> Result<RunPrincipal, MemberAuthFailure> {
        match crate::bearer_principal(self.hashes, ctx.headers()) {
            Ok(principal @ RunPrincipal::Operator { .. }) => Ok(principal),
            Ok(_) => Err(MemberAuthFailure::Rejected),
            Err(_) => {
                self.enrolled_operator(ctx.headers(), ctx.extensions())
                    .await
            }
        }
    }

    pub(crate) async fn context_principal(
        &self,
        headers: &HeaderMap,
        extensions: &axum::http::Extensions,
        allow_ended: bool,
    ) -> Result<RunPrincipal, MemberAuthFailure> {
        match self.authenticate_member(headers, allow_ended).await {
            Err(MemberAuthFailure::Rejected) => {
                match crate::bearer_principal(self.hashes, headers) {
                    Ok(principal) => Ok(principal),
                    Err(_) => self.enrolled_operator(headers, extensions).await,
                }
            }
            outcome => outcome,
        }
    }

    pub(crate) fn router(self: Arc<Self>, tls: bool) -> Router {
        let service = HandshakeServiceExt::register(Arc::clone(&self), connectrpc::Router::new());
        let service = EnrollmentServiceExt::register(Arc::clone(&self), service);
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
        let manager = crate::authenticated_api(
            Router::new()
                .route("/worker/pairing", axum::routing::post(grant_pairing))
                .route(
                    "/worker/registrations/{node}",
                    axum::routing::delete(revoke_worker),
                )
                .with_state(Arc::clone(&self)),
            self.hashes,
        );
        let router = Router::new()
            .route_service("/azami.v1.HandshakeService/Handshake", service.clone())
            .route_service("/azami.v1.EnrollmentService/Enroll", service.clone());
        let router = if enable_codes {
            router.route_service("/azami.v1.CodeEnrollmentService/{method}", service.clone())
        } else {
            router
        };
        let router = if tls {
            router.merge(Arc::clone(&self).enrollment_management())
        } else {
            router
        };
        with_request_origin(
            router
                .route_service("/azami.v1.DirectDeliveryService/{method}", service.clone())
                .route_service("/azami.v1.WorkerService/{method}", service)
                .merge(manager)
                .layer(axum::Extension(self)),
            tls,
        )
    }

    pub(crate) async fn grant_pairing(
        &self,
        _: &WorkerManagement,
        origin: &str,
        authority: &[u8; 32],
    ) -> Result<(String, SecretString), ConnectError> {
        let node_id = random_identifier()?;
        let pairing = SecretString::from(random_identifier()?);
        let created = self
            .storage
            .create_worker_pairing_with_authority(
                &node_id,
                origin,
                &digest(pairing.expose_secret()),
                self.lifetimes.worker_pairing_link(),
                Some(authority),
            )
            .await
            .map_err(|_| registry_unavailable())?;
        if !created {
            return Err(registry_unavailable());
        }
        Ok((node_id, pairing))
    }

    pub(crate) async fn revoke(
        &self,
        _: &WorkerManagement,
        node_id: &str,
        authority: Option<&[u8; 32]>,
    ) -> Result<bool, ConnectError> {
        let _admission = self.admission.lock().await;
        let changed = self
            .storage
            .revoke_worker_registration_with_authority(node_id, authority)
            .await
            .map_err(|_| registry_unavailable())?;
        if changed {
            let _observations = self.connections.create_observations.write().await;
            self.connections.revoke(node_id);
        }
        Ok(changed)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) async fn revoke_worker_locally(
        &self,
        origin: &str,
        node: &str,
        authority: &[u8; 32],
    ) -> Result<bool, azami_storage::LedgerError> {
        let _admission = self.admission.lock().await;
        let changed = self
            .storage
            .revoke_worker_as_bootstrap(node, origin, authority)
            .await?;
        if changed {
            let _observations = self.connections.create_observations.write().await;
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
        if self.connections.stock_codex_retired()
            && azami_storage::is_stock_codex_session(&binding.session_id)
        {
            return Err(stock_codex_rejected());
        }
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

fn stock_codex_rejected() -> ConnectError {
    ConnectError::permission_denied(azami_protocol::CODEX_OWNED_LAUNCH_REQUIRED)
}

fn member_binding_rejected() -> ConnectError {
    ConnectError::permission_denied("Member binding is no longer current")
}

fn worker_peer(
    member_credentials_supported: bool,
    delivery_receipts_supported: bool,
) -> PeerCompatibility {
    let mut capabilities = vec![
        ENROLLMENT_CAPABILITY.to_owned(),
        WORKER_CONNECTION_CAPABILITY.to_owned(),
        WORKER_OBSERVATIONS_CAPABILITY.to_owned(),
        azami_protocol::WORKER_OWNED_OBSERVATIONS_CAPABILITY.to_owned(),
        azami_protocol::WORKER_OWNED_CODEX_CAPABILITY.to_owned(),
        azami_protocol::WORKER_GENERATION_ONLY_CAPABILITY.to_owned(),
        azami_protocol::WORKER_OBSERVATION_CONTINUITY_CAPABILITY.to_owned(),
        PICKER_VIEW_CAPABILITY.to_owned(),
        azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY.to_owned(),
        azami_protocol::WORKER_ENROLLMENT_INSPECTION_CAPABILITY.to_owned(),
        azami_protocol::RUN_MEMBER_STATUS_CAPABILITY.to_owned(),
    ];
    if member_credentials_supported {
        capabilities.push(azami_protocol::WORKER_WINDOW_RECONNECT_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_DIRECT_DELIVERY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CODEX_DELIVERY_CHECKS_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CODEX_AWAITING_PICKUP_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_SEATING_NOTICE_CAPABILITY.to_owned());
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
        capabilities.push(WORKER_DELIVERY_INPUT_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CONTINUATION_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_REOFFER_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_RETIREMENT_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_PAYLOAD_SIZE_CAPABILITY.to_owned());
        capabilities.push(azami_protocol::WORKER_COORDINATOR_GUIDE_CAPABILITY.to_owned());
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
            } else if !offered.capabilities.iter().any(|capability| {
                matches!(
                    capability.as_str(),
                    ENROLLMENT_CAPABILITY | azami_protocol::CODE_ENROLLMENT_CAPABILITY
                )
            }) && crate::bearer_principal(self.hashes, ctx.headers()).is_err()
            {
                // Negotiation carries no Run data. The ReadRunStatus route
                // alone can use an ended coordinator credential afterward.
                self.context_principal(ctx.headers(), ctx.extensions(), true)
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
                    "azami config explain",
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
            self.connections.negotiate_owned_codex(&capabilities)?;
            self.connections.connect_generation(
                &node_id,
                &generation,
                Some(credential),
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
            response.worker = WorkerConnection {
                node_id,
                generation,
                ..WorkerConnection::default()
            }
            .into();
        }
        Response::ok(response)
    }
}

impl EnrollmentService for WorkerTransport {
    async fn enroll<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, EnrollRequest>,
    ) -> ServiceResult<impl Encodable<EnrollResponse> + Send + use<'a>> {
        let (origin, pairing) = request_credential(&ctx)?;
        let reject = |code: enrollment_rejection::Code| {
            Response::new(EnrollResponse {
                outcome: Some(enroll_response::Outcome::Rejection(Box::new(
                    EnrollmentRejection {
                        code: code.into(),
                        ..EnrollmentRejection::default()
                    },
                ))),
                ..EnrollResponse::default()
            })
        };
        if request.to_owned_message().scope != EnrollmentScope::Worker {
            return Ok(reject(enrollment_rejection::Code::ScopeMismatch));
        }
        let credential = SecretString::from(random_identifier()?);
        let mut header = HeaderValue::from_str(credential.expose_secret())
            .map_err(|_| registry_unavailable())?;
        header.set_sensitive(true);
        let _admission = self.admission.lock().await;
        let redemption = self
            .storage
            .redeem_worker_pairing(origin, &pairing, &digest(credential.expose_secret()))
            .await
            .map_err(|_| registry_unavailable())?;
        use enrollment_rejection::Code;
        let node_id = match redemption {
            WorkerPairingOutcome::Enrolled(node) => node,
            WorkerPairingOutcome::Invalid => return Ok(reject(Code::PairingInvalid)),
            WorkerPairingOutcome::Expired => return Ok(reject(Code::PairingExpired)),
            WorkerPairingOutcome::Revoked => return Ok(reject(Code::PairingRevoked)),
        };
        Ok(Response::new(EnrollResponse {
            outcome: Some(enroll_response::Outcome::Enrolled(Box::new(Enrollment {
                scope: EnrollmentScope::Worker.into(),
                node_id: Some(node_id),
                ..Enrollment::default()
            }))),
            ..EnrollResponse::default()
        })
        .with_header(ENROLLMENT_CREDENTIAL_HEADER, header))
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
                for (pane, window) in &windows {
                    self.complete_observed_window(
                        &node,
                        generation,
                        pane,
                        window,
                        (origin, &digest),
                    )
                    .await;
                }
            }
            self.push_direct_node(&node, None).await;
        } else if let Err(error) = self
            .storage
            .resume_legacy_message_notices(&node, (origin, &digest))
            .await
        {
            tracing::debug!(%error, "Could not restore waiting notices for an older Worker");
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
        drop(admission);
        self.retry_window_sessions(&node, &generation, (origin, &digest))
            .await;
        self.maintain_direct_offers(&node, &generation).await;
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
        let Some((generation, revision)) = current else {
            return Err(if seats.is_empty() {
                member_binding_rejected()
            } else {
                ConnectError::unavailable(MEMBER_OBSERVATION_UNAVAILABLE)
            });
        };
        if initial.is_some_and(|original| original != (generation.clone(), revision.clone())) {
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
            connection_generation: generation,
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
        let token = self
            .with_current_member_seat(
                request_credential(&ctx)?,
                snapshot,
                |seat, generation, projection| {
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
                        .ok_or_else(|| {
                            ConnectError::permission_denied(MEMBER_OBSERVATION_CHANGED)
                        })?;
                    members
                        .issue(authorization, seat, projection, now)
                        .map_err(|_| registry_unavailable())?
                        .ok_or_else(member_binding_rejected)
                },
            )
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
        let reconnects = match &request.report {
            Some(Report::Snapshot(snapshot)) => snapshot
                .panes
                .iter()
                .filter_map(reconnect::observed_reconnect)
                .collect(),
            Some(Report::PaneUpdated(pane)) => reconnect::observed_reconnect(pane)
                .into_iter()
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let snapshot = match &request.report {
            Some(Report::Snapshot(snapshot)) => Some(snapshot),
            _ => None,
        };
        let notice_transport = (snapshot.is_some() || request.native_window_closed)
            .then(|| ctx.extensions().get::<Arc<WorkerTransport>>())
            .flatten()
            .filter(|transport| transport.window_task_notice_renderer.is_some());
        let read_seats = notice_transport.is_some()
            && (request.native_window_closed
                || snapshot.is_some_and(|snapshot| {
                    self.connections
                        .with_active_projection(&node, |current, projection| {
                            current == generation
                                && projection.snapshot_may_lose_window(
                                    snapshot
                                        .panes
                                        .iter()
                                        .filter_map(|pane| pane.window_id.as_deref()),
                                )
                        })
                        == Some(true)
                }));
        let seated = if read_seats {
            match self.storage.seated_window_ids(&node).await {
                Ok(seated) => Some(seated),
                Err(error) => {
                    tracing::warn!(%error, "Could not read seated windows for a loss notice");
                    None
                }
            }
        } else {
            // A complete unchanged layout establishes or refreshes the baseline.
            snapshot
                .filter(|_| notice_transport.is_some())
                .map(|_| Default::default())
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
                seated.as_ref(),
            ),
            _ => None,
        });
        drop(authorization);
        drop(_observations);
        drop(_admission);
        if matches!(response.outcome, Some(azami_protocol::azami::v1::report_observations_response::Outcome::AcceptedSequence(accepted)) if accepted == sequence)
        {
            for mut request in reconnects {
                request.connection_generation.clone_from(&generation);
                if let Err(error) = self.reconnect_observed_seat(&ctx, request).await {
                    tracing::warn!(%error, "Could not recover a seat from the current observation");
                }
            }
        }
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
            for pane in after.keys().chain(
                before
                    .iter()
                    .flat_map(|panes| panes.keys())
                    .filter(|pane| !after.contains_key(*pane)),
            ) {
                if before.as_ref().and_then(|panes| panes.get(pane)) == after.get(pane) {
                    continue;
                }
                if let Some(window) = after.get(pane) {
                    self.complete_observed_window(
                        &node,
                        &generation,
                        pane,
                        window,
                        (origin, &digest),
                    )
                    .await;
                    let previous = before.as_ref().and_then(|windows| windows.get(pane));
                    if let Some(session) = &window.session
                        && previous.is_none_or(|prior| {
                            prior.session != window.session || prior.window_id != window.window_id
                        })
                    {
                        self.rebind_observed_window(
                            &node,
                            &generation,
                            pane,
                            session,
                            (origin, &digest),
                        )
                        .await;
                    }
                }
                self.connections
                    .retry_direct_window(&node, &generation, pane);
                if before.is_some() {
                    self.push_direct_node(&node, Some(pane)).await;
                }
            }
            if before.is_none() {
                // The first current snapshot can also establish missing windows.
                self.push_direct_node(&node, None).await;
            }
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
        if self.connections.stock_codex_retired()
            && azami_storage::is_stock_codex_session(&request.session_id)
        {
            return Err(ConnectError::failed_precondition(
                "delivery_receipt_evidence_invalid",
            ));
        }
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
                        Ok(gate)
                    }
                },
            )
            .await;
        // An Operator who observes the durable row first may already have
        // started a conservative wait. Neither observation precedes commit.
        let admission = self
            .connections
            .observe_committed_input_admission(&delivery, committed, Instant::now)
            .map_err(|error| match error {
                LedgerError::DeliveryTransition(
                    azami_formation::TransitionError::InvalidDeliveryDestination,
                ) => ConnectError::failed_precondition("delivery_destination_changed"),
                error => delivery_receipt_error(error.into()),
            })?
            .ok_or_else(|| delivery_receipt_error(DeliveryReceiptError::UnknownDelivery))?;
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
            .await?;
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
                    _ => return Err(invalid()),
                };
                if admission_event_id.is_some_and(|id| id.trim().is_empty())
                    || (admission_event_id.is_none() && reason != Reason::DeadlineExpired)
                {
                    return Err(invalid());
                }
                Some(azami_formation::DeliveryNonSubmissionReport {
                    admission_event_id,
                    details: azami_formation::DeliveryNonSubmission { route, reason },
                })
            }
            None if admission_event_id.is_none() => None,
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
                        self.connections
                            .verify_delivery_route(binding, &request.connection_generation)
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
        self.connections.delivery_capacity_progress(
            &node,
            &request.connection_generation,
            &id,
            reason == DeliveryDeferralReason::WorkerAtCapacity,
        );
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
            (Some(ReceiptStage::Received), Some(ReceiptSource::Worker), None, None) => {
                DeliveryReceiptEvidence::PaneHandoff
            }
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
            !matches!(evidence, DeliveryReceiptEvidence::PaneHandoff),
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
                return Err(ConnectError::failed_precondition(
                    "delivery_receipt_evidence_invalid",
                ));
            };
            if hook.token_digest != reference_digest {
                return Err(ConnectError::failed_precondition(
                    "delivery_receipt_evidence_invalid",
                ));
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
                .ok_or_else(|| {
                    ConnectError::failed_precondition("delivery_receipt_evidence_invalid")
                })?
        } else {
            DeliveryId(receipt.delivery_id)
        };
        let command = DeliveryCommand {
            command_id: &request.command_id,
            delivery: &delivery,
            occurred_at: now_ms()?,
        };
        let event_id = self
            .lifecycle
            .record_delivery_receipt_with_credential(
                (&node, Some((origin, &digest))),
                &command,
                source_at,
                evidence,
                Some(&|binding| self.connections.verify_delivery_route(binding, generation)),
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
        self.connections.forget_input_admission(&delivery);
        self.connections
            .delivery_capacity_progress(&node, generation, &delivery, false);
        Response::ok(RecordDeliveryReceiptResponse {
            event_id,
            ..Default::default()
        })
    }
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

async fn grant_pairing(
    axum::extract::State(transport): axum::extract::State<Arc<WorkerTransport>>,
    headers: HeaderMap,
    axum::Extension(origin): axum::Extension<RequestOrigin>,
) -> Result<axum::response::Response, ConnectError> {
    use axum::response::IntoResponse as _;
    let principal = crate::bearer_principal(transport.hashes, &headers).map_err(|_| {
        ConnectError::permission_denied("Worker management requires a deployment Operator")
    })?;
    let manager = worker_manager(&principal)?;
    let authority = transport.hashes.client.ok_or_else(registry_unavailable)?;
    let (node, pairing) = transport
        .grant_pairing(&manager, &origin.0, &authority)
        .await?;
    let mut secret =
        HeaderValue::from_str(pairing.expose_secret()).map_err(|_| registry_unavailable())?;
    secret.set_sensitive(true);
    let node = HeaderValue::from_str(&node).map_err(|_| registry_unavailable())?;
    Ok((
        axum::http::StatusCode::CREATED,
        [
            (ENROLLMENT_CREDENTIAL_HEADER, secret),
            ("azami-worker-node", node),
            (
                header::CACHE_CONTROL.as_str(),
                HeaderValue::from_static("no-store"),
            ),
        ],
    )
        .into_response())
}

async fn revoke_worker(
    axum::extract::State(transport): axum::extract::State<Arc<WorkerTransport>>,
    axum::Extension(origin): axum::Extension<RequestOrigin>,
    headers: HeaderMap,
    axum::extract::Path(node): axum::extract::Path<String>,
) -> Result<axum::http::StatusCode, ConnectError> {
    if transport.local_enrollment_authority.is_some() {
        let denied =
            || ConnectError::permission_denied("Worker management requires an enrolled Operator");
        if transport.enrollment_origin.as_deref() != Some(origin.0.as_str()) {
            return Err(denied());
        }
        let credential = transport
            .enrolled_client_bearer(&headers)
            .ok_or_else(denied)?;
        if transport
            .storage
            .enrolled_client_id(&origin.0, &credential)
            .await
            .map_err(|_| registry_unavailable())?
            .is_none()
        {
            return Err(denied());
        }
        let _admission = transport.admission.lock().await;
        let changed = transport
            .storage
            .revoke_worker_as_client(&node, &origin.0, &credential)
            .await
            .map_err(|error| match error {
                azami_storage::LedgerError::RunActorRequired => denied(),
                _ => registry_unavailable(),
            })?;
        if changed {
            let _observations = transport.connections.create_observations.write().await;
            transport.connections.revoke(&node);
        }
    } else {
        let principal = crate::bearer_principal(transport.hashes, &headers).map_err(|_| {
            ConnectError::permission_denied("Worker management requires a deployment Operator")
        })?;
        let manager = worker_manager(&principal)?;
        let authority = transport.hashes.client.ok_or_else(registry_unavailable)?;
        transport.revoke(&manager, &node, Some(&authority)).await?;
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

fn worker_manager(
    principal: &azami_application::RunPrincipal,
) -> Result<WorkerManagement, ConnectError> {
    use crate::worker_access::WorkerPrincipal;
    let principal = match principal {
        azami_application::RunPrincipal::Operator { .. } => WorkerPrincipal::Operator,
        azami_application::RunPrincipal::Worker => WorkerPrincipal::Worker,
        azami_application::RunPrincipal::Member { .. } => WorkerPrincipal::Member,
    };
    WorkerManagement::authorize(principal)
        .ok_or_else(|| ConnectError::permission_denied("Worker management requires an Operator"))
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
    let rejected = || ConnectError::unauthenticated("Worker or pairing credential required");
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
