//! Authentication and RPC transport for enrolled Workers.

mod registry;

pub(crate) use registry::SeatingBindingRejection;
pub use registry::WorkerConnections;

use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use azami_protocol::azami::v1::Delivery;
use connectrpc::{ConnectError, ErrorDetail, ServiceStream};
use tokio::time::Instant;

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
};
use azami_application::{
    DeliveryCommand, DeliveryReceiptError, DeliveryReceiptEvidence, RunLifecycle, RunPrincipal,
};
use azami_config::{DeliveryInputTiming, ServerCredentialLifetimes};
use azami_formation::{
    DeliveryDeferralReason, DeliveryHookEvidence, DeliveryId, DeliveryInputBinding, MemberId,
    RoleId, Run, RunId,
};
use azami_protocol::{
    ENROLLMENT_CAPABILITY, ENROLLMENT_CREDENTIAL_HEADER, MEMBER_CREDENTIAL_CAPABILITY,
    MEMBER_CREDENTIAL_HEADER, MEMBER_PREPARATION_HEADER, PICKER_VIEW_CAPABILITY,
    WORKER_CONNECTION_CAPABILITY, WORKER_DELIVERY_INPUT_CAPABILITY,
    WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_DELIVERY_RECEIPTS_CAPABILITY,
    WORKER_DELIVERY_REOFFER_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY,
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
    observations::ObservationProjection,
    worker_access::{MemberBinding, MemberCredentials, PendingMemberCredential, WorkerManagement},
};

#[derive(Clone)]
struct RequestOrigin(String);

pub(crate) enum MemberAuthFailure {
    Rejected,
    Unavailable,
    RunEnded,
}

impl MemberAuthFailure {
    pub(crate) fn rpc_error(self) -> ConnectError {
        match self {
            Self::Rejected => ConnectError::unauthenticated("Caller credential rejected"),
            Self::Unavailable => {
                ConnectError::unavailable("Member authorization state unavailable")
            }
            Self::RunEnded => {
                ConnectError::unauthenticated("run_ended").with_detail(ErrorDetail::from_message(
                    "azami.v1.MemberRunEnded",
                    &azami_protocol::azami::v1::MemberRunEnded::default(),
                ))
            }
        }
    }

    pub(crate) fn status(self) -> StatusCode {
        match self {
            Self::Rejected | Self::RunEnded => StatusCode::UNAUTHORIZED,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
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
    fn eligible_binding(run: &Run, member: &MemberId) -> Option<MemberBinding> {
        MemberBinding::from_run(run, member)
            .or_else(|| MemberBinding::ended_coordinator(run, member))
    }

    fn matches(run: &Run, binding: &MemberBinding, role: &RoleId, ended: bool) -> bool {
        let member = MemberId(binding.member_id.clone());
        run.is_ended() == ended
            && run.member_role(&member) == Some(role)
            && Self::eligible_binding(run, &member).as_ref() == Some(binding)
    }
}

/// Handles the authenticated Worker protocol and its durable enrollment boundary.
pub(crate) struct WorkerTransport {
    storage: Arc<Storage>,
    pub(crate) connections: Arc<WorkerConnections>,
    pub(crate) lifecycle: Arc<RunLifecycle>,
    members: Mutex<MemberCredentials>,
    lifetimes: ServerCredentialLifetimes,
    delivery_input_timing: DeliveryInputTiming,
    hashes: crate::config::TokenHashes,
    admission: tokio::sync::Mutex<()>,
    server_phase: Option<tokio::sync::watch::Receiver<crate::ServerPhase>>,
}

impl WorkerTransport {
    pub(crate) fn new(
        storage: Arc<Storage>,
        lease_timeout: Duration,
        lifetimes: ServerCredentialLifetimes,
        hashes: crate::config::TokenHashes,
    ) -> Self {
        Self {
            lifecycle: Arc::new(RunLifecycle::new(Arc::clone(&storage))),
            storage,
            connections: Arc::new(WorkerConnections::new(lease_timeout)),
            members: Mutex::default(),
            lifetimes,
            delivery_input_timing: DeliveryInputTiming::default(),
            hashes,
            admission: tokio::sync::Mutex::new(()),
            server_phase: None,
        }
    }

    pub(crate) fn with_server_phase(
        mut self,
        phase: tokio::sync::watch::Receiver<crate::ServerPhase>,
    ) -> Self {
        self.server_phase = Some(phase);
        self
    }

    fn subscribe_node_deliveries(
        &self,
        node: &str,
        generation: &str,
        credential: (&str, [u8; 32]),
        admission_wait: Duration,
    ) -> Result<ServiceStream<Delivery>, ConnectError> {
        let subscription = self.connections.subscribe(node, generation)?;
        let recovery = self.connections.recover_deliveries(
            Arc::clone(&self.storage),
            Arc::clone(&self.lifecycle),
            node.to_owned(),
            generation.to_owned(),
            (credential.0.to_owned(), credential.1),
            admission_wait,
        );
        let stream = futures_util::stream::select(subscription, recovery);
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

    pub(crate) fn router(self: Arc<Self>, tls: bool) -> Router {
        let service = HandshakeServiceExt::register(Arc::clone(&self), connectrpc::Router::new());
        let service = EnrollmentServiceExt::register(Arc::clone(&self), service);
        let service = WorkerServiceExt::register(Arc::clone(&self), service).into_axum_service();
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
        Router::new()
            .route_service("/azami.v1.HandshakeService/Handshake", service.clone())
            .route_service("/azami.v1.EnrollmentService/Enroll", service.clone())
            .route_service("/azami.v1.WorkerService/{method}", service)
            .merge(manager)
            .layer(middleware::from_fn(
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
                        if let Some(origin) = azami_config::canonical_worker_origin(&format!(
                            "{scheme}://{authority}"
                        )) {
                            request.extensions_mut().insert(RequestOrigin(origin));
                        }
                    }
                    next.run(request).await
                },
            ))
    }

    pub(crate) async fn grant_pairing(
        &self,
        _: &WorkerManagement,
        origin: &str,
    ) -> Result<(String, SecretString), ConnectError> {
        let node_id = random_identifier()?;
        let pairing = SecretString::from(random_identifier()?);
        let created = self
            .storage
            .create_worker_pairing(
                &node_id,
                origin,
                &digest(pairing.expose_secret()),
                self.lifetimes.worker_pairing_link(),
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
    ) -> Result<bool, ConnectError> {
        let _admission = self.admission.lock().await;
        let changed = self
            .storage
            .revoke_worker_registration(node_id)
            .await
            .map_err(|_| registry_unavailable())?;
        if changed {
            self.connections.revoke(node_id);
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
        let (run, sequence) = self
            .lifecycle
            .load_run_snapshot(&RunId(binding.run_id))
            .await
            .map_err(|_| registry_unavailable())?
            .ok_or_else(member_binding_rejected)?;
        let member = MemberId(binding.member_id);
        let binding = MemberSeatSnapshot::eligible_binding(&run, &member)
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
        self.storage
            .with_member_credential_snapshot(
                (snapshot.run, snapshot.sequence),
                &seat.node_id,
                origin,
                &digest,
                |current| {
                    MemberSeatSnapshot::matches(current, seat, &snapshot.role, snapshot.ended)
                },
                || {
                    let observation_unavailable =
                        || ConnectError::unavailable("The Worker observation is not ready");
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
                LedgerError::SeatBindingChanged => member_binding_rejected(),
                _ => registry_unavailable(),
            })?
    }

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
        let run = self
            .lifecycle
            .load_run(&run_id)
            .await
            .map_err(|_| MemberAuthFailure::Unavailable)?
            .ok_or(MemberAuthFailure::Rejected)?;
        let seat =
            MemberBinding::occupant_binding(&run, &member).ok_or(MemberAuthFailure::Rejected)?;
        let accepted = self
            .connections
            .with_active_projection(&seat.node_id, |_, projection| {
                self.members
                    .lock()
                    .expect("Member credentials mutex")
                    .authenticate(&token, &seat, projection, std::time::Instant::now())
            });
        if accepted != Some(true) {
            return Err(MemberAuthFailure::Rejected);
        }
        if run.is_ended()
            && (!allow_ended_coordinator
                || MemberBinding::ended_coordinator(&run, &member).is_none())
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
        })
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
        ENROLLMENT_CAPABILITY.to_owned(),
        WORKER_CONNECTION_CAPABILITY.to_owned(),
        WORKER_OBSERVATIONS_CAPABILITY.to_owned(),
        PICKER_VIEW_CAPABILITY.to_owned(),
    ];
    if member_credentials_supported {
        capabilities.push(MEMBER_CREDENTIAL_CAPABILITY.to_owned());
    }
    if delivery_receipts_supported {
        capabilities.push(WORKER_DELIVERY_RECEIPTS_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_OFFERS_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_INPUT_CAPABILITY.to_owned());
        capabilities.push(WORKER_DELIVERY_REOFFER_CAPABILITY.to_owned());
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
        let peer = worker_peer(
            self.storage.supports_member_credentials(),
            self.storage.supports_delivery_receipts(),
        );
        if request.worker.as_option().is_none() {
            if offered
                .capabilities
                .iter()
                .any(|capability| capability == MEMBER_CREDENTIAL_CAPABILITY)
            {
                self.authenticate(&ctx).await?;
            } else if !offered
                .capabilities
                .iter()
                .any(|capability| capability == ENROLLMENT_CAPABILITY)
                && crate::bearer_principal(self.hashes, ctx.headers()).is_err()
            {
                // Negotiation carries no Run data. The ReadRunStatus route
                // alone can use an ended coordinator credential afterward.
                self.authenticate_member(ctx.headers(), true)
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
            let node_id = self.authenticate(&ctx).await?;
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
            let generation = random_identifier()?;
            self.connections.connect(
                &node_id,
                &generation,
                worker.resources.into_option().unwrap_or_default(),
                offered.capabilities,
            );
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
    async fn subscribe_deliveries(
        &self,
        ctx: RequestContext,
        request: ServiceRequest<'_, SubscribeDeliveriesRequest>,
    ) -> ServiceResult<ServiceStream<impl Encodable<Delivery> + Send + use<>>> {
        let _admission = self.admission.lock().await;
        let (origin, digest) = request_credential(&ctx)?;
        let node = self.authenticate_credential(origin, &digest).await?;
        if self
            .server_phase
            .as_ref()
            .is_some_and(|phase| *phase.borrow() == crate::ServerPhase::Draining)
        {
            return Err(ConnectError::unavailable("Server is draining"));
        }
        let request = request.to_owned_message();
        let generation = request
            .connection_generation
            .as_deref()
            .ok_or_else(|| ConnectError::failed_precondition("Worker handshake required"))?;
        let (lease_ms, grace_ms) = self.delivery_input_timing.millis();
        // A Worker may already have a Delivery in progress when recovery offers
        // arrive. Allow the default Worker Delivery budget plus the admission
        // lease and settlement grace before advancing past a stalled offer.
        let recovery_wait =
            Duration::from_secs(30) + Duration::from_millis((lease_ms + grace_ms).unsigned_abs());
        let subscription =
            self.subscribe_node_deliveries(&node, generation, (origin, digest), recovery_wait)?;
        tracing::info!(event = "worker_connected", node_id = %node, connection_generation = %generation);
        Response::ok(subscription)
    }

    async fn worker_heartbeat<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, WorkerHeartbeatRequest>,
    ) -> ServiceResult<impl Encodable<WorkerHeartbeatResponse> + Send + use<'a>> {
        let _admission = self.admission.lock().await;
        let node = self.authenticate(&ctx).await?;
        self.connections
            .renew(&node, &request.to_owned_message().connection_generation)?;
        Response::ok(WorkerHeartbeatResponse::default())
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
                        .ok_or_else(member_binding_rejected)?;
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
                    let authorization = members
                        .take_preparation(seat, proof, now)
                        .filter(|pending| {
                            revision.binding_token == pending.revision().opaque_token()
                        })
                        .and_then(|pending| {
                            pending.confirm(&node, seat, seat, projection, now, self.lifetimes)
                        })
                        .ok_or_else(member_binding_rejected)?;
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
        let node = self.authenticate(&ctx).await?;
        Response::ok(
            self.connections
                .report_observations(&node, request.to_owned_message())?,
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
        let evidence = hook_evidence(request.session_id, &request.token_digest)?;
        let event_id = self
            .lifecycle
            .bind_delivery_session_with_credential(
                (&node, Some((origin, &digest))),
                &command,
                evidence,
                request.native_session_id,
                Some(&request.connection_generation),
                || {
                    self.connections
                        .confirm_delivery_generation(&node, &request.connection_generation)
                },
            )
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
        if !self
            .connections
            .capabilities(&node, &request.connection_generation)
            .map_err(|_| {
                delivery_receipt_error(LedgerError::WorkerDeliveryConnectionExpired.into())
            })?
            .iter()
            .any(|capability| capability == WORKER_DELIVERY_INPUT_CAPABILITY)
        {
            return Err(ConnectError::failed_precondition(
                "Worker Delivery input capability required",
            ));
        }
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
            .append_delivery_input_with_credential(
                &delivery,
                &node,
                DeliveryInputBinding {
                    generation: &request.connection_generation,
                    expected_session_id: &request.expected_session_id,
                    bind_event_id: &request.bind_event_id,
                },
                timing,
                Some((origin, &digest)),
                || {
                    self.connections
                        .confirm_input_subscription(&node, &request.connection_generation)
                },
            )
            .await;
        // An Operator who observes the durable row first may already have
        // started a conservative wait. Neither observation precedes commit.
        let event_id = self
            .connections
            .observe_committed_input_admission(&delivery, committed, Instant::now)
            .map_err(|error| match error {
                LedgerError::DeliveryTransition(
                    azami_formation::TransitionError::InvalidDeliveryDestination,
                ) => ConnectError::failed_precondition("delivery_destination_changed"),
                error => delivery_receipt_error(error.into()),
            })?
            .ok_or_else(|| delivery_receipt_error(DeliveryReceiptError::UnknownDelivery))?;
        Response::ok(BeginDeliveryInputResponse {
            admission_event_id: event_id,
            validity_ms: u64::try_from(timing.0).expect("validated input lease"),
            ..Default::default()
        })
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
        if !self
            .connections
            .capabilities(&node, &request.connection_generation)
            .map_err(|_| {
                delivery_receipt_error(LedgerError::WorkerDeliveryConnectionExpired.into())
            })?
            .iter()
            .any(|id| id == WORKER_DELIVERY_OFFERS_CAPABILITY)
        {
            return Err(ConnectError::failed_precondition(
                "Worker Delivery offer capability required",
            ));
        }
        use azami_protocol::azami::v1::DeliveryDeferralReason as WireReason;
        let reason = match request.reason.as_known() {
            Some(WireReason::NoEligibleNativeRoute) => {
                DeliveryDeferralReason::NoEligibleNativeRoute
            }
            Some(WireReason::ObservationUnavailable) => {
                DeliveryDeferralReason::ObservationUnavailable
            }
            Some(WireReason::BindingChanged) => DeliveryDeferralReason::BindingChanged,
            Some(WireReason::WorkerAtCapacity) => DeliveryDeferralReason::WorkerAtCapacity,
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
        let id = DeliveryId(request.delivery_id);
        let command = DeliveryCommand {
            delivery: &id,
            command_id: &request.command_id,
            occurred_at: now_ms()?,
        };
        let event_id = self
            .lifecycle
            .defer_delivery_with_credential(
                (&node, Some((origin, &digest))),
                &command,
                &request.connection_generation,
                reason,
                non_submission,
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
        let evidence = match (
            receipt.stage.as_known(),
            receipt.source.as_known(),
            request.hook_evidence.into_option(),
        ) {
            (Some(ReceiptStage::Received), Some(ReceiptSource::Worker), None) => {
                DeliveryReceiptEvidence::PaneHandoff
            }
            (Some(ReceiptStage::TurnStarted), Some(ReceiptSource::AgentHook), Some(hook)) => {
                DeliveryReceiptEvidence::AgentHook(hook_evidence(
                    hook.session_id,
                    &hook.token_digest,
                )?)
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
            matches!(evidence, DeliveryReceiptEvidence::AgentHook(_)),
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
        let delivery = DeliveryId(receipt.delivery_id);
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
    axum::Extension(principal): axum::Extension<azami_application::RunPrincipal>,
    axum::Extension(origin): axum::Extension<RequestOrigin>,
) -> Result<axum::response::Response, ConnectError> {
    use axum::response::IntoResponse as _;
    let manager = worker_manager(&principal)?;
    let (node, pairing) = transport.grant_pairing(&manager, &origin.0).await?;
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
    axum::Extension(principal): axum::Extension<azami_application::RunPrincipal>,
    axum::extract::Path(node): axum::extract::Path<String>,
) -> Result<axum::http::StatusCode, ConnectError> {
    let manager = worker_manager(&principal)?;
    // Revocation is idempotent for a Node that has already been revoked or removed.
    transport.revoke(&manager, &node).await?;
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

fn request_credential(ctx: &RequestContext) -> Result<(&str, [u8; 32]), ConnectError> {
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
mod tests {
    use super::*;
    use azami_formation::SeatBinding;
    use azami_protocol::azami::v1::{
        ObservationContinuityReason, ObservedPane, ObservedSession, SeatingIssue,
        SeatingIssueReason, SeatingRecoveryAction, WorkerResources, report_observations_request,
        report_observations_response,
    };
    use futures_util::StreamExt as _;

    #[test]
    fn worker_clock_error_is_unavailable() {
        let epoch = std::time::UNIX_EPOCH;
        let error = worker_epoch_ms(epoch - Duration::from_millis(1)).unwrap_err();
        assert_eq!(error.code, connectrpc::ErrorCode::Unavailable);
        assert_eq!(
            error.message.as_deref(),
            Some("Worker registration is unavailable")
        );
    }

    #[tokio::test]
    async fn offer_deferrals_distinguish_observation_loss_from_a_binding_change() {
        use azami_application::{InitialSeating, RunCommand, SeatingCommand};
        use azami_formation::{
            Assignment, AssignmentId, FormationDefinition, RoleId, RunStart, RunTransition,
            SeatingActor, SeatingChange,
        };

        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let lifecycle = RunLifecycle::new(Arc::clone(&storage));
        let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_INPUT_CAPABILITY.into(),
            ],
        );
        let mut subscription = connections.subscribe("node", "generation").unwrap();
        let run = RunId("run".into());
        let leader = MemberId("leader".into());
        let assignee = MemberId("assignee".into());
        let lead_role = RoleId("lead".into());
        let worker_role = RoleId("worker".into());
        let lead_binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "lead-pane".into(),
            session_id: "lead-session".into(),
        };
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session-a".into(),
        };
        let coordinator = RunPrincipal::Member {
            run: run.clone(),
            member: leader.clone(),
            role: lead_role.clone(),
            binding: lead_binding.clone(),
        };
        lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    actor: &SeatingActor::Operator {
                        operator_id: "operator".into(),
                    },
                    command_id: "start",
                    occurred_at: 1,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
[[roles]]
id = 'worker'
",
                        )
                        .unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "0.0.2".into(),
                        policy_version: "1".into(),
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![
                        SeatingChange::Add {
                            role: lead_role,
                            member: leader,
                            binding: lead_binding,
                        },
                        SeatingChange::Add {
                            role: worker_role,
                            member: assignee.clone(),
                            binding: binding.clone(),
                        },
                    ],
                },
                |_| true,
            )
            .await
            .unwrap();
        let observe = |sequence, session: &str| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
                        sequence,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            azami_protocol::azami::v1::ObservationSnapshot {
                                panes: vec![ObservedPane {
                                    pane_id: "pane".into(),
                                    session: ObservedSession {
                                        session_id: session.into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();
        };
        let assign = async |command_id: &str| {
            let assignment_id = AssignmentId(format!("assignment:{command_id}"));
            let mut reservation = None;
            lifecycle
                .assign_with_delivery(
                    &RunCommand {
                        run: &run,
                        command_id,
                        occurred_at: 2,
                    },
                    &coordinator,
                    Assignment {
                        id: assignment_id.clone(),
                        member: assignee.clone(),
                        summary: "Check the fixture".into(),
                        touching: Vec::new(),
                        acceptance: vec!["Finish the fixture".into()],
                    },
                    |destination| {
                        let reserved = connections.reserve_assignment_offer(destination, None)?;
                        let generation = reserved.generation.clone();
                        reservation = Some(reserved);
                        Ok(generation)
                    },
                )
                .await
                .unwrap();
            (assignment_id, reservation)
        };
        let lose_observations = |sequence| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
                        sequence,
                        report: Some(report_observations_request::Report::ContinuityLost(
                            Box::new(azami_protocol::azami::v1::ObservationContinuityLost {
                                reason: ObservationContinuityReason::Gap.into(),
                                ..Default::default()
                            }),
                        )),
                        ..Default::default()
                    },
                )
                .unwrap();
        };
        for (command_id, initial_sequence, updates, reason) in [
            (
                "changed",
                1,
                &[(2, "session-b")][..],
                DeliveryDeferralReason::BindingChanged,
            ),
            (
                "changed-back",
                3,
                &[(4, "session-b"), (5, "session-a")][..],
                DeliveryDeferralReason::BindingChanged,
            ),
            (
                "loss-after-reservation",
                6,
                &[][..],
                DeliveryDeferralReason::ObservationUnavailable,
            ),
        ] {
            observe(initial_sequence, "session-a");
            let (assignment_id, reservation) = assign(command_id).await;
            for &(sequence, session) in updates {
                observe(sequence, session);
            }
            if command_id == "loss-after-reservation" {
                lose_observations(7);
            }
            if command_id == "changed-back" {
                // Confirm the original pane/session pair alone would accept this offer.
                assert!(
                    connections.picker_observations().iter().any(|pane| pane
                        .pane
                        .session
                        .session_id
                        == "session-a")
                );
            }
            let delivery_id = format!("delivery:{command_id}");
            connections
                .dispatch_assignment_offer(
                    &lifecycle,
                    reservation.unwrap(),
                    Delivery {
                        delivery_id: delivery_id.clone(),
                        assignment_id: assignment_id.0,
                        run_id: run.0.clone(),
                        member_id: assignee.0.clone(),
                        pane_id: binding.pane_id.clone(),
                        expected_session_id: binding.session_id.clone(),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
            tokio::select! {
                biased;
                unexpected = subscription.next() => panic!("offer escaped its binding check: {unexpected:?}"),
                () = std::future::ready(()) => {}
            }
            let events = storage.read_run_events(&run).await.unwrap();
            assert_eq!(
                events
                    .iter()
                    .filter(|row| matches!(
                        &row.entry.event.transition,
                        RunTransition::DeferDelivery { delivery, reason: actual, .. }
                            if delivery.0 == delivery_id && *actual == reason
                    ))
                    .count(),
                1
            );
            let status = lifecycle
                .read_status(&RunPrincipal::deployment_operator(), &run)
                .await
                .unwrap();
            assert_eq!(status.pending_deliveries, 0);
            let latest = status.latest_delivery_deferral.unwrap();
            assert_eq!(latest.delivery.0, delivery_id);
            assert_eq!(latest.reason, reason);
            let inbox = lifecycle
                .read_inbox(&coordinator, &run, &MemberId("leader".into()), 0)
                .await
                .unwrap();
            let notice = inbox
                .entries
                .last()
                .unwrap()
                .delivery_deferral
                .as_ref()
                .unwrap();
            assert_eq!(notice.delivery.0, delivery_id);
            assert_eq!(notice.reason, reason);
            let projection = lifecycle.load_run(&run).await.unwrap().unwrap();
            assert!(projection.delivery_receipts(&notice.delivery).is_empty());
        }
        for (command_id, reason) in [
            (
                "observation-unavailable",
                DeliveryDeferralReason::ObservationUnavailable,
            ),
            ("current-mismatch", DeliveryDeferralReason::BindingChanged),
        ] {
            if command_id == "current-mismatch" {
                observe(8, "session-b");
            }
            let (_, reservation) = assign(command_id).await;
            assert!(reservation.is_none());
            tokio::select! {
                biased;
                unexpected = subscription.next() => panic!("offer escaped its readiness check: {unexpected:?}"),
                () = std::future::ready(()) => {}
            }
            let delivery_id = format!("delivery:{command_id}");
            let events = storage.read_run_events(&run).await.unwrap();
            let rows: Vec<_> = events
                .iter()
                .filter(|row| {
                    matches!(
                        &row.entry.event.transition,
                        RunTransition::DeferDelivery { delivery, generation: None, .. }
                            if delivery.0 == delivery_id
                    )
                })
                .collect();
            assert_eq!(rows.len(), 1);
            assert!(matches!(
                &rows[0].entry.event.transition,
                RunTransition::DeferDelivery { reason: actual, .. } if *actual == reason
            ));
            assert_eq!(rows[0].entry.command_id.as_deref(), Some(command_id));
        }
    }

    #[tokio::test]
    async fn picker_observations_confirm_an_atomic_start_and_seating() {
        use azami_protocol::azami::v1::{
            ApplySeatingPlanRequest, FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC,
            FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, FORMATION_SERVICE_START_RUN_SPEC,
            ObservationSnapshot, ReadPickerViewRequest, ReadPickerViewResponse, SeatAdd,
            SeatTarget, SeatVacate, SeatingChange, StartRunRequest, StartRunResponse,
        };
        use azami_storage::MigrationMode;

        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let lifecycle = Arc::new(RunLifecycle::new(Arc::clone(&storage)));
        let connections = Arc::new(WorkerConnections::new(Duration::from_secs(30)));
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let pane = |role: &str, session: &str| ObservedPane {
            pane_id: role.into(),
            session: ObservedSession {
                session_id: session.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let report = |sequence, kind| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
                        sequence,
                        report: Some(kind),
                        ..Default::default()
                    },
                )
                .unwrap()
        };
        use report_observations_request::Report;
        report(
            1,
            Report::Snapshot(Box::new(ObservationSnapshot {
                panes: vec![
                    pane("reviewer", "old-session"),
                    pane("coordinator", "coordinator-session"),
                    ObservedPane {
                        pane_id: "unbound".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            })),
        );

        let hashes = crate::config::TokenHashes {
            client: Some(Sha256::digest("fixture-operator").into()),
            worker: Some(Sha256::digest("fixture-worker").into()),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let router =
            crate::run_commands::router(Arc::clone(&lifecycle), Arc::clone(&connections), hashes);
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let unary = |path: &str, token: &str| {
            http.post(format!("{origin}{path}"))
                .bearer_auth(token)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
        };
        let read = |run_id: Option<String>, token: &'static str| async {
            unary(FORMATION_SERVICE_READ_PICKER_VIEW_SPEC.procedure, token)
                .body(
                    connectrpc::codec::encode_proto(&ReadPickerViewRequest {
                        run_id,
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        assert_eq!(
            read(None, "fixture-worker").await.status(),
            StatusCode::FORBIDDEN
        );
        let response = read(None, "fixture-operator")
            .await
            .error_for_status()
            .unwrap();
        let initial: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert!(initial.seating.as_option().is_none());
        let pending = initial
            .panes
            .iter()
            .find(|entry| entry.pane.pane_id == "unbound")
            .unwrap();
        assert!(pending.binding_revision.is_none());
        assert_eq!(
            pending.seating_issue.reason.as_known(),
            Some(SeatingIssueReason::IdentityPending)
        );
        assert_eq!(
            pending.seating_issue.recovery_action.as_known(),
            Some(SeatingRecoveryAction::InteractWithAgent)
        );
        let pending_seat = SeatAdd {
            role_id: "reviewer".into(),
            member_id: "pending-member".into(),
            target: SeatTarget {
                node_id: pending.node_id.clone(),
                pane_id: pending.pane.pane_id.clone(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let confirm_seats = |view: &ReadPickerViewResponse| -> Vec<_> {
            view.panes
                .iter()
                .filter(|entry| entry.binding_revision.is_some())
                .map(|entry| SeatAdd {
                    role_id: entry.pane.pane_id.clone(),
                    member_id: format!("{}-member", entry.pane.pane_id),
                    target: SeatTarget {
                        node_id: entry.node_id.clone(),
                        pane_id: entry.pane.pane_id.clone(),
                        session_id: entry.pane.session.session_id.clone(),
                        binding_revision: entry.binding_revision.clone().unwrap(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .collect()
        };
        let seats = confirm_seats(&initial);
        assert_eq!(seats[0].role_id, "coordinator");

        let start = |initial_seats| {
            unary(FORMATION_SERVICE_START_RUN_SPEC.procedure, "fixture-operator")
                .body(connectrpc::codec::encode_proto(&StartRunRequest {
                    command_id: "start-picker-fixture".into(),
                    formation_toml: "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'reviewer'\n[[roles]]\nid = 'coordinator'\n".into(),
                    initial_seats,
                    ..Default::default()
                }).unwrap())
        };
        let pending_error_json = ConnectError::failed_precondition("target_session_ineligible")
            .with_detail(ErrorDetail::from_message(
                "azami.v1.SeatingIssue",
                &SeatingIssue {
                    reason: SeatingIssueReason::IdentityPending.into(),
                    recovery_action: SeatingRecoveryAction::InteractWithAgent.into(),
                    ..Default::default()
                },
            ))
            .to_json();
        let pending_start = start(vec![pending_seat.clone()]).send().await.unwrap();
        assert_eq!(pending_start.status(), StatusCode::BAD_REQUEST);
        assert_eq!(pending_start.bytes().await.unwrap(), pending_error_json);
        report(
            2,
            Report::PaneUpdated(Box::new(pane("reviewer", "new-session"))),
        );
        let rejected = start(seats.clone()).send().await.unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        assert!(
            rejected
                .text()
                .await
                .unwrap()
                .contains("target_session_ineligible")
        );
        let run = RunId("run:start-picker-fixture".into());
        assert!(storage.read_run_events(&run).await.unwrap().is_empty());

        let response = read(None, "fixture-operator")
            .await
            .error_for_status()
            .unwrap();
        let refreshed: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(
            initial.panes[0].binding_revision,
            refreshed.panes[0].binding_revision
        );
        assert_ne!(
            initial.panes[1].binding_revision,
            refreshed.panes[1].binding_revision
        );
        let seats = confirm_seats(&refreshed);
        let accepted = start(seats.clone())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let accepted: StartRunResponse =
            connectrpc::codec::decode_proto(&accepted.bytes().await.unwrap()).unwrap();
        assert_eq!(accepted.run_id, run.0);
        let first_run = storage.read_run_events(&run).await.unwrap();
        assert_eq!(first_run.len(), 3);
        assert!(matches!(
            first_run[0].entry.event.transition,
            azami_formation::RunTransition::StartWithSeating {
                source_run: None,
                ..
            }
        ));
        assert!(matches!(
            first_run[0].seating_actor,
            Some(azami_formation::SeatingActor::Operator { .. })
        ));

        report(3, Report::PaneRemovedId("reviewer".into()));
        let replayed = start(seats)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let replayed: StartRunResponse =
            connectrpc::codec::decode_proto(&replayed.bytes().await.unwrap()).unwrap();
        assert_eq!(accepted, replayed);
        assert_eq!(storage.read_run_events(&run).await.unwrap().len(), 3);

        let response = read(Some(run.0.clone()), "fixture-operator")
            .await
            .error_for_status()
            .unwrap();
        let view: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(view.seating.role_ids, ["reviewer", "coordinator"]);
        assert_eq!(view.seating.seats[0].session_id, "new-session");
        let vacate = |command_id: &str| {
            unary(
                FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC.procedure,
                "fixture-operator",
            )
            .body(
                connectrpc::codec::encode_proto(&ApplySeatingPlanRequest {
                    command_id: command_id.into(),
                    run_id: run.0.clone(),
                    seating_plan_revision: view.seating.seating_plan_revision.clone(),
                    changes: vec![SeatingChange {
                        action: SeatVacate {
                            role_id: "reviewer".into(),
                            member_id: "reviewer-member".into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
        };
        let response = vacate("vacate-picker-fixture").send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let event_count = storage.read_run_events(&run).await.unwrap().len();
        let stale = vacate("stale-picker-fixture").send().await.unwrap();
        assert_eq!(stale.status(), StatusCode::BAD_REQUEST);
        assert!(stale.text().await.unwrap().contains("seating_plan_stale"));
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            event_count
        );
        let projected = lifecycle.load_run(&run).await.unwrap().unwrap();
        assert!(
            projected
                .occupant(&azami_formation::RoleId("reviewer".into()))
                .is_none()
        );
        let response = read(Some(run.0.clone()), "fixture-operator")
            .await
            .error_for_status()
            .unwrap();
        let vacated: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        let pending_apply = unary(
            FORMATION_SERVICE_APPLY_SEATING_PLAN_SPEC.procedure,
            "fixture-operator",
        )
        .body(
            connectrpc::codec::encode_proto(&ApplySeatingPlanRequest {
                command_id: "seat-pending".into(),
                run_id: run.0.clone(),
                seating_plan_revision: vacated.seating.seating_plan_revision.clone(),
                changes: vec![SeatingChange {
                    action: pending_seat.into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
        assert_eq!(pending_apply.status(), StatusCode::BAD_REQUEST);
        assert_eq!(pending_apply.bytes().await.unwrap(), pending_error_json);
        assert_eq!(
            storage.read_run_events(&run).await.unwrap().len(),
            event_count
        );

        report(
            4,
            Report::PaneUpdated(Box::new(pane("unbound", "codex-session"))),
        );
        let response = read(None, "fixture-operator")
            .await
            .error_for_status()
            .unwrap();
        let ready: ReadPickerViewResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        let ready = ready
            .panes
            .iter()
            .find(|entry| entry.pane.pane_id == "unbound")
            .unwrap();
        assert_eq!(ready.pane.session.session_id, "codex-session");
        assert!(ready.binding_revision.is_some());
        assert!(ready.seating_issue.as_option().is_none());
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[test]
    fn worker_peer_omits_member_exchange_for_an_unsupported_ledger() {
        let peer = worker_peer(false, false);
        assert_eq!(
            peer.capabilities,
            [
                ENROLLMENT_CAPABILITY,
                WORKER_CONNECTION_CAPABILITY,
                WORKER_OBSERVATIONS_CAPABILITY,
                PICKER_VIEW_CAPABILITY,
            ]
        );
    }

    #[tokio::test]
    async fn verified_worker_binding_exchanges_a_member_credential_for_handlers() {
        use azami_application::{InitialSeating, SeatingCommand};
        use azami_formation::{
            FormationDefinition, RoleId, RunStart, SeatBinding, SeatingActor, SeatingChange,
        };
        use azami_protocol::azami::v1::{
            ApplySeatingPlanRequest, EndRunRequest, ExchangeMemberCredentialRequestOwnedView,
            HandshakeRequestOwnedView, HandshakeResponseOwnedView, ListAssignmentReportsRequest,
            ListAssignmentReportsResponse, MemberCredentialBindingOwnedView,
            MemberCredentialRevisionOwnedView, ObservationContinuityLost, ObservationSnapshot,
            ObservedSession, ReadInboxRequest, ReadInboxResponse, ReadRunStatusRequest,
            ReadRunStatusResponse, SeatAdd, SeatTarget, SeatVacate,
            SeatingChange as WireSeatingChange, StartRunRequest, StartRunResponse,
        };

        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let worker = "worker-credential-fixture";
        storage
            .create_worker_pairing(
                "node",
                &origin,
                &[1; 32],
                std::time::Duration::from_secs(60),
            )
            .await
            .unwrap();
        assert_eq!(
            storage
                .redeem_worker_pairing(&origin, &[1; 32], &digest(worker))
                .await
                .unwrap(),
            WorkerPairingOutcome::Enrolled("node".into()),
        );
        let operator_credential = "fixture-client-credential";
        let hashes = crate::config::TokenHashes {
            client: Some(digest(operator_credential)),
            worker: None,
        };
        let transport = Arc::new(WorkerTransport::new(
            storage,
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            hashes,
        ));
        let run = RunId("run".into());
        let member = MemberId("member".into());
        let role = RoleId("coordinator".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        let operator = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        let operator_run = RunId("operator-run".into());
        let initial = InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n",
                    ).unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(),
                    member: member.clone(),
                    binding: binding.clone(),
                }, SeatingChange::Add {
                    role: RoleId("reviewer".into()),
                    member: MemberId("other-member".into()),
                    binding: SeatBinding {
                        node_id: "node".into(),
                        pane_id: "other-pane".into(),
                        session_id: "other-session".into(),
                    },
                }],
        };
        for (run, command_id) in [(&run, "start"), (&operator_run, "start-operator-run")] {
            transport
                .lifecycle
                .start_with_seating(
                    &SeatingCommand {
                        run,
                        command_id,
                        occurred_at: 1,
                        actor: &operator,
                    },
                    initial.clone(),
                    |_| true,
                )
                .await
                .unwrap();
        }
        let observation_capabilities = || {
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_INPUT_CAPABILITY.into(),
            ]
        };
        transport.connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            observation_capabilities(),
        );

        let expected = RunPrincipal::Member {
            run: run.clone(),
            member: member.clone(),
            role: role.clone(),
            binding: binding.clone(),
        };
        let reads = crate::authenticated_api(
            crate::formation_reads::router(Arc::clone(&transport.lifecycle)),
            hashes,
        );
        let probe = crate::authenticated_api(
            Router::new().route(
                "/principal",
                axum::routing::get(
                    move |axum::Extension(principal): axum::Extension<RunPrincipal>| {
                        let expected = expected.clone();
                        async move {
                            assert_eq!(principal, expected);
                            StatusCode::NO_CONTENT
                        }
                    },
                ),
            ),
            hashes,
        );
        let router = Arc::clone(&transport)
            .router(false)
            .merge(probe)
            .merge(crate::run_commands::router(
                Arc::clone(&transport.lifecycle),
                Arc::clone(&transport.connections),
                hashes,
            ))
            .merge(reads)
            .layer(axum::Extension(Arc::clone(&transport)));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let unary = |rpc: &str, bearer: &str| {
            http.post(format!("{origin}/azami.v1.{rpc}"))
                .bearer_auth(bearer)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
        };
        let report_observations = async |generation: &str, sequence, report| {
            let body = connectrpc::codec::encode_proto(&ReportObservationsRequest {
                connection_generation: generation.into(),
                sequence,
                report: Some(report),
                ..Default::default()
            })
            .unwrap();
            let response = unary("WorkerService/ReportObservations", worker)
                .body(body)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let response: ReportObservationsResponse =
                connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
            response.outcome.unwrap()
        };
        let observe = async |generation: &str, sequence, session: &str| {
            let panes = [("pane", session), ("other-pane", "other-session")]
                .into_iter()
                .map(|(pane, session)| ObservedPane {
                    pane_id: pane.into(),
                    session: ObservedSession {
                        session_id: session.into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .collect();
            let report =
                report_observations_request::Report::Snapshot(Box::new(ObservationSnapshot {
                    panes,
                    ..Default::default()
                }));
            assert!(matches!(
                report_observations(generation, sequence, report).await,
                report_observations_response::Outcome::AcceptedSequence(accepted)
                    if accepted == sequence
            ));
        };
        observe("generation", 1, "session").await;
        let end_request = |run: &RunId, command_id: &str| {
            connectrpc::codec::encode_proto(&EndRunRequest {
                run_id: run.0.clone(),
                command_id: command_id.into(),
                ..Default::default()
            })
            .unwrap()
        };
        let operator_end = unary("FormationService/EndRun", operator_credential)
            .body(end_request(&operator_run, "end-operator-run"))
            .send()
            .await
            .unwrap();
        assert_eq!(operator_end.status(), StatusCode::OK, "{operator_end:?}");
        let records = transport
            .storage
            .read_run_events(&operator_run)
            .await
            .unwrap();
        let ended = records.last().unwrap();
        assert_eq!(
            ended.entry.event.transition,
            azami_formation::RunTransition::End
        );
        assert_eq!(ended.seating_actor.as_ref(), Some(&operator));

        let exchange_handshake = HandshakeRequestOwnedView::from_owned(&HandshakeRequest {
            peer: PeerCompatibility {
                version: 1,
                minimum_supported_version: 1,
                capabilities: vec![MEMBER_CREDENTIAL_CAPABILITY.into()],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .unwrap()
        .into_bytes();
        let unauthenticated = unary("HandshakeService/Handshake", "unknown")
            .body(exchange_handshake.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
        let response = unary("HandshakeService/Handshake", worker)
            .body(exchange_handshake)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = HandshakeResponseOwnedView::decode(response.bytes().await.unwrap())
            .unwrap()
            .to_owned_message();
        assert!(matches!(
            response.outcome,
            Some(handshake_response::Outcome::NegotiatedVersion(1))
        ));
        assert!(response.worker.as_option().is_none());
        for capability in [MEMBER_CREDENTIAL_CAPABILITY, WORKER_OBSERVATIONS_CAPABILITY] {
            assert!(response.peer.capabilities.iter().any(|id| id == capability));
        }
        assert_eq!(
            transport
                .connections
                .with_active_projection("node", |generation, _| generation.to_owned())
                .as_deref(),
            Some("generation")
        );
        let verified_binding = |session: &str| MemberCredentialBinding {
            run_id: "run".into(),
            member_id: "member".into(),
            pane_id: "pane".into(),
            session_id: session.into(),
            ..Default::default()
        };
        // A seat lookup must run independently of the shared admission lock.
        {
            let _admission = transport.admission.lock().await;
            let invalid =
                MemberCredentialBindingOwnedView::from_owned(&verified_binding("wrong-session"))
                    .unwrap();
            let response = unary("WorkerService/PrepareMemberCredential", worker)
                .body(invalid.into_bytes())
                .send()
                .await
                .expect("seat rejection must not wait for Worker admission");
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        let prepare = async |binding: MemberCredentialBinding| {
            let binding = MemberCredentialBindingOwnedView::from_owned(&binding).unwrap();
            let response = unary("WorkerService/PrepareMemberCredential", worker)
                .body(binding.into_bytes())
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let proof = response.headers()[MEMBER_PREPARATION_HEADER].clone();
            let revision =
                MemberCredentialRevisionOwnedView::decode(response.bytes().await.unwrap())
                    .unwrap()
                    .to_owned_message();
            (revision, proof)
        };
        let exchange = |bearer: &str,
                        preparation: &(MemberCredentialRevision, HeaderValue),
                        binding: MemberCredentialBinding| {
            let request = ExchangeMemberCredentialRequestOwnedView::from_owned(
                &ExchangeMemberCredentialRequest {
                    binding: binding.into(),
                    revision: preparation.0.clone().into(),
                    ..Default::default()
                },
            )
            .unwrap();
            unary("WorkerService/ExchangeMemberCredential", bearer)
                .header(MEMBER_PREPARATION_HEADER, preparation.1.clone())
                .body(request.into_bytes())
        };
        let other_binding = MemberCredentialBinding {
            member_id: "other-member".into(),
            pane_id: "other-pane".into(),
            ..verified_binding("other-session")
        };
        let generation = prepare(verified_binding("session")).await;
        let concurrent = prepare(verified_binding("session")).await;
        let other_preparation = prepare(other_binding.clone()).await;
        assert_eq!(generation.0.connection_generation, "generation");
        assert_eq!(
            generation.0.binding_token,
            other_preparation.0.binding_token
        );
        let borrowed_proof = exchange(worker, &generation, other_binding.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(borrowed_proof.status(), StatusCode::FORBIDDEN);
        assert!(
            !borrowed_proof
                .headers()
                .contains_key(MEMBER_CREDENTIAL_HEADER)
        );
        assert_eq!(
            exchange("unknown", &generation, verified_binding("session"))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        {
            let _admission = transport.admission.lock().await;
            let response = exchange(worker, &generation, verified_binding("wrong-session"))
                .send()
                .await
                .expect("seat rejection must not wait for Worker admission");
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        let issued = exchange(worker, &generation, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(issued.status(), StatusCode::OK);
        let concurrent_issued = exchange(worker, &concurrent, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(concurrent_issued.status(), StatusCode::OK);
        let replayed = exchange(worker, &generation, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(replayed.status(), StatusCode::FORBIDDEN);
        let other_issued = exchange(worker, &other_preparation, other_binding.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(other_issued.status(), StatusCode::OK);
        let token = issued.headers()[MEMBER_CREDENTIAL_HEADER].to_str().unwrap();
        let assignee_token = other_issued.headers()[MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap();
        let mut offers = transport
            .connections
            .subscribe("node", "generation")
            .unwrap();
        let reviewer_vacate = SeatingChange::Vacate {
            role: RoleId("reviewer".into()),
            member: MemberId("other-member".into()),
        };
        let before_assignment = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        let stale_revision = before_assignment.seating_revision(&[reviewer_vacate]);
        crate::run_commands::tests::assert_assignment_and_report_rpcs(
            &transport.storage,
            &http,
            &origin,
            token,
            assignee_token,
        )
        .await;
        let offer = tokio::time::timeout(Duration::from_secs(1), offers.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(offer.delivery_id, "delivery:assign-fixture");
        assert_eq!(offer.member_id, "other-member");
        assert_eq!(offer.pane_id, "other-pane");
        assert_eq!(offer.expected_session_id, "other-session");
        assert_eq!(offer.message.body, "Review the fixture");
        tokio::select! {
            biased;
            duplicate = offers.next() => panic!("duplicate offer: {duplicate:?}"),
            () = std::future::ready(()) => {}
        }
        let pending_status_request = connectrpc::codec::encode_proto(&ReadRunStatusRequest {
            run_id: "run".into(),
            ..Default::default()
        })
        .unwrap();
        for (bearer, pending_count) in [(token, 1), (operator_credential, 1), (assignee_token, 0)] {
            let response = unary("FormationService/ReadRunStatus", bearer)
                .body(pending_status_request.clone())
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let status: ReadRunStatusResponse =
                connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
            assert_eq!(status.pending_deliveries, pending_count);
            if pending_count == 1 {
                assert_eq!(
                    status.latest_pending_delivery.delivery_id,
                    offer.delivery_id
                );
            }
        }
        let pending_inbox_request = connectrpc::codec::encode_proto(&ReadInboxRequest {
            run_id: "run".into(),
            member_id: "member".into(),
            ..Default::default()
        })
        .unwrap();
        let response = unary("FormationService/ReadInbox", token)
            .body(pending_inbox_request)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let pending_inbox: ReadInboxResponse =
            connectrpc::codec::decode_proto(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(pending_inbox.entries.len(), 1);
        assert_eq!(
            pending_inbox.entries[0].pending_delivery.delivery_id,
            offer.delivery_id
        );
        assert!(pending_inbox.entries[0].delivery_receipts.is_empty());
        let defer = async |generation: &str, bearer: &str| {
            let body = connectrpc::codec::encode_proto(&ReportDeliveryDeferralRequest {
                command_id: "defer-fixture".into(),
                delivery_id: offer.delivery_id.clone(),
                connection_generation: generation.into(),
                reason: azami_protocol::azami::v1::DeliveryDeferralReason::NoEligibleNativeRoute
                    .into(),
                ..Default::default()
            })
            .unwrap();
            unary("WorkerService/ReportDeliveryDeferral", bearer)
                .body(body)
                .send()
                .await
                .unwrap()
        };
        assert_eq!(
            defer("generation", assignee_token).await.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_ne!(defer("obsolete", worker).await.status(), StatusCode::OK);
        let deferral = defer("generation", worker).await;
        assert_eq!(deferral.status(), StatusCode::OK);
        assert_eq!(defer("generation", worker).await.status(), StatusCode::OK);
        let rows = transport.storage.read_run_events(&run).await.unwrap();
        assert_eq!(
            rows.iter()
                .filter(|row| matches!(
                    row.entry.event.transition,
                    azami_formation::RunTransition::DeferDelivery { .. }
                ))
                .count(),
            1
        );

        // Assignment creation and closure have changed the confirmed seating revision.
        let settled = transport.storage.read_run_events(&run).await.unwrap();
        let stale_plan = unary("FormationService/ApplySeatingPlan", token)
            .body(
                connectrpc::codec::encode_proto(&ApplySeatingPlanRequest {
                    command_id: "seat-before-assignment".into(),
                    run_id: run.0.clone(),
                    seating_plan_revision: crate::run_commands::seating_revision_token(
                        &stale_revision,
                    ),
                    changes: vec![WireSeatingChange {
                        action: SeatVacate {
                            role_id: "reviewer".into(),
                            member_id: "other-member".into(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(stale_plan.status(), StatusCode::BAD_REQUEST);
        assert!(
            stale_plan
                .text()
                .await
                .unwrap()
                .contains("seating_plan_stale")
        );
        assert_eq!(
            transport.storage.read_run_events(&run).await.unwrap(),
            settled
        );
        let handshake = HandshakeRequestOwnedView::from_owned(&HandshakeRequest {
            peer: PeerCompatibility {
                version: 1,
                minimum_supported_version: 1,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        })
        .unwrap();
        let negotiated = unary("HandshakeService/Handshake", token)
            .body(handshake.into_bytes())
            .send()
            .await
            .unwrap();
        assert_eq!(negotiated.status(), StatusCode::OK,);
        let negotiated = HandshakeResponseOwnedView::decode(negotiated.bytes().await.unwrap())
            .unwrap()
            .to_owned_message();
        assert!(matches!(
            negotiated.outcome,
            Some(handshake_response::Outcome::NegotiatedVersion(1))
        ));
        let member_route = || http.get(format!("{origin}/principal")).bearer_auth(token);
        assert_eq!(
            member_route().send().await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        let status_request = connectrpc::codec::encode_proto(&ReadRunStatusRequest {
            run_id: "run".into(),
            ..ReadRunStatusRequest::default()
        })
        .unwrap();
        let status = unary("FormationService/ReadRunStatus", token)
            .body(status_request.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(status.status(), StatusCode::OK);
        let status: ReadRunStatusResponse =
            connectrpc::codec::decode_proto(&status.bytes().await.unwrap()).unwrap();
        assert_eq!(status.open_assignments, 0);
        assert_eq!(status.deferred_deliveries, 1);
        assert_eq!(
            status.latest_delivery_deferral.delivery_id,
            offer.delivery_id
        );
        let operator_status = unary("FormationService/ReadRunStatus", operator_credential)
            .body(status_request.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(operator_status.status(), StatusCode::OK);
        let operator_status: ReadRunStatusResponse =
            connectrpc::codec::decode_proto(&operator_status.bytes().await.unwrap()).unwrap();
        assert_eq!(
            operator_status.latest_delivery_deferral,
            status.latest_delivery_deferral
        );
        let inbox_request = |run_id: &str, member_id: &str| {
            connectrpc::codec::encode_proto(&ReadInboxRequest {
                run_id: run_id.into(),
                member_id: member_id.into(),
                ..ReadInboxRequest::default()
            })
            .unwrap()
        };
        let inbox = unary("FormationService/ReadInbox", assignee_token)
            .body(inbox_request("run", "other-member"))
            .send()
            .await
            .unwrap();
        assert_eq!(inbox.status(), StatusCode::OK);
        let inbox: ReadInboxResponse =
            connectrpc::codec::decode_proto(&inbox.bytes().await.unwrap()).unwrap();
        assert_eq!(
            inbox.entries[0].command_id.as_deref(),
            Some("assign-fixture")
        );
        assert!(inbox.entries[0].delivery_receipts.is_empty());
        assert_eq!(inbox.entries.len(), 1);
        let coordinator_inbox = unary("FormationService/ReadInbox", token)
            .body(inbox_request("run", "member"))
            .send()
            .await
            .unwrap();
        assert_eq!(coordinator_inbox.status(), StatusCode::OK);
        let coordinator_inbox: ReadInboxResponse =
            connectrpc::codec::decode_proto(&coordinator_inbox.bytes().await.unwrap()).unwrap();
        assert_eq!(coordinator_inbox.entries.len(), 1);
        assert_eq!(
            coordinator_inbox.entries[0].delivery_deferral,
            status.latest_delivery_deferral
        );
        assert!(coordinator_inbox.entries[0].delivery_receipts.is_empty());
        for (run_id, member_id) in [("run", "other-member"), ("another-run", "member")] {
            let denied = unary("FormationService/ReadInbox", token)
                .body(inbox_request(run_id, member_id))
                .send()
                .await
                .unwrap();
            assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        }
        let reports = unary("FormationService/ListAssignmentReports", assignee_token)
            .body(
                connectrpc::codec::encode_proto(&ListAssignmentReportsRequest {
                    run_id: "run".into(),
                    assignment_id: inbox.entries[0].assignment_id.clone(),
                    ..ListAssignmentReportsRequest::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(reports.status(), StatusCode::OK);
        let reports: ListAssignmentReportsResponse =
            connectrpc::codec::decode_proto(&reports.bytes().await.unwrap()).unwrap();
        assert_eq!(
            reports.reports[0].body.as_deref(),
            Some("The fixture is verified.")
        );

        // Keep the seat identical across replacement so the generation is
        // the only reason for rejecting the delayed exchange.
        let before_reconnect = prepare(verified_binding("session")).await;
        let history = transport.storage.read_run_events(&run).await.unwrap();
        transport.connections.connect(
            "node",
            "next-generation",
            WorkerResources::default(),
            observation_capabilities(),
        );
        observe("next-generation", 1, "session").await;
        let delayed = exchange(worker, &before_reconnect, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(delayed.status(), StatusCode::FORBIDDEN);
        assert!(!delayed.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
        assert_eq!(
            member_route().send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let stale_read = unary("FormationService/ReadRunStatus", token)
            .body(status_request)
            .send()
            .await
            .unwrap();
        assert_eq!(stale_read.status(), StatusCode::UNAUTHORIZED);
        let stale_end = unary("FormationService/EndRun", token)
            .body(end_request(&run, "end-with-stale-credential"))
            .send()
            .await
            .unwrap();
        assert_eq!(stale_end.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            transport.storage.read_run_events(&run).await.unwrap(),
            history
        );
        let current = prepare(verified_binding("session")).await;
        assert_eq!(current.0.connection_generation, "next-generation");
        let stale = exchange(worker, &generation, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(stale.status(), StatusCode::FORBIDDEN);
        assert!(!stale.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
        // Recover the same pane and session without replacing the generation.
        // The original revision must still be rejected.
        let discontinuity = report_observations_request::Report::ContinuityLost(Box::new(
            ObservationContinuityLost {
                reason: ObservationContinuityReason::Gap.into(),
                ..Default::default()
            },
        ));
        assert!(matches!(
            report_observations("next-generation", 2, discontinuity).await,
            report_observations_response::Outcome::SnapshotRequired(_)
        ));
        observe("next-generation", 3, "session").await;
        let delayed = exchange(worker, &current, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(delayed.status(), StatusCode::FORBIDDEN);
        assert!(!delayed.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
        let refreshed = prepare(verified_binding("session")).await;
        assert_eq!(
            refreshed.0.connection_generation,
            current.0.connection_generation
        );
        assert_ne!(refreshed.0.binding_token, current.0.binding_token);
        let renewed = exchange(worker, &refreshed, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(renewed.status(), StatusCode::OK);
        let renewed_token = renewed.headers()[MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap();
        let worker_proof = prepare(verified_binding("session")).await;
        let operator_proof = prepare(verified_binding("session")).await;
        let member_proof = prepare(verified_binding("session")).await;
        observe(&refreshed.0.connection_generation, 4, "replacement").await;
        assert_eq!(
            http.get(format!("{origin}/principal"))
                .bearer_auth(renewed_token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let before_rejected_end = transport.storage.read_run_events(&run).await.unwrap();
        let rejected_end = unary("FormationService/EndRun", renewed_token)
            .body(end_request(&run, "end-stale-member"))
            .send()
            .await
            .unwrap();
        assert_eq!(rejected_end.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            transport.storage.read_run_events(&run).await.unwrap(),
            before_rejected_end
        );
        for (credential, proof, expected_status) in [
            (worker, &worker_proof, StatusCode::FORBIDDEN),
            (
                operator_credential,
                &operator_proof,
                StatusCode::UNAUTHORIZED,
            ),
            (renewed_token, &member_proof, StatusCode::UNAUTHORIZED),
        ] {
            let response = exchange(credential, proof, verified_binding("session"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), expected_status);
            assert!(!response.headers().contains_key(MEMBER_CREDENTIAL_HEADER));
        }
        // Keep the Worker and its observations current while closing the Run
        // between the exchange's seat read and the issuance boundary.
        observe(&refreshed.0.connection_generation, 5, "session").await;
        let preparation = prepare(verified_binding("session")).await;
        let snapshot = transport
            .current_member_seat("node", verified_binding("session"))
            .await
            .unwrap();
        let coordinator = exchange(worker, &preparation, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(coordinator.status(), StatusCode::OK);
        let coordinator = coordinator.headers()[MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap();

        let reviewer_preparation = prepare(other_binding.clone()).await;
        let reviewer_snapshot = transport
            .current_member_seat("node", other_binding.clone())
            .await
            .unwrap();
        let reviewer = exchange(worker, &reviewer_preparation, other_binding)
            .send()
            .await
            .unwrap();
        assert_eq!(reviewer.status(), StatusCode::OK);
        let reviewer = reviewer.headers()[MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap();

        let start_request = |command_id: &str, formation: &str, source_run_id, initial_seats| {
            connectrpc::codec::encode_proto(&StartRunRequest {
                command_id: command_id.into(),
                formation_toml: format!(
                    "version = 1\nid = '{formation}'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'reviewer'\n"
                ),
                source_run_id,
                initial_seats,
                ..Default::default()
            })
            .unwrap()
        };
        let start_procedure = "FormationService/StartRun";
        for (command, credential, formation, source) in [
            ("member-first", coordinator, "team", None),
            ("assignee-follow-on", reviewer, "team", Some(run.0.clone())),
            (
                "operator-follow-on",
                operator_credential,
                "team",
                Some(run.0.clone()),
            ),
            ("other-formation", coordinator, "other", Some(run.0.clone())),
        ] {
            let denied = unary(start_procedure, credential)
                .body(start_request(command, formation, source, vec![]))
                .send()
                .await
                .unwrap();
            assert_eq!(denied.status(), StatusCode::FORBIDDEN, "{command}");
            assert!(
                transport
                    .storage
                    .read_run_events(&RunId(format!("run:{command}")))
                    .await
                    .unwrap()
                    .is_empty(),
                "{command}"
            );
        }

        let source_events = transport.storage.read_run_events(&run).await.unwrap();
        let seat_target = transport
            .connections
            .picker_observations()
            .into_iter()
            .find(|observation| observation.pane.pane_id == binding.pane_id)
            .unwrap();
        let follow_on = RunId("run:follow-on".into());
        let body = start_request(
            "follow-on",
            "team",
            Some(run.0.clone()),
            vec![SeatAdd {
                role_id: role.0.clone(),
                member_id: member.0.clone(),
                target: SeatTarget {
                    node_id: seat_target.node_id,
                    pane_id: seat_target.pane.pane_id.clone(),
                    session_id: seat_target.pane.session.session_id.clone(),
                    binding_revision: seat_target.binding_revision.unwrap(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
        );
        let rejected = unary(start_procedure, renewed_token)
            .body(body.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
        assert!(
            transport
                .storage
                .read_run_events(&follow_on)
                .await
                .unwrap()
                .is_empty()
        );

        let accepted = unary(start_procedure, coordinator)
            .body(body)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let accepted: StartRunResponse =
            connectrpc::codec::decode_proto(&accepted.bytes().await.unwrap()).unwrap();
        assert_eq!(accepted.run_id, follow_on.0);
        let events = transport.storage.read_run_events(&follow_on).await.unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            &events[0].entry.event.transition,
            azami_formation::RunTransition::StartWithSeating {
                start, operator_id, source_run: Some(source), seats: 1, ..
            } if source == &run && operator_id == "operator" && start.definition.id.0 == "team"
        ));
        assert_eq!(
            events[0].seating_actor.as_ref(),
            Some(&SeatingActor::Member {
                member: member.clone(),
                role: role.clone(),
                session_id: binding.session_id.clone(),
            })
        );
        assert_eq!(
            transport.storage.read_run_events(&run).await.unwrap(),
            source_events
        );

        let preparation = prepare(verified_binding("session")).await;
        let run_id = RunId(snapshot.binding.run_id.clone());
        let vacate = SeatingChange::Vacate {
            role: RoleId("reviewer".into()),
            member: MemberId("other-member".into()),
        };
        let current = transport
            .lifecycle
            .load_run(&run_id)
            .await
            .unwrap()
            .unwrap();
        let seat = connectrpc::codec::encode_proto(&ApplySeatingPlanRequest {
            run_id: run_id.0.clone(),
            command_id: "seat".into(),
            seating_plan_revision: crate::run_commands::seating_revision_token(
                &current.seating_revision(&[vacate]),
            ),
            changes: vec![WireSeatingChange {
                action: SeatVacate {
                    role_id: "reviewer".into(),
                    member_id: "other-member".into(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        let end = end_request(&run_id, "end");

        for (rpc, body) in [
            ("FormationService/EndRun", end.clone()),
            ("FormationService/ApplySeatingPlan", seat.clone()),
        ] {
            let rejected = unary(rpc, reviewer).body(body).send().await.unwrap();
            assert_eq!(rejected.status(), StatusCode::FORBIDDEN, "{rpc}");
        }
        let accepted = unary("FormationService/ApplySeatingPlan", coordinator)
            .body(seat)
            .send()
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::OK, "{accepted:?}");
        transport
            .with_current_member_seat(
                (&origin, digest(worker)),
                snapshot.clone(),
                |_, _, _| Ok(()),
            )
            .await
            .unwrap();
        let vacated: Result<(), _> = transport
            .with_current_member_seat((&origin, digest(worker)), reviewer_snapshot, |_, _, _| {
                panic!("the vacated Member must never reach credential issuance")
            })
            .await;
        assert_eq!(vacated.unwrap_err().code, member_binding_rejected().code);

        let accepted = unary("FormationService/EndRun", coordinator)
            .body(end)
            .send()
            .await
            .unwrap();
        assert_eq!(accepted.status(), StatusCode::OK, "{accepted:?}");
        let records = transport.storage.read_run_events(&run_id).await.unwrap();
        let ended = records.last().unwrap();
        assert_eq!(
            ended.entry.event.transition,
            azami_formation::RunTransition::End
        );
        assert_eq!(
            ended.seating_actor.as_ref(),
            Some(&SeatingActor::Member {
                member,
                role,
                session_id: binding.session_id,
            })
        );
        let stale_seat: Result<(), _> = transport
            .with_current_member_seat((&origin, digest(worker)), snapshot.clone(), |_, _, _| {
                panic!("an expired seat must never reach credential issuance")
            })
            .await;
        assert_eq!(stale_seat.unwrap_err().code, member_binding_rejected().code);
        let ended = exchange(worker, &preparation, verified_binding("session"))
            .send()
            .await
            .unwrap();
        assert_eq!(ended.status(), StatusCode::FORBIDDEN);
        assert!(!ended.headers().contains_key(MEMBER_CREDENTIAL_HEADER));

        for (rpc, request) in [
            (
                "FormationService/CreateAssignment",
                connectrpc::codec::encode_proto(
                    &azami_protocol::azami::v1::CreateAssignmentRequest {
                        run_id: run_id.0.clone(),
                        command_id: "ended-assign".into(),
                        ..Default::default()
                    },
                )
                .unwrap(),
            ),
            (
                "FormationService/SubmitReport",
                connectrpc::codec::encode_proto(&azami_protocol::azami::v1::SubmitReportRequest {
                    assignment_id: "ended-assignment".into(),
                    command_id: "ended-report".into(),
                    ..Default::default()
                })
                .unwrap(),
            ),
            (
                "FormationService/ListAssignmentReports",
                connectrpc::codec::encode_proto(&ListAssignmentReportsRequest {
                    run_id: run_id.0.clone(),
                    assignment_id: "ended-assignment".into(),
                    ..ListAssignmentReportsRequest::default()
                })
                .unwrap(),
            ),
        ] {
            let rejected = unary(rpc, coordinator).body(request).send().await.unwrap();
            assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED, "{rpc}");
            let error = rejected.text().await.unwrap();
            assert!(error.contains("run_ended"), "{rpc}: {error}");
            assert!(error.contains("azami.v1.MemberRunEnded"), "{rpc}: {error}");
        }
        assert_eq!(
            transport.storage.read_run_events(&run_id).await.unwrap(),
            records
        );

        // Revocation in storage must still win if the in-memory Node has
        // not yet observed it.
        assert!(
            transport
                .storage
                .revoke_worker_registration("node")
                .await
                .unwrap()
        );
        let revoked: Result<(), _> = transport
            .with_current_member_seat((&origin, digest(worker)), snapshot, |_, _, _| {
                panic!("a revoked Worker must never reach credential issuance")
            })
            .await;
        assert_eq!(
            revoked.unwrap_err().code,
            ConnectError::unauthenticated("Worker credential rejected").code
        );
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn replacement_server_reoffers_committed_delivery_without_assignment_retry() {
        replacement_server_reoffers_delivery("sqlite://:memory:").await;
    }

    #[tokio::test]
    #[ignore = "requires a disposable PostgreSQL database"]
    async fn postgres_replacement_server_reoffers_committed_delivery_without_assignment_retry() {
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
        replacement_server_reoffers_delivery(&url).await;
    }

    async fn replacement_server_reoffers_delivery(database_url: &str) {
        use azami_application::{InitialSeating, RunCommand, SeatingCommand};
        use azami_formation::{
            Assignment, AssignmentId, FormationDefinition, RoleId, RunStart, SeatBinding,
            SeatingActor, SeatingChange,
        };
        use futures_util::StreamExt as _;

        let storage = Arc::new(Storage::connect(database_url).await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let make_transport = || {
            WorkerTransport::new(
                Arc::clone(&storage),
                Duration::from_secs(30),
                ServerCredentialLifetimes::resolve(None, None).unwrap(),
                crate::config::TokenHashes {
                    client: None,
                    worker: None,
                },
            )
        };
        let node = "upgrade-redelivery-node";
        let origin = "https://upgrade-redelivery.example";
        let credential = digest("upgrade-redelivery-fixture");
        assert!(
            storage
                .create_worker_pairing(node, origin, &[31; 32], Duration::from_secs(60))
                .await
                .unwrap()
        );
        assert_eq!(
            storage
                .redeem_worker_pairing(origin, &[31; 32], &credential)
                .await
                .unwrap(),
            WorkerPairingOutcome::Enrolled(node.into())
        );

        let before = make_transport();
        let run = RunId("upgrade-redelivery-run".into());
        let member = MemberId("coordinator-member".into());
        let role = RoleId("lead".into());
        let binding = SeatBinding {
            node_id: node.into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        let operator = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        before
            .lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: "upgrade-redelivery-start",
                    occurred_at: 1,
                    actor: &operator,
                },
                InitialSeating {
                    start: RunStart {
                        definition: FormationDefinition::from_toml(
                            "version = 1
id = 'team'
coordinator = 'lead'
[[roles]]
id = 'lead'
",
                        )
                        .unwrap(),
                        definition_digest: "fixture".into(),
                        azami_version: "0.0.2".into(),
                        policy_version: "1".into(),
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: role.clone(),
                        member: member.clone(),
                        binding: binding.clone(),
                    }],
                },
                |_| true,
            )
            .await
            .unwrap();
        let command_id = "upgrade-redelivery-assign";
        let assignment_id = format!("assignment:{command_id}");
        let delivery_id = DeliveryId(format!("delivery:{command_id}"));
        let old = "old-generation";
        let already_admitted = DeliveryId("delivery:upgrade-redelivery-admitted".into());
        let following = DeliveryId("delivery:upgrade-redelivery-following".into());
        let last = DeliveryId("delivery:upgrade-redelivery-last".into());
        let rereserved = DeliveryId("delivery:upgrade-redelivery-rereserved".into());
        let assign = async |lifecycle: &RunLifecycle, command: &str, delivery: &DeliveryId| {
            let prior = lifecycle
                .assign_with_fenced_delivery(
                    &RunCommand {
                        run: &run,
                        command_id: command,
                        occurred_at: 2,
                    },
                    &RunPrincipal::Member {
                        run: run.clone(),
                        member: member.clone(),
                        role: role.clone(),
                        binding: binding.clone(),
                    },
                    Assignment {
                        id: AssignmentId(format!("assignment:{command}")),
                        member: member.clone(),
                        summary: "Recover the committed Assignment".into(),
                        touching: vec![],
                        acceptance: vec!["Recover it once".into()],
                    },
                    |_, previous| {
                        assert!(previous.is_none());
                        Ok((old.into(), true))
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                prior.projection.fenced_delivery_generation(delivery),
                Some(old)
            );
        };
        for (command, delivery) in [
            (command_id, &delivery_id),
            ("upgrade-redelivery-admitted", &already_admitted),
            ("upgrade-redelivery-following", &following),
            ("upgrade-redelivery-last", &last),
            ("upgrade-redelivery-rereserved", &rereserved),
        ] {
            assign(&before.lifecycle, command, delivery).await;

            let bind = before
                .lifecycle
                .bind_delivery_session_with_credential(
                    (node, Some((origin, &credential))),
                    &DeliveryCommand {
                        delivery,
                        command_id: &format!("{command}-bind"),
                        occurred_at: 3,
                    },
                    DeliveryHookEvidence {
                        session_id: "session".into(),
                        token_digest: [7; 32],
                    },
                    Some("native-session".into()),
                    Some(old),
                    || Ok(()),
                )
                .await
                .unwrap();
            if delivery == &already_admitted {
                assert!(
                    storage
                        .append_delivery_input_with_credential(
                            delivery,
                            node,
                            DeliveryInputBinding {
                                generation: old,
                                expected_session_id: "session",
                                bind_event_id: &bind
                            },
                            (5_000, 20_000),
                            Some((origin, &credential)),
                            || Ok(()),
                        )
                        .await
                        .unwrap()
                        .is_some()
                );
            }
        }
        drop(before);
        reader.retire().await.unwrap();

        let _reader = storage.register_ledger_reader().await.unwrap();
        let after = make_transport();
        after.connections.connect(
            node,
            "new-generation",
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_REOFFER_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DELIVERY_INPUT_CAPABILITY,
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        );
        // Keep the normal subscription open while observing the recovery
        // stream separately, so EOF proves that recovery is exhausted.
        let _subscription = after.connections.subscribe(node, "new-generation").unwrap();
        let clock = Instant::now();
        let admission_wait = Duration::from_millis(500);
        *after.connections.recovery_clock.lock().unwrap() = Some(clock);
        let mut recovery = after.connections.recover_deliveries(
            Arc::clone(&storage),
            Arc::clone(&after.lifecycle),
            node.to_owned(),
            "new-generation".to_owned(),
            (origin.to_owned(), credential),
            admission_wait,
        );
        after
            .connections
            .report_observations(
                node,
                ReportObservationsRequest {
                    connection_generation: "new-generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        azami_protocol::azami::v1::ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "pane".into(),
                                session: ObservedSession {
                                    session_id: "session".into(),
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();

        let offer = tokio::time::timeout(Duration::from_secs(2), recovery.next())
            .await
            .expect("the new subscription must recover the committed offer")
            .expect("the subscription must stay open")
            .unwrap();
        assert_eq!(offer.delivery_id, delivery_id.0);
        assert_eq!(offer.assignment_id, assignment_id);
        assert_eq!(
            offer.message.as_option().unwrap().body,
            "Recover the committed Assignment"
        );
        let projection = after.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(
            projection.fenced_delivery_generation(&delivery_id),
            Some("new-generation")
        );

        assert_eq!(
            projection.fenced_delivery_generation(&already_admitted),
            Some(old)
        );
        wait_for_recovery_admission(&after.connections, &mut recovery).await;
        let waiting = after.lifecycle.load_run(&run).await.unwrap().unwrap();
        assert_eq!(waiting.fenced_delivery_generation(&following), Some(old));
        let command = DeliveryCommand {
            delivery: &delivery_id,
            command_id: "upgrade-redelivery-replacement-bind",
            occurred_at: 4,
        };
        let evidence = DeliveryHookEvidence {
            session_id: "session".into(),
            token_digest: [8; 32],
        };
        assert!(matches!(
            after
                .lifecycle
                .bind_delivery_session_with_credential(
                    (node, Some((origin, &credential))),
                    &command,
                    evidence.clone(),
                    Some("native-session".into()),
                    Some(old),
                    || Ok(()),
                )
                .await,
            Err(DeliveryReceiptError::Ledger(
                LedgerError::DeliveryTransition(
                    azami_formation::TransitionError::DeliveryOfferGenerationMismatch
                )
            ))
        ));
        let bind = after
            .lifecycle
            .bind_delivery_session_with_credential(
                (node, Some((origin, &credential))),
                &command,
                evidence,
                Some("native-session".into()),
                Some("new-generation"),
                || Ok(()),
            )
            .await
            .unwrap();
        assert!(
            storage
                .append_delivery_input_with_credential(
                    &delivery_id,
                    node,
                    DeliveryInputBinding {
                        generation: "new-generation",
                        expected_session_id: "session",
                        bind_event_id: &bind,
                    },
                    (5_000, 20_000),
                    Some((origin, &credential)),
                    || Ok(()),
                )
                .await
                .unwrap()
                .is_some()
        );
        let next = tokio::time::timeout(Duration::from_secs(2), recovery.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(next.delivery_id, following.0);
        wait_for_recovery_admission(&after.connections, &mut recovery).await;
        *after.connections.recovery_clock.lock().unwrap() = Some(clock + admission_wait);
        let last_offer = tokio::time::timeout(Duration::from_secs(2), recovery.next())
            .await
            .expect("a preceding offer without a recorded outcome must not block recovery")
            .expect("the subscription must stay open")
            .unwrap();
        assert_eq!(last_offer.delivery_id, last.0);

        // The open subscription already scanned this Delivery. A different
        // connection can replace its fence before the subscription uses it.
        let (_, candidates) = storage
            .pending_delivery_reoffers(node, "competing-generation", 0)
            .await
            .unwrap();
        let candidate = candidates
            .iter()
            .find(|item| item.delivery == rereserved)
            .unwrap();
        assert!(
            storage
                .reserve_delivery_reoffer(
                    candidate,
                    "competing-generation",
                    (origin, &credential),
                    || Ok(())
                )
                .await
                .unwrap()
                .is_some()
        );
        *after.connections.recovery_clock.lock().unwrap() = Some(clock + admission_wait * 2);
        let offer = tokio::time::timeout(Duration::from_secs(3), recovery.next())
            .await
            .expect("the open subscription must recover a newer reservation")
            .expect("the subscription must stay open")
            .unwrap();
        assert_eq!(offer.delivery_id, rereserved.0);

        // The first scan has finished. Simulate a fresh registration that
        // commits afterward on an old server.
        let late_command = "upgrade-redelivery-late";
        let late = DeliveryId(format!("delivery:{late_command}"));
        assign(&after.lifecycle, late_command, &late).await;
        *after.connections.recovery_clock.lock().unwrap() = Some(clock + admission_wait * 3);
        let recovered = tokio::time::timeout(Duration::from_secs(3), recovery.next())
            .await
            .expect("an open subscription must rescan for late commits")
            .expect("recovery must stay open after exhausting its first scan")
            .unwrap();
        assert_eq!(recovered.delivery_id, late.0);
        assert_eq!(
            after
                .lifecycle
                .load_run(&run)
                .await
                .unwrap()
                .unwrap()
                .fenced_delivery_generation(&late),
            Some("new-generation")
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(1_250), recovery.next())
                .await
                .is_err(),
            "recovery must stay open without repeating an offer"
        );

        let (_, candidates) = storage
            .pending_delivery_reoffers(node, "next-generation", 0)
            .await
            .unwrap();
        let candidate = candidates
            .iter()
            .find(|item| item.delivery == late)
            .unwrap();
        assert!(
            storage
                .reserve_delivery_reoffer(
                    candidate,
                    "next-generation",
                    (origin, &credential),
                    || Ok(())
                )
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            storage
                .reserve_delivery_reoffer(
                    candidate,
                    "other-generation",
                    (origin, &credential),
                    || Ok(())
                )
                .await
                .unwrap()
                .is_none(),
            "a stale scan must not overwrite a newer reservation"
        );
        let (_, candidates) = storage
            .pending_delivery_reoffers(node, "new-generation", 0)
            .await
            .unwrap();
        assert!(
            candidates.iter().all(|item| item.delivery != late),
            "a generation that already reserved a Delivery is ineligible"
        );
    }

    async fn wait_for_recovery_admission(
        connections: &WorkerConnections,
        recovery: &mut ServiceStream<Delivery>,
    ) {
        use futures_util::StreamExt as _;

        tokio::select! {
            biased;
            offer = recovery.next() => panic!("recovery advanced before admission: {offer:?}"),
            observed = tokio::time::timeout(
                Duration::from_secs(2),
                connections.recovery_waiting_for_admission.notified(),
            ) => observed.expect("recovery must reach the in-flight admission wait"),
        }
    }

    #[tokio::test]
    async fn receipt_rpc_replays_an_existing_receipt_after_reconnect() {
        delivery_worker_rpc(DeliveryWorkerRpcCase::Receipt).await;
    }

    #[tokio::test]
    async fn deferral_rpc_requires_the_original_admission_and_replays_it_once() {
        delivery_worker_rpc(DeliveryWorkerRpcCase::NoInput).await;
    }

    #[tokio::test]
    async fn input_rpc_distinguishes_assignment_closure_from_run_end() {
        delivery_worker_rpc(DeliveryWorkerRpcCase::Closure).await;
    }

    enum DeliveryWorkerRpcCase {
        Receipt,
        NoInput,
        Closure,
    }

    async fn delivery_worker_rpc(case: DeliveryWorkerRpcCase) {
        use azami_application::{InitialSeating, RunCommand, SeatingCommand};
        use azami_formation::{
            Assignment, AssignmentId, FormationDefinition, ReportId, ReportKind, RoleId, RunEvent,
            RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
        };
        use azami_protocol::azami::v1::{
            DeliveryReceipt, ObservationSnapshot, RecordDeliveryReceiptResponseOwnedView,
        };
        use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent};

        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let credential = "fixture-receipt-worker";
        storage
            .create_worker_pairing(
                "node",
                &origin,
                &[1; 32],
                std::time::Duration::from_secs(60),
            )
            .await
            .unwrap();
        storage
            .redeem_worker_pairing(&origin, &[1; 32], &digest(credential))
            .await
            .unwrap();
        let transport = Arc::new(WorkerTransport::new(
            Arc::clone(&storage),
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes {
                client: None,
                worker: None,
            },
        ));
        let run = RunId("run".into());
        let member = MemberId("member".into());
        let role = RoleId("coordinator".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "pane".into(),
            session_id: "session".into(),
        };
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        transport.lifecycle.start_with_seating(
            &SeatingCommand { run: &run, command_id: "start", occurred_at: 1, actor: &actor },
            InitialSeating {
                start: RunStart {
                    definition: FormationDefinition::from_toml(
                        "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n",
                    ).unwrap(),
                    definition_digest: "fixture-digest".into(),
                    azami_version: "0.0.2".into(),
                    policy_version: "1".into(),
                },
                operator_id: "operator".into(),
                communication_tag: None,
                source_run: None,
                seats: vec![SeatingChange::Add {
                    role: role.clone(), member: member.clone(), binding: binding.clone(),
                }],
            },
            |_| true,
        ).await.unwrap();
        let assignment = AssignmentId("assignment".into());
        let coordinator = RunPrincipal::Member {
            run: run.clone(),
            member: member.clone(),
            role,
            binding: binding.clone(),
        };
        transport
            .lifecycle
            .assign(
                &RunCommand {
                    run: &run,
                    command_id: "assign",
                    occurred_at: 2,
                },
                &coordinator,
                Assignment {
                    id: assignment.clone(),
                    member: member.clone(),
                    summary: "Check the example".into(),
                    touching: vec![],
                    acceptance: vec!["The example runs".into()],
                },
            )
            .await
            .unwrap();
        let delivery = DeliveryId("delivery".into());
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: delivery.0.clone(),
                occurred_at: 3,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some(binding.node_id.clone()),
                command_id: Some("register-delivery".into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::RegisterDelivery {
                        delivery: delivery.clone(),
                        assignment: assignment.clone(),
                        destination: binding,
                    },
                },
            }])
            .await
            .unwrap();
        storage
            .append_run_command(&[NewLedgerEvent {
                event_id: "offer".into(),
                occurred_at: 3,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: Some("node".into()),
                command_id: Some("reserve-offer".into()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::ReserveDeliveryOffer {
                        delivery: delivery.clone(),
                        generation: "before".into(),
                    },
                },
            }])
            .await
            .unwrap();
        let bind_event_id = transport
            .lifecycle
            .bind_delivery_session(
                "node",
                &DeliveryCommand {
                    command_id: "bind",
                    delivery: &delivery,
                    occurred_at: 3,
                },
                DeliveryHookEvidence {
                    session_id: "session".into(),
                    token_digest: [7; 32],
                },
                Some("native-session".into()),
            )
            .await
            .unwrap();
        let router = Arc::clone(&transport).router(false);
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let send = |generation: &str, stage, source| {
            http.post(format!(
                "{origin}/azami.v1.WorkerService/RecordDeliveryReceipt"
            ))
            .bearer_auth(credential)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(
                connectrpc::codec::encode_proto(&RecordDeliveryReceiptRequest {
                    command_id: "receipt-command".into(),
                    receipt: DeliveryReceipt {
                        delivery_id: delivery.0.clone(),
                        stage,
                        source,
                        ..Default::default()
                    }
                    .into(),
                    connection_generation: Some(generation.into()),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
        };
        let received = |generation| {
            send(
                generation,
                ReceiptStage::Received.into(),
                ReceiptSource::Worker.into(),
            )
        };
        transport.connections.connect(
            "node",
            "before",
            WorkerResources::default(),
            vec![
                WORKER_DELIVERY_INPUT_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_OBSERVATIONS_CAPABILITY.into(),
            ],
        );
        let begin = |session_id: &str| {
            http.post(format!(
                "{origin}/azami.v1.WorkerService/BeginDeliveryInput"
            ))
            .bearer_auth(credential)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(
                connectrpc::codec::encode_proto(&BeginDeliveryInputRequest {
                    delivery_id: delivery.0.clone(),
                    expected_session_id: session_id.into(),
                    connection_generation: "before".into(),
                    bind_event_id: bind_event_id.clone(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
        };
        assert_eq!(
            begin("session").await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        let _subscription = transport.connections.subscribe("node", "before").unwrap();
        assert_eq!(
            begin("different-session").await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        if matches!(case, DeliveryWorkerRpcCase::Closure) {
            let command = |id| RunCommand {
                run: &run,
                command_id: id,
                occurred_at: 4,
            };
            transport
                .lifecycle
                .report(
                    &command("result"),
                    &coordinator,
                    &assignment,
                    ReportId("result".into()),
                    ReportKind::Result,
                )
                .await
                .unwrap();
            transport
                .lifecycle
                .close_assignment(&command("close"), &coordinator, &assignment)
                .await
                .unwrap();
            let closed = begin("session").await.unwrap();
            assert_eq!(closed.status(), StatusCode::BAD_REQUEST);
            assert!(
                closed
                    .text()
                    .await
                    .unwrap()
                    .contains("assignment_already_closed")
            );
            transport
                .lifecycle
                .end(&command("end"), &coordinator)
                .await
                .unwrap();
            let ended = begin("session").await.unwrap();
            assert_eq!(ended.status(), StatusCode::BAD_REQUEST);
            assert!(ended.text().await.unwrap().contains("run_ended"));

            transport
                .connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "before".into(),
                        sequence: 1,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![ObservedPane {
                                    pane_id: "pane".into(),
                                    session: ObservedSession {
                                        session_id: "session".into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();
            let late_receipt = |command_id| DeliveryCommand {
                command_id,
                delivery: &delivery,
                occurred_at: 5,
            };
            transport
                .lifecycle
                .record_delivery_receipt(
                    "node",
                    &late_receipt("received-after-end"),
                    None,
                    DeliveryReceiptEvidence::PaneHandoff,
                )
                .await
                .unwrap();
            let snapshot = transport
                .current_member_seat(
                    "node",
                    MemberCredentialBinding {
                        run_id: run.0.clone(),
                        member_id: member.0,
                        pane_id: "pane".into(),
                        session_id: "session".into(),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
            assert!(snapshot.ended);
            transport
                .lifecycle
                .record_delivery_receipt(
                    "node",
                    &late_receipt("turn-started-after-end"),
                    None,
                    DeliveryReceiptEvidence::AgentHook(DeliveryHookEvidence {
                        session_id: "native-session".into(),
                        token_digest: [7; 32],
                    }),
                )
                .await
                .unwrap();
            transport
                .with_current_member_seat((&origin, digest(credential)), snapshot, |_, _, _| Ok(()))
                .await
                .unwrap();
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        let admitted = begin("session").await.unwrap();
        assert_eq!(admitted.status(), StatusCode::OK);
        let admitted = azami_protocol::azami::v1::BeginDeliveryInputResponseOwnedView::decode(
            admitted.bytes().await.unwrap(),
        )
        .unwrap();
        assert!(!admitted.view().admission_event_id.is_empty());
        assert_eq!(
            admitted.view().validity_ms,
            u64::try_from(transport.delivery_input_timing.millis().0).unwrap(),
        );
        assert_eq!(
            begin("session").await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        if matches!(case, DeliveryWorkerRpcCase::NoInput) {
            use azami_protocol::azami::v1::{
                DeliveryDeferralReason as WireReason, ReportDeliveryDeferralResponseOwnedView,
            };

            let defer = |event_id: &str, reason: WireReason| {
                http.post(format!(
                    "{origin}/azami.v1.WorkerService/ReportDeliveryDeferral"
                ))
                .bearer_auth(credential)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
                .body(
                    connectrpc::codec::encode_proto(&ReportDeliveryDeferralRequest {
                        command_id: "deferral".into(),
                        delivery_id: delivery.0.clone(),
                        connection_generation: "before".into(),
                        reason: reason.into(),
                        admission_event_id: event_id.to_owned(),
                        non_submission: azami_protocol::azami::v1::DeliveryNonSubmission {
                            route: azami_protocol::azami::v1::DeliveryNativeRoute::SessionQueue.into(),
                            reason: azami_protocol::azami::v1::DeliveryNonSubmissionReason::RejectedBeforeInput.into(),
                            ..Default::default()
                        }.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
            };
            let reason = WireReason::NoEligibleNativeRoute;
            let admission_id = admitted.view().admission_event_id;
            let wrong = defer(&bind_event_id, reason).await.unwrap();
            assert_eq!(wrong.status(), StatusCode::BAD_REQUEST);
            assert!(
                wrong
                    .text()
                    .await
                    .unwrap()
                    .contains("delivery_invalid_transition")
            );
            let wrong_reason = defer(admission_id, WireReason::BindingChanged)
                .await
                .unwrap();
            assert_eq!(wrong_reason.status(), StatusCode::BAD_REQUEST);
            assert!(
                wrong_reason
                    .text()
                    .await
                    .unwrap()
                    .contains("Invalid Delivery command")
            );

            let first = defer(admission_id, reason)
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let first =
                ReportDeliveryDeferralResponseOwnedView::decode(first.bytes().await.unwrap())
                    .unwrap();
            let retry = defer(admission_id, reason)
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let retry =
                ReportDeliveryDeferralResponseOwnedView::decode(retry.bytes().await.unwrap())
                    .unwrap();
            assert_eq!(first.view().event_id, retry.view().event_id);
            let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
            assert!(!projection.delivery_is_pending(&delivery));
            assert!(projection.delivery_receipts(&delivery).is_empty());
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
            return;
        }
        let first = received("before").await.unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        let first =
            RecordDeliveryReceiptResponseOwnedView::decode(first.bytes().await.unwrap()).unwrap();

        transport
            .connections
            .connect("node", "after", WorkerResources::default(), Vec::new());
        let expired_receipt = received("before").await.unwrap();
        let expired_bind = http
            .post(format!(
                "{origin}/azami.v1.WorkerService/BindDeliverySession"
            ))
            .bearer_auth(credential)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
            .body(
                connectrpc::codec::encode_proto(&BindDeliverySessionRequest {
                    delivery_id: delivery.0.clone(),
                    connection_generation: "before".into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        for rejected in [expired_receipt, expired_bind] {
            assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
            assert!(
                rejected
                    .text()
                    .await
                    .unwrap()
                    .contains("worker_delivery_connection_expired")
            );
        }
        assert_eq!(
            send(
                "after",
                ReceiptStage::TurnStarted.into(),
                ReceiptSource::AgentHook.into()
            )
            .await
            .unwrap()
            .status(),
            StatusCode::BAD_REQUEST,
        );
        let expired = begin("session").await.unwrap();
        assert_eq!(expired.status(), StatusCode::BAD_REQUEST);
        assert!(
            expired
                .text()
                .await
                .unwrap()
                .contains("worker_delivery_connection_expired")
        );
        let retry = received("after").await.unwrap();
        assert_eq!(retry.status(), StatusCode::OK);
        let retry =
            RecordDeliveryReceiptResponseOwnedView::decode(retry.bytes().await.unwrap()).unwrap();
        assert_eq!(first.view().event_id, retry.view().event_id);
        let projection = transport.lifecycle.load_run(&run).await.unwrap().unwrap();
        let [stored] = projection.delivery_receipts(&delivery) else {
            panic!("only one receipt should remain in the ledger");
        };
        assert_eq!(stored.event_id, first.view().event_id);
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    #[tokio::test]
    async fn the_wrong_scope_does_not_consume_a_worker_pairing_link() {
        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let fixture_input = "scope-test-pairing-input";
        storage
            .create_worker_pairing(
                "node",
                &origin,
                &digest(fixture_input),
                std::time::Duration::from_secs(60),
            )
            .await
            .unwrap();
        let transport = Arc::new(WorkerTransport::new(
            storage,
            Duration::from_secs(10),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            crate::config::TokenHashes::default(),
        ));
        let server = tokio::spawn(async move {
            axum::serve(listener, transport.router(false))
                .await
                .unwrap();
        });
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        use azami_protocol::azami::v1::{EnrollRequestOwnedView, EnrollResponseOwnedView};
        let enroll = |scope: EnrollmentScope| {
            let request = EnrollRequestOwnedView::from_owned(&EnrollRequest {
                scope: scope.into(),
                ..EnrollRequest::default()
            })
            .unwrap();
            http.post(format!("{origin}/azami.v1.EnrollmentService/Enroll"))
                .bearer_auth(fixture_input)
                .header("content-type", "application/proto")
                .header("connect-protocol-version", "1")
                .body(request.into_bytes())
        };
        let rejected = enroll(EnrollmentScope::Client).send().await.unwrap();
        assert!(rejected.status().is_success());
        let rejected = EnrollResponseOwnedView::decode(rejected.bytes().await.unwrap())
            .unwrap()
            .to_owned_message();
        assert!(matches!(
            rejected.outcome,
            Some(enroll_response::Outcome::Rejection(rejection))
                if rejection.code == enrollment_rejection::Code::ScopeMismatch
        ));
        let accepted = enroll(EnrollmentScope::Worker).send().await.unwrap();
        assert!(accepted.status().is_success());
        assert!(
            accepted
                .headers()
                .contains_key(ENROLLMENT_CREDENTIAL_HEADER)
        );
        server.abort();
    }
}
