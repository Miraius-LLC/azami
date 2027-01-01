#[cfg(unix)]
use std::sync::Arc;
use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::{Instant, SystemTime},
};

use azami_agent_runtime::{AgentDefinition, NativeRoute};
use azami_client::{
    ClientError, ConnectedWorker, Delivery, DeliveryAction, DeliveryDeferralReason,
    DeliveryInputPermit, DeliveryNativeRoute, DeliveryNonSubmission, DeliveryNonSubmissionReason,
    DeliveryPurpose, DeliveryReceipt, DeliveryRecoveryOutcome as RecoveryOutcome,
    DeliveryWaitingDetail, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
    ReportDeliveryDeferralRequest, ReportDeliveryRecoveryRequest,
};
use azami_message::DeliveryFrame;
use azami_plugin::{
    HandoffEvidence, HostFuture, NonSubmissionReason, Submission, SubmissionOutcome,
};

pub(crate) enum DirectInput {
    Unobserved,
    #[cfg(unix)]
    Terminal,
    #[cfg(unix)]
    Window(DirectWindowError),
    #[cfg(unix)]
    Native(azami_client::DirectDeliveryRoute, SubmissionOutcome),
    #[cfg(unix)]
    CodexAwaitingPickup,
    #[cfg(unix)]
    CodexTurnPending,
    #[cfg(unix)]
    CodexThreadMissing,
    #[cfg(unix)]
    CodexRecheckOnReconnect,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    SocketInputUnconfirmed,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    SharedReceiverBusy,
    #[cfg(unix)]
    CodexEndpointUnavailable,
}

#[cfg(unix)]
#[derive(Debug, thiserror::Error)]
pub(crate) enum DirectWindowError {
    #[error("The delivery did not identify its destination window.")]
    MissingOfferIdentity,
    #[error("The Worker could not identify the recipient's current window.")]
    Unavailable,
    #[error("The recipient's window changed before input.")]
    Changed,
    #[error("{}", azami_formation::PlainClaudeSession::ADVANCED_BEFORE_INPUT)]
    ClaudeConversationAdvanced,
    #[error("A saved start Receipt is awaiting confirmation.")]
    SavedStartReceipt,
    #[error("The saved start Receipt could not be checked before input.")]
    ReceiptCheckUnavailable,
    #[error("Could not verify the dedicated Codex listener and conversation before input.")]
    CodexUnavailable,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum OfferRejection {
    #[error("unsupported Delivery action")]
    Action,
    #[error("missing Delivery identity or binding")]
    Binding,
    #[error("unsupported Delivery purpose")]
    Purpose,
    #[error("invalid Delivery payload")]
    Payload,
}

/// Return the reason for a definite rejection before a Codex steer.
pub fn codex_steer_refusal(
    reply: Option<&serde_json::Value>,
    expected: &str,
) -> Option<&'static str> {
    let error = reply
        .filter(|reply| reply.get("result").is_none())
        .and_then(|reply| reply.get("error"))?;
    if error["code"].as_i64() != Some(-32600) {
        return None;
    }
    let message = error["message"].as_str().unwrap_or_default();
    let mismatch = format!("expected active turn id `{expected}` but found `");
    let wrong_turn = message
        .strip_prefix(&mismatch)
        .and_then(|rest| rest.strip_suffix('`'))
        .is_some_and(|actual| !actual.is_empty() && actual != expected && !actual.contains('`'));
    let non_steerable = &error["data"]["codexErrorInfo"]["activeTurnNotSteerable"];
    match (message, wrong_turn, non_steerable["turnKind"].as_str()) {
        ("no active turn to steer", _, _) => Some("no_active_turn"),
        (_, true, _) => Some("turn_id_mismatch"),
        (_, _, Some("review")) => Some("review"),
        (_, _, Some("compact")) => Some("compact"),
        _ => None,
    }
}

pub(crate) fn is_codex_delivery_check(offer: &Delivery) -> bool {
    offer.action.as_known() == Some(DeliveryAction::CheckRecovery)
        && offer.purpose.as_known() == Some(DeliveryPurpose::TeamMessage)
        && offer.message.as_option().is_none()
}

pub(crate) fn is_reconcilable_notice(offer: &Delivery) -> bool {
    offer.delivery_id.starts_with("non-delivery:task-notice:")
        || offer.delivery_id.starts_with("start-unconfirmed:")
        || is_message_failure_recheck(offer)
}

pub(crate) fn is_message_failure_recheck(offer: &Delivery) -> bool {
    offer.action.as_known() == Some(DeliveryAction::Reconcile)
        && offer
            .delivery_id
            .starts_with("non-delivery:delivery:message:")
}

pub(crate) fn validate_received_offer(offer: &Delivery) -> Result<(), OfferRejection> {
    match offer.action.as_known() {
        Some(DeliveryAction::Reconcile) => return Ok(()),
        Some(DeliveryAction::FirstInput) => {
            if offer.delivery_id.is_empty()
                || offer.pane_id.is_empty()
                || !offer.expected_session_id.is_empty()
                || offer
                    .window_id
                    .as_deref()
                    .is_none_or(|id| id.is_empty() || id.len() > 256)
            {
                return Err(OfferRejection::Binding);
            }
            if offer.message.as_option().is_none() || offer.short_reference.is_empty() {
                return Err(OfferRejection::Payload);
            }
            return Ok(());
        }
        Some(DeliveryAction::DirectHandOff | DeliveryAction::WithdrawDirect) => {
            if offer.delivery_id.is_empty() || offer.pane_id.is_empty() {
                return Err(OfferRejection::Binding);
            }
            return Ok(());
        }
        Some(DeliveryAction::FencedHandOff | DeliveryAction::CheckRecovery) => {}
        _ => return Err(OfferRejection::Action),
    }
    if offer.delivery_id.is_empty()
        || offer.pane_id.is_empty()
        || offer.expected_session_id.is_empty()
        || (offer.action.as_known() == Some(DeliveryAction::CheckRecovery)
            && offer.recovery_check_id.is_empty())
    {
        return Err(OfferRejection::Binding);
    }
    if is_codex_delivery_check(offer) {
        return if offer
            .window_id
            .as_ref()
            .is_some_and(|id| !id.is_empty() && id.len() <= 256)
            && offer.assignment_id.is_empty()
        {
            Ok(())
        } else {
            Err(OfferRejection::Binding)
        };
    }
    let session = azami_client::ExternalSession::classify(&offer.expected_session_id);
    if !(session.is_native() && offer.owned_binding_revision.is_none()
        || session.is_owned_codex() && offer.owned_binding_revision.is_some())
        || (offer.owned_binding_revision.is_some()
            && offer.purpose.as_known() != Some(DeliveryPurpose::Work))
    {
        return Err(OfferRejection::Binding);
    }
    validate_offer_payload(offer)
}

fn validate_offer_payload(offer: &Delivery) -> Result<(), OfferRejection> {
    let message = offer.message.as_option().ok_or(OfferRejection::Payload)?;
    if offer.run_id.is_empty() || offer.member_id.is_empty() {
        return Err(OfferRejection::Payload);
    }
    let guide = message.coordinator_guide_team_name.is_some();
    match offer.purpose.as_known() {
        Some(DeliveryPurpose::TeamMessage)
            if offer.assignment_id.is_empty()
                && message.body.is_empty()
                && if guide {
                    message.message_id.is_empty()
                        && azami_client::valid_coordinator_guide_team_id(&offer.run_id)
                } else {
                    message.message_id.starts_with("message:")
                } =>
        {
            Ok(())
        }
        Some(DeliveryPurpose::Work | DeliveryPurpose::TaskCancellation)
            if !offer.assignment_id.is_empty() && !guide =>
        {
            Ok(())
        }
        Some(_) => Err(OfferRejection::Payload),
        None => Err(OfferRejection::Purpose),
    }
}

async fn report_recovery(
    worker: &ConnectedWorker,
    offer: Delivery,
    outcome: RecoveryOutcome,
) -> Result<(), ClientError> {
    worker
        .report_delivery_recovery(ReportDeliveryRecoveryRequest {
            delivery_id: offer.delivery_id,
            check_id: offer.recovery_check_id,
            outcome: outcome.into(),
            ..Default::default()
        })
        .await
        .map(|_| ())
}

/// Report an offer as pending when the Worker has no eligible native route.
///
/// # Errors
/// Returns a protocol error for an invalid offer and propagates connection
/// errors so the Worker can reconnect.
pub async fn defer_unroutable_offer(
    worker: &ConnectedWorker,
    offer: Delivery,
) -> Result<(), ClientError> {
    if !DeliveryFrame::is_valid_id(&offer.delivery_id) {
        crate::diagnostics::emit(
            crate::diagnostics::Priority::Routine,
            format_args!(
                "{}",
                serde_json::json!({
                    "event": "native_delivery_deferred",
                    "stage": "selection",
                    "reason": "invalid_delivery_id",
                })
            ),
        );
    }
    OfferDeferralReason::NoEligibleRoute
        .report(worker, offer)
        .await
}

pub(crate) async fn defer_capacity_offer(
    worker: &ConnectedWorker,
    offer: Delivery,
) -> Result<(), ClientError> {
    if offer.action.as_known() == Some(DeliveryAction::CheckRecovery) {
        return report_recovery(worker, offer, RecoveryOutcome::AtCapacity).await;
    }
    if !matches!(offer.action.as_known(), Some(DeliveryAction::FencedHandOff)) {
        return Ok(());
    }
    if !DeliveryFrame::is_valid_id(&offer.delivery_id) {
        return defer_unroutable_offer(worker, offer).await;
    }
    OfferDeferralReason::AtCapacity.report(worker, offer).await
}

async fn report_offer_deferral(
    worker: &ConnectedWorker,
    request: ReportDeliveryDeferralRequest,
) -> Result<Option<String>, ClientError> {
    match worker.report_delivery_deferral(request).await {
        Ok(event_id) => Ok(Some(event_id)),
        Err(error) if delivery_refused(&error) => {
            crate::diagnostics::emit(
                crate::diagnostics::Priority::Routine,
                format_args!("Delivery deferral rejected: {error}"),
            );
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn delivery_refused(error: &ClientError) -> bool {
    matches!(error, ClientError::RunRejected(_))
        && matches!(
            error.code(),
            "delivery_not_found"
                | "delivery_outcome_recorded"
                | "assignment_already_closed"
                | "run_ended"
                | "delivery_destination_changed"
                | "delivery_input_already_admitted"
                | "ledger_event_kind_unavailable"
        )
}

#[cfg(any(unix, test))]
pub(crate) fn admission_refused(error: ClientError) -> bool {
    matches!(error, ClientError::RunRejected(_))
        && error.code() != "worker_delivery_connection_expired"
}

/// Reasons a Worker may report before requesting input admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OfferDeferralReason {
    NoEligibleRoute,
    ObservationUnavailable,
    WorkerMaintenance,
    BindingChanged,
    AtCapacity,
    PayloadTooLarge,
}

impl OfferDeferralReason {
    /// Report the offer using its stable deferral command ID.
    ///
    /// # Errors
    /// Returns a protocol error for an invalid offer and propagates
    /// connection errors so the Worker can reconnect.
    pub async fn report(
        self,
        worker: &ConnectedWorker,
        offer: Delivery,
    ) -> Result<(), ClientError> {
        report_offer_deferral(worker, deferral_request(offer, self)?)
            .await
            .map(|_| ())
    }
}

fn deferral_request(
    offer: Delivery,
    reason: OfferDeferralReason,
) -> Result<ReportDeliveryDeferralRequest, ClientError> {
    let reason = match reason {
        OfferDeferralReason::NoEligibleRoute => DeliveryDeferralReason::NoEligibleNativeRoute,
        OfferDeferralReason::ObservationUnavailable => {
            DeliveryDeferralReason::ObservationUnavailable
        }
        OfferDeferralReason::WorkerMaintenance => DeliveryDeferralReason::WorkerUnavailable,
        OfferDeferralReason::BindingChanged => DeliveryDeferralReason::BindingChanged,
        OfferDeferralReason::AtCapacity => DeliveryDeferralReason::WorkerAtCapacity,
        OfferDeferralReason::PayloadTooLarge => DeliveryDeferralReason::PayloadTooLarge,
    };
    if offer.action.as_known() != Some(DeliveryAction::FencedHandOff)
        || offer.expected_session_id.is_empty()
    {
        return Err(ClientError::ProtocolIncompatible);
    }
    Ok(ReportDeliveryDeferralRequest {
        command_id: format!("worker-deferred:{}", offer.delivery_id),
        notice_retry_attempt: if matches!(
            reason,
            DeliveryDeferralReason::ObservationUnavailable
                | DeliveryDeferralReason::WorkerAtCapacity
        ) {
            offer.notice_attempt
        } else {
            0
        },
        delivery_id: offer.delivery_id,
        reason: reason.into(),
        waiting_detail: if reason == DeliveryDeferralReason::WorkerUnavailable {
            DeliveryWaitingDetail::WorkerMaintenance.into()
        } else {
            Default::default()
        },
        ..Default::default()
    })
}

/// The connection's permission to start one adapter call for this offer.
pub struct DeliveryInputGate {
    delivery_id: String,
    connection_generation: String,
    open: AtomicBool,
    closed: tokio::sync::Notify,
    admission_started: AtomicBool,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    cancelled: tokio::sync::watch::Sender<bool>,
    #[cfg(unix)]
    pub(crate) worker_receipt: Arc<crate::connection::WorkerReceiptSlot>,
}

impl DeliveryInputGate {
    #[cfg(any(test, not(unix)))]
    pub(crate) fn for_offer(offer: &Delivery, connection_generation: &str) -> Self {
        Self::new(
            offer,
            connection_generation,
            #[cfg(unix)]
            Arc::default(),
        )
    }

    #[cfg(unix)]
    pub(crate) fn with_worker_receipt(
        offer: &Delivery,
        connection_generation: &str,
        worker_receipt: Arc<crate::connection::WorkerReceiptSlot>,
    ) -> Self {
        Self::new(offer, connection_generation, worker_receipt)
    }

    fn new(
        offer: &Delivery,
        connection_generation: &str,
        #[cfg(unix)] worker_receipt: Arc<crate::connection::WorkerReceiptSlot>,
    ) -> Self {
        Self {
            delivery_id: offer.delivery_id.clone(),
            connection_generation: connection_generation.to_owned(),
            open: AtomicBool::new(matches!(
                offer.action.as_known(),
                Some(DeliveryAction::FencedHandOff)
            )),
            closed: tokio::sync::Notify::new(),
            admission_started: AtomicBool::new(false),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            cancelled: tokio::sync::watch::channel(false).0,
            #[cfg(unix)]
            worker_receipt,
        }
    }

    pub(crate) fn close(&self) {
        self.open.store(false, Ordering::Release);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.cancelled.send_replace(true);
        self.closed.notify_one();
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    fn start(&self, deadline: Instant, now: Instant) -> bool {
        now < deadline && self.open.swap(false, Ordering::AcqRel)
    }

    /// Consume an acknowledged permit and call at most one adapter while the
    /// offer is live. An expired or closed gate proves that input did not start.
    async fn submit(
        &self,
        permit: DeliveryInputPermit,
        native: &dyn NativeDelivery,
        route: NativeRoute,
        request: Submission<'_>,
    ) -> Option<SubmissionOutcome> {
        let lease_deadline = permit.deadline_for(
            &self.delivery_id,
            &request.expected_session.0,
            &self.connection_generation,
        )?;
        let deadline = request.deadline.min(lease_deadline);
        let now = Instant::now();
        if now >= deadline {
            return Some(SubmissionOutcome::DefinitiveNonSubmission(
                NonSubmissionReason::DeadlineExpired,
            ));
        }
        if !self.start(deadline, now) {
            return Some(SubmissionOutcome::Unavailable);
        }
        Some(
            native
                .submit(
                    route,
                    Submission {
                        deadline,
                        ..request
                    },
                    &permit,
                )
                .await,
        )
    }
}

/// The live session adapter for a route declared in an agent definition.
pub trait NativeDelivery: Send + Sync {
    /// Attempt this route for the expected session. Return unavailable if the
    /// route cannot verify the live target or cannot preserve the guard.
    fn submit<'a>(
        &'a self,
        route: NativeRoute,
        request: Submission<'a>,
        permit: &'a DeliveryInputPermit,
    ) -> HostFuture<'a, SubmissionOutcome>;
}

/// The reason to publish a pending Delivery and notify its coordinator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeferralReason {
    DeadlineExpired,
    SessionMismatch,
    RejectedBeforeInput,
    Unavailable,
}

/// The next action for the Worker connection to report to the server.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryDisposition {
    Confirmed {
        delivery_id: String,
        route: NativeRoute,
        evidence: HandoffEvidence,
    },
    /// No input was sent, before admission or during a definitively rejected attempt.
    Deferred {
        route: NativeRoute,
        reason: DeferralReason,
        delivery_id: String,
        admission_event_id: Option<String>,
    },
    /// Reconcile the original attempt. Do not try another route.
    Reconcile(NativeRoute),
}

impl DeliveryDisposition {
    /// Record a verified pane handoff using the caller's stable command ID.
    ///
    /// A deferral or uncertain outcome has no receipt to submit.
    /// # Errors
    /// Returns a client error if the receipt cannot be sent or committed.
    pub async fn persist_receipt(
        &self,
        worker: &ConnectedWorker,
        command_id: &str,
    ) -> Result<Option<String>, ClientError> {
        match self.receipt_request(command_id)? {
            Some(request) => worker.record_delivery_receipt(request).await.map(Some),
            None => Ok(None),
        }
    }

    fn receipt_request(
        &self,
        command_id: &str,
    ) -> Result<Option<RecordDeliveryReceiptRequest>, ClientError> {
        let Self::Confirmed {
            delivery_id,
            evidence,
            ..
        } = self
        else {
            return Ok(None);
        };
        let mut request = pane_receipt(command_id, delivery_id, evidence.observed_at)?;
        request.socket_process.clone_from(&evidence.socket_process);
        Ok(Some(request))
    }

    /// Persist definitive non-submission and associate the original admission when present.
    ///
    /// # Errors
    /// Returns a client error if the original connection cannot record it.
    pub async fn persist_deferral(
        &self,
        worker: &ConnectedWorker,
    ) -> Result<Option<String>, ClientError> {
        let Self::Deferred {
            route,
            reason,
            delivery_id,
            admission_event_id,
        } = self
        else {
            return Ok(None);
        };
        report_offer_deferral(
            worker,
            confirmed_non_submission_request(
                *route,
                *reason,
                delivery_id,
                admission_event_id.as_deref().unwrap_or_default(),
            ),
        )
        .await
    }
}

fn pane_receipt(
    command_id: &str,
    delivery_id: &str,
    observed_at: Option<SystemTime>,
) -> Result<RecordDeliveryReceiptRequest, ClientError> {
    let mut receipt = DeliveryReceipt {
        delivery_id: delivery_id.to_owned(),
        stage: ReceiptStage::Received.into(),
        source: ReceiptSource::Worker.into(),
        ..Default::default()
    };
    if let Some(observed_at) = observed_at {
        let elapsed = observed_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|_| ClientError::InvalidConfiguration)?;
        let mut timestamp = receipt.source_at.as_option().cloned().unwrap_or_default();
        timestamp.seconds =
            i64::try_from(elapsed.as_secs()).map_err(|_| ClientError::InvalidConfiguration)?;
        timestamp.nanos =
            i32::try_from(elapsed.subsec_nanos()).map_err(|_| ClientError::InvalidConfiguration)?;
        receipt.source_at = timestamp.into();
    }
    Ok(RecordDeliveryReceiptRequest {
        command_id: command_id.to_owned(),
        receipt: receipt.into(),
        ..Default::default()
    })
}

fn confirmed_non_submission_request(
    route: NativeRoute,
    reason: DeferralReason,
    delivery_id: &str,
    admission_event_id: &str,
) -> ReportDeliveryDeferralRequest {
    let route = match route {
        NativeRoute::SessionQueue => DeliveryNativeRoute::SessionQueue,
        NativeRoute::SessionSocket => DeliveryNativeRoute::SessionSocket,
    };
    let reason = match reason {
        DeferralReason::DeadlineExpired => DeliveryNonSubmissionReason::DeadlineExpired,
        DeferralReason::SessionMismatch => DeliveryNonSubmissionReason::SessionMismatch,
        DeferralReason::RejectedBeforeInput => DeliveryNonSubmissionReason::RejectedBeforeInput,
        DeferralReason::Unavailable => DeliveryNonSubmissionReason::Unavailable,
    };
    ReportDeliveryDeferralRequest {
        command_id: format!("worker-deferred:{delivery_id}"),
        delivery_id: delivery_id.to_owned(),
        reason: DeliveryDeferralReason::NoEligibleNativeRoute.into(),
        admission_event_id: admission_event_id.to_owned(),
        non_submission: DeliveryNonSubmission {
            route: route.into(),
            reason: reason.into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

/// Select the first declared route that independently verifies the live session.
///
/// The verification function must be read-only. It runs before input admission.
pub async fn select_native_route(
    agent: &AgentDefinition,
    mut verify: impl AsyncFnMut(NativeRoute) -> bool,
) -> Option<NativeRoute> {
    for &route in &agent.native_routes {
        if verify(route).await {
            return Some(route);
        }
    }
    None
}

/// Run one selected native route with a server-acknowledged input permit.
///
/// Select the route before requesting admission. Reconciliation offers never
/// poll the admission future. An absent disposition instructs the caller to
/// reconcile without input.
///
/// # Errors
/// Returns the admission failure unchanged so the caller can distinguish a
/// definite refusal from an unknown outcome.
pub async fn route_delivery(
    gate: &DeliveryInputGate,
    native: &dyn NativeDelivery,
    route: NativeRoute,
    request: Submission<'_>,
    admission: impl Future<Output = Result<DeliveryInputPermit, ClientError>>,
) -> Result<Option<DeliveryDisposition>, ClientError> {
    route_delivery_with_text(gate, native, route, request, async {
        admission.await.map(|permit| (permit, None))
    })
    .await
}

async fn route_delivery_with_text(
    gate: &DeliveryInputGate,
    native: &dyn NativeDelivery,
    route: NativeRoute,
    request: Submission<'_>,
    admission: impl Future<Output = Result<(DeliveryInputPermit, Option<String>), ClientError>>,
) -> Result<Option<DeliveryDisposition>, ClientError> {
    if !gate.is_open() || gate.admission_started.load(Ordering::Acquire) {
        return Ok(None);
    }
    if Instant::now() >= request.deadline {
        return Ok(Some(DeliveryDisposition::Deferred {
            route,
            reason: DeferralReason::DeadlineExpired,
            delivery_id: gate.delivery_id.clone(),
            admission_event_id: None,
        }));
    }
    if gate.admission_started.swap(true, Ordering::AcqRel) || !gate.is_open() {
        return Ok(None);
    }
    let (permit, text) = admission.await?;
    let request = Submission {
        text: text.as_deref().unwrap_or(request.text),
        ..request
    };
    let admission_event_id = permit.admission_event_id().to_owned();
    Ok(gate
        .submit(permit, native, route, request)
        .await
        .map(|outcome| classify(route, outcome, &gate.delivery_id, &admission_event_id)))
}

fn classify(
    route: NativeRoute,
    outcome: SubmissionOutcome,
    delivery_id: &str,
    admission_event_id: &str,
) -> DeliveryDisposition {
    let reason = match outcome {
        SubmissionOutcome::ConfirmedHandoff(evidence) => {
            return DeliveryDisposition::Confirmed {
                delivery_id: delivery_id.to_owned(),
                route,
                evidence,
            };
        }
        SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired) => {
            DeferralReason::DeadlineExpired
        }
        SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::SessionMismatch) => {
            DeferralReason::SessionMismatch
        }
        SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::RejectedBeforeInput) => {
            DeferralReason::RejectedBeforeInput
        }
        SubmissionOutcome::Unavailable => DeferralReason::Unavailable,
        _ => return DeliveryDisposition::Reconcile(route),
    };
    DeliveryDisposition::Deferred {
        route,
        reason,
        delivery_id: delivery_id.to_owned(),
        admission_event_id: Some(admission_event_id.to_owned()),
    }
}

#[cfg(all(test, unix))]
mod socket_fixture {
    use std::{
        io::{ErrorKind, Read as _},
        os::fd::{AsRawFd as _, OwnedFd},
        path::Path,
    };

    pub(super) fn bind_without_listening(path: &Path) -> OwnedFd {
        use nix::sys::socket::{AddressFamily, SockFlag, SockType, UnixAddr, bind, socket};

        // Leave a socket inode that refuses connections even if a child
        // inherits the descriptor. Dropping a listening socket cannot do that.
        let socket = socket(
            AddressFamily::Unix,
            SockType::Stream,
            SockFlag::empty(),
            None,
        )
        .unwrap();
        bind(socket.as_raw_fd(), &UnixAddr::new(path).unwrap()).unwrap();
        socket
    }

    pub(super) fn buffered_input(mut peer: std::os::unix::net::UnixStream) -> Vec<u8> {
        // Once the sender has finished, inspect all queued bytes even if an
        // inherited descriptor keeps the stream open.
        peer.set_nonblocking(true).unwrap();
        let mut bytes = Vec::new();
        match peer.read_to_end(&mut bytes) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => panic!("could not read fixture input: {error}"),
        }
        bytes
    }
}

/// Native handoff through the locally observed session.
#[cfg(unix)]
pub mod native_input {
    use std::{
        borrow::Cow,
        collections::{BTreeMap, BTreeSet},
        io,
        path::PathBuf,
        process::Stdio,
        sync::{OnceLock, atomic::AtomicU8},
        time::Duration,
    };

    use azami_agent_runtime::AgentCatalog;
    use azami_client::{BindDeliverySessionRequest, DeliveryPurpose};
    use azami_i18n::{Catalog, Language, MessageValue};
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    use azami_plugin::worker::NativeSocket;
    use azami_plugin::worker::{NativeRouteRejection, NativeSessionIdentity};
    use azami_plugin::{SessionId, TargetId, WorkerHost};
    use sha2::{Digest, Sha256};
    use tokio::{process::Command, time::timeout_at};

    use super::*;

    mod codex;
    mod input_write;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod startup_notice;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) use startup_notice::SENDER as STARTUP_NOTICE_SENDER;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub use startup_notice::startup_notice_child;

    use input_write::{InputDeadline, InputWriteOutcome, InputWriter};

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum CodexReconciliation {
        None,
        Check,
        WaitForListener,
    }

    #[derive(Default)]
    pub(crate) struct CodexDeliveryProbe {
        scans: AtomicU8,
        turn: OnceLock<String>,
    }

    struct CodexHistoryCheck<'a> {
        reference: Option<&'a str>,
        probe: &'a CodexDeliveryProbe,
    }

    /// Route definitions and presentation messages for native Delivery.
    pub struct RuntimeCatalog {
        agents: AgentCatalog,
        messages: Catalog,
    }

    pub fn runtime_catalog(language: Language) -> Result<RuntimeCatalog, ClientError> {
        Ok(RuntimeCatalog {
            agents: AgentCatalog::bundled().map_err(|_| ClientError::InvalidConfiguration)?,
            messages: crate::product_catalog(language)
                .map_err(|_| ClientError::InvalidConfiguration)?,
        })
    }

    pub(super) const CLAUDE_MESSAGE_PREFIX: &str =
        "<cross-session-message from-mode=\"default\">\n";
    pub(super) const CLAUDE_MESSAGE_SUFFIX: &str = "\n</cross-session-message>";

    const CODEX_QUEUE_BODY_BYTES: usize = 128 * 1024;

    fn codex_payload_fits(text: &str) -> bool {
        text.len() <= CODEX_QUEUE_BODY_BYTES
    }

    #[cfg(test)]
    #[test]
    fn codex_queue_limit_counts_utf8_bytes() {
        let remaining = CODEX_QUEUE_BODY_BYTES;
        let text = format!("{}é", "x".repeat(remaining - "é".len()));
        assert!(codex_payload_fits(&text));
        assert!(!codex_payload_fits(&(text + "x")));
    }

    enum Endpoint {
        Codex(CodexQueue),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Claude(NativeSocket),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Antigravity {
            receiver: crate::antigravity::SharedReceiver,
            worker: Box<ConnectedWorker>,
            cancelled: tokio::sync::watch::Receiver<bool>,
        },
    }

    struct SelectedInput<'a> {
        offer: &'a Delivery,
        host: &'a dyn WorkerHost,
        identity: NativeSessionIdentity,
        endpoint: Endpoint,
        // Only the adapter invoked by the one-use gate records a stage here.
        deadline_stage: OnceLock<DeadlineStage>,
    }

    #[derive(Clone, Copy, serde::Serialize)]
    #[serde(rename_all = "snake_case")]
    enum DeadlineStage {
        Selection,
        BeforeAdmission,
        Bind,
        Begin,
        BeforeAdapter,
        Reobservation,
        Connect,
        Initialize,
        BeforeWrite,
    }

    struct DeadlineTiming {
        started: Instant,
        started_at_unix_ms: Option<u128>,
        bind: Option<AdmissionTiming>,
        begin: Option<AdmissionTiming>,
        permit_remaining_ms_at_ack: Option<u128>,
    }

    struct AdmissionTiming {
        start_offset_ms: u128,
        elapsed_ms: u128,
    }

    fn unix_ms() -> Option<u128> {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()
            .map(|elapsed| elapsed.as_millis())
    }

    impl DeadlineTiming {
        fn new(started: Instant) -> Self {
            Self {
                started,
                started_at_unix_ms: unix_ms(),
                bind: None,
                begin: None,
                permit_remaining_ms_at_ack: None,
            }
        }

        fn admission_timing(&self, started: Instant) -> AdmissionTiming {
            AdmissionTiming {
                start_offset_ms: started.duration_since(self.started).as_millis(),
                elapsed_ms: started.elapsed().as_millis(),
            }
        }

        fn fields(
            &self,
            delivery_id: &str,
            stage: DeadlineStage,
        ) -> serde_json::Map<String, serde_json::Value> {
            [
                ("event", serde_json::json!("native_delivery_deadline")),
                ("delivery_id", serde_json::json!(delivery_id)),
                ("stage", serde_json::json!(stage)),
                (
                    "started_at_unix_ms",
                    serde_json::json!(self.started_at_unix_ms),
                ),
                ("timestamp_unix_ms", serde_json::json!(unix_ms())),
                (
                    "bind_start_offset_ms",
                    serde_json::json!(self.bind.as_ref().map(|rpc| rpc.start_offset_ms)),
                ),
                (
                    "bind_ms",
                    serde_json::json!(self.bind.as_ref().map(|rpc| rpc.elapsed_ms)),
                ),
                (
                    "begin_start_offset_ms",
                    serde_json::json!(self.begin.as_ref().map(|rpc| rpc.start_offset_ms)),
                ),
                (
                    "begin_ms",
                    serde_json::json!(self.begin.as_ref().map(|rpc| rpc.elapsed_ms)),
                ),
                (
                    "permit_remaining_ms_at_ack",
                    serde_json::json!(self.permit_remaining_ms_at_ack),
                ),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
        }

        fn log(&self, delivery_id: &str, stage: DeadlineStage) {
            let diagnostic = serde_json::Value::Object(self.fields(delivery_id, stage));
            crate::diagnostics::emit(
                crate::diagnostics::Priority::Cause,
                format_args!("{diagnostic}"),
            );
        }
    }

    fn bound_session(
        sessions: Vec<NativeSessionIdentity>,
        target: &TargetId,
        binding: &SessionId,
    ) -> Result<NativeSessionIdentity, NativeRouteRejection> {
        let mut matches = sessions
            .into_iter()
            .filter(|session| &session.target == target);
        let session = matches
            .next()
            .ok_or(NativeRouteRejection::AgentSessionMissing)?;
        if matches.next().is_some() {
            return Err(NativeRouteRejection::PaneMismatch);
        }
        if &session.binding != binding {
            return Err(NativeRouteRejection::BindingMismatch);
        }
        Ok(session)
    }

    fn compare_native_identity(
        expected: &NativeSessionIdentity,
        observed: &NativeSessionIdentity,
    ) -> Result<(), NativeRouteRejection> {
        if observed.target != expected.target {
            return Err(NativeRouteRejection::DestinationPaneChanged);
        }
        if observed.binding != expected.binding {
            return Err(NativeRouteRejection::BindingMismatch);
        }
        if observed.id != expected.id || observed.agent_label != expected.agent_label {
            return Err(NativeRouteRejection::AgentSessionMismatch);
        }
        Ok(())
    }

    #[derive(serde::Serialize)]
    struct ForegroundReobservation {
        last_count_mismatch: Option<&'static str>,
        observations: u32,
        last_observation_timed_out: bool,
        elapsed_ms: u64,
    }

    fn native_deferral_diagnostic(
        offer: &Delivery,
        stage: &'static str,
        reason: NativeRouteRejection,
        reobservation: Option<&ForegroundReobservation>,
    ) -> serde_json::Value {
        let mut diagnostic = serde_json::json!({
            "event": "native_delivery_deferred",
            "stage": stage,
            "delivery_id": offer.delivery_id,
            "purpose": match offer.purpose.as_known() {
                Some(DeliveryPurpose::Work) => "work",
                Some(DeliveryPurpose::TaskCancellation) => "task_cancellation",
                Some(DeliveryPurpose::TeamMessage) => "team_message",
                _ => "unknown",
            },
            "notice_attempt": offer.notice_attempt,
            "reason": reason.code(),
        });
        if let Some(count) = foreground_count_mismatch(reason) {
            diagnostic["foreground_count"] = serde_json::json!(count);
        }
        if let Some(reobservation) = reobservation {
            diagnostic["foreground_reobservation"] = serde_json::json!(reobservation);
        }
        diagnostic
    }

    fn log_native_deferral(offer: &Delivery, stage: &'static str, reason: NativeRouteRejection) {
        crate::diagnostics::emit(
            crate::diagnostics::Priority::Routine,
            format_args!("{}", native_deferral_diagnostic(offer, stage, reason, None)),
        );
    }

    #[derive(Debug, thiserror::Error)]
    pub enum HookReceiptValidationError {
        #[error("hook evidence missing")]
        EvidenceMissing,
        #[error("live session observation unavailable")]
        ObservationUnavailable,
        #[error("hook session is absent from current observation")]
        SessionMissing,
        #[error("hook session did not match exactly one live session")]
        SessionMismatch,
    }

    const DEFAULT_RECEIPT_OBSERVATION_BUDGET: Duration = Duration::from_millis(250);
    const MAX_RECEIPT_RETRY_RESERVE: Duration = Duration::from_millis(250);
    const MAX_RECEIPT_RETRY_DELAY: Duration = Duration::from_millis(25);

    /// Accept a hook only when its raw session ID identifies one live session.
    /// The server compares that raw ID and token against the durable Bind.
    pub async fn validate_hook_receipt(
        host: &dyn WorkerHost,
        request: RecordDeliveryReceiptRequest,
    ) -> Option<RecordDeliveryReceiptRequest> {
        validate_hook_receipt_with_budget(Some(host), request, DEFAULT_RECEIPT_OBSERVATION_BUDGET)
            .await
            .ok()
    }

    /// Retry a failed observation once within the caller's delivery budget.
    /// Reserve a short window for the retry if the first observation stalls.
    /// A successful observation with a missing or ambiguous session is final.
    pub async fn validate_hook_receipt_with_budget(
        host: Option<&dyn WorkerHost>,
        request: RecordDeliveryReceiptRequest,
        budget: Duration,
    ) -> Result<RecordDeliveryReceiptRequest, HookReceiptValidationError> {
        validate_hook_receipt_from_peer(host, request, budget, None).await
    }

    pub(super) async fn validate_hook_receipt_from_peer(
        host: Option<&dyn WorkerHost>,
        request: RecordDeliveryReceiptRequest,
        budget: Duration,
        peer_pid: Option<u32>,
    ) -> Result<RecordDeliveryReceiptRequest, HookReceiptValidationError> {
        use HookReceiptValidationError::{
            EvidenceMissing, ObservationUnavailable, SessionMismatch, SessionMissing,
        };

        let evidence = request.hook_evidence.as_option().ok_or(EvidenceMissing)?;
        let host = host.ok_or(ObservationUnavailable)?;
        let deadline = Instant::now()
            .checked_add(budget)
            .ok_or(ObservationUnavailable)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let agent = if let Some(peer) = peer_pid {
            use azami_plugin::claude_process::{ReceiptHookCaller, receipt_hook_caller};

            let id = evidence.session_id.clone();
            let caller = until(
                deadline,
                tokio::task::spawn_blocking(move || receipt_hook_caller(peer, &id)),
            )
            .await
            .and_then(Result::ok)
            .ok_or(ObservationUnavailable)?;
            match caller {
                ReceiptHookCaller::Claude(true) => return Ok(request),
                ReceiptHookCaller::Claude(false) => return Err(SessionMismatch),
                ReceiptHookCaller::Codex => {
                    match until(
                        deadline,
                        host.native_codex_hook_matches(peer, &evidence.session_id),
                    )
                    .await
                    {
                        Some(Some(true)) => return Ok(request),
                        Some(Some(false)) => return Err(SessionMismatch),
                        Some(None) => Some("codex"),
                        None => return Err(ObservationUnavailable),
                    }
                }
                ReceiptHookCaller::Unknown => None,
            }
        } else {
            None
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let agent = {
            let _ = peer_pid;
            None
        };
        // Split the time left after caller classification between the observation
        // and one recheck without extending the original deadline.
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now().into_std());
        let retry_reserve = MAX_RECEIPT_RETRY_RESERVE.min(remaining / 2);
        let retry_delay = MAX_RECEIPT_RETRY_DELAY.min(retry_reserve / 2);
        let first_deadline = deadline - retry_reserve;
        use azami_plugin::worker::ReceiptSessionMatch;
        let observed = || async {
            let observed = host
                .receipt_session_match(&evidence.session_id, agent)
                .await?;
            if observed == ReceiptSessionMatch::ObserverAbsent && agent.is_none() {
                return Err(azami_plugin::HostUnavailable);
            }
            Ok(observed)
        };
        let matches = match until(first_deadline, observed()).await {
            Some(Ok(matches)) => matches,
            _ => {
                tokio::time::sleep(retry_delay).await;
                until(deadline, observed())
                    .await
                    .and_then(Result::ok)
                    .ok_or(ObservationUnavailable)?
            }
        };
        match matches {
            ReceiptSessionMatch::Match => Ok(request),
            ReceiptSessionMatch::Missing | ReceiptSessionMatch::ObserverAbsent => {
                Err(SessionMissing)
            }
            ReceiptSessionMatch::Mismatch => Err(SessionMismatch),
        }
    }

    /// Resolve one route and request its one-time permission only after Bind.
    ///
    /// # Errors
    /// Returns invalid offers and connection failures to the Worker.
    pub async fn handle_offer(
        host: &dyn WorkerHost,
        catalog: &RuntimeCatalog,
        worker: &ConnectedWorker,
        gate: &DeliveryInputGate,
        offer: Delivery,
        budget: Duration,
    ) -> Result<(), ClientError> {
        handle_offer_with(host, catalog, worker, gate, offer, budget, codex_executable).await
    }

    type DirectStartWatch<'a> = (
        tokio::sync::watch::Receiver<bool>,
        &'a azami_client::DirectStart,
    );

    /// Submit the body to the route of the agent currently at the target.
    pub(crate) async fn try_direct_input<
        F: Future<Output = Result<(), DirectWindowError>> + Send,
    >(
        host: &dyn WorkerHost,
        agents: &AgentCatalog,
        offer: &Delivery,
        target: &TargetId,
        text: &str,
        (deadline, reconciliation, codex_unconfirmed, history_scans, worker, cancellation): (
            Instant,
            CodexReconciliation,
            bool,
            &CodexDeliveryProbe,
            Option<&ConnectedWorker>,
            Option<DirectStartWatch<'_>>,
        ),
        (watch, check_receipt): (
            impl Fn(&str, azami_client::DirectDeliveryRoute) -> bool,
            impl Fn() -> F,
        ),
    ) -> DirectInput {
        try_direct_input_with(
            host,
            agents,
            offer,
            target,
            text,
            (
                deadline,
                reconciliation,
                codex_unconfirmed,
                history_scans,
                worker,
                cancellation,
            ),
            (codex_queue, watch, check_receipt),
        )
        .await
        .unwrap_or_else(DirectInput::Window)
    }

    async fn try_direct_input_with<F: Future<Output = Result<(), DirectWindowError>> + Send>(
        host: &dyn WorkerHost,
        agents: &AgentCatalog,
        offer: &Delivery,
        target: &TargetId,
        text: &str,
        (deadline, reconciliation, codex_unconfirmed, history_scans, worker, cancellation): (
            Instant,
            CodexReconciliation,
            bool,
            &CodexDeliveryProbe,
            Option<&ConnectedWorker>,
            Option<DirectStartWatch<'_>>,
        ),
        (find_queue, watch, check_receipt): (
            impl AsyncFn(&str, Instant) -> Result<CodexQueue, NativeRouteRejection>,
            impl Fn(&str, azami_client::DirectDeliveryRoute) -> bool,
            impl Fn() -> F,
        ),
    ) -> Result<DirectInput, DirectWindowError> {
        use azami_client::DirectDeliveryRoute as Route;

        let expected_window = offer
            .window_id
            .as_deref()
            .filter(|id| valid_window_id(id))
            .ok_or(DirectWindowError::MissingOfferIdentity)?;
        let notice_recheck = is_reconcilable_notice(offer)
            && (offer.action.as_known() == Some(azami_client::DeliveryAction::Reconcile)
                || reconciliation != CodexReconciliation::None);
        if notice_recheck {
            check_receipt().await?;
        }
        let codex_unconfirmed = codex_unconfirmed || notice_recheck;
        let verify_window = || verify_direct_window(host, target, expected_window, deadline);
        let unobserved = || {
            if codex_unconfirmed {
                DirectInput::CodexRecheckOnReconnect
            } else {
                DirectInput::Unobserved
            }
        };
        let Some(Ok(sessions)) = until(deadline, host.native_sessions_at(target)).await else {
            return Ok(unobserved());
        };
        let mut sessions = sessions
            .into_iter()
            .filter(|session| session.target == *target);
        let Some(identity) = sessions.next().filter(|_| sessions.next().is_none()) else {
            return Ok(unobserved());
        };
        if identity.agent_label.is_empty() {
            return Ok(unobserved());
        }
        let agent = agents.resolve(&identity.agent_label);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = cancellation;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if agent.is_some_and(|agent| agent.shared_server_conversations) {
            use crate::antigravity::ExistingNotice;

            let Some(copy) = startup_notice::notice_text(offer, &offer.short_reference) else {
                return Ok(DirectInput::Unobserved);
            };
            if target.0 != expected_window || offer.expected_session_id != identity.binding.0 {
                return Err(DirectWindowError::Changed);
            }
            check_receipt().await?;
            let Some(receiver) = until(deadline, crate::antigravity::for_window(target))
                .await
                .flatten()
                .filter(|receiver| receiver.conversation.as_deref() == Some(identity.id.as_str()))
            else {
                return Ok(DirectInput::Unobserved);
            };
            let Some(((cancelled, started), worker)) = cancellation.zip(worker) else {
                return Ok(DirectInput::Native(
                    Route::SessionSocket,
                    SubmissionOutcome::Unavailable,
                ));
            };
            match crate::antigravity::reconcile_original_notice(
                &receiver,
                copy.notice,
                &offer.short_reference,
                deadline,
                worker,
                &cancelled,
            )
            .await
            {
                ExistingNotice::Started => {
                    return Ok(DirectInput::Native(
                        Route::SessionSocket,
                        confirmed_handoff(),
                    ));
                }
                ExistingNotice::Unconfirmed => return Ok(DirectInput::SocketInputUnconfirmed),
                ExistingNotice::NotObserved => {}
            }
            if reconciliation != CodexReconciliation::None || notice_recheck || codex_unconfirmed {
                return Ok(DirectInput::SocketInputUnconfirmed);
            }
            let outcome = match submit_shared_notice(
                receiver,
                offer,
                Submission {
                    target,
                    expected_session: &identity.binding,
                    text,
                    deadline,
                },
                (worker, cancelled),
                || watch(&identity.id, Route::SessionSocket),
            )
            .await
            {
                Ok(outcome) => outcome,
                Err(crate::antigravity::NoticeReservationError::ReceiverBusy) => {
                    return Ok(DirectInput::SharedReceiverBusy);
                }
                Err(crate::antigravity::NoticeReservationError::Unavailable) => {
                    SubmissionOutcome::Unavailable
                }
            };
            if outcome == SubmissionOutcome::Uncertain {
                // Preserve the offer while its hook and history can still arrive.
                let _ = until(deadline, started.wait_for_start()).await;
                return Ok(DirectInput::SocketInputUnconfirmed);
            }
            return Ok(DirectInput::Native(Route::SessionSocket, outcome));
        }
        let route = agent.and_then(|agent| agent.native_routes.first());
        if !offer.recovery_check_id.is_empty() && !matches!(route, Some(NativeRoute::SessionQueue))
        {
            return Err(DirectWindowError::Changed);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if route == Some(&NativeRoute::SessionSocket)
            && reconciliation == CodexReconciliation::Check
            && (offer.delivery_id.starts_with("delivery:message:")
                || offer.delivery_id.starts_with("delivery:report:")
                || is_message_failure_recheck(offer))
        {
            check_receipt().await?;
            if identity.binding.0 == offer.expected_session_id
                && !offer.short_reference.is_empty()
                && verify_window().await.is_ok()
                && let Some(Ok((socket, observed))) =
                    until(deadline, host.native_socket_with_identity(target)).await
                && observed == identity
            {
                let reference = offer.short_reference.clone();
                let history = tokio::task::spawn_blocking(move || {
                    crate::claude::observed_claude_transcript(
                        (socket.process_id, socket.process_generation),
                        &identity.id,
                    )
                    .and_then(|transcript| transcript.open_matching())
                    .is_some_and(|file| claude_delivery_recorded(file, &reference))
                });
                if matches!(until(deadline, history).await, Some(Ok(true))) {
                    return Ok(DirectInput::Native(
                        Route::SessionSocket,
                        if offer.delivery_id.starts_with("delivery:report:") {
                            with_socket_process(confirmed_handoff(), &socket)
                        } else {
                            confirmed_handoff()
                        },
                    ));
                }
            }
            // Claude can hold queued input that is not yet in the transcript.
            return Ok(DirectInput::SocketInputUnconfirmed);
        }
        if codex_unconfirmed && !matches!(route, Some(NativeRoute::SessionQueue)) {
            return Ok(DirectInput::CodexRecheckOnReconnect);
        }
        let Some(route) = route else {
            verify_window().await?;
            return Ok(DirectInput::Terminal);
        };
        match route {
            NativeRoute::SessionQueue => {
                let reconcile = reconciliation != CodexReconciliation::None || notice_recheck;
                let same_thread = offer.expected_session_id == identity.id
                    || offer.expected_session_id == identity.binding.0;
                if reconcile && (!same_thread || offer.short_reference.is_empty()) {
                    return Ok(DirectInput::CodexRecheckOnReconnect);
                }
                if !offer.expected_session_id.is_empty() && !same_thread {
                    return Ok(DirectInput::Native(
                        Route::SessionQueue,
                        SubmissionOutcome::Unavailable,
                    ));
                }
                let endpoint = match until(
                    deadline,
                    host.native_socket_for_window(&identity, expected_window),
                )
                .await
                {
                    Some(Ok(Some(window))) => {
                        verify_window().await?;
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        if let Some(worker) = worker {
                            until(
                                deadline,
                                crate::claude::codex_placement::permits_offer(
                                    &window, worker, offer,
                                ),
                            )
                            .await
                            .unwrap_or(Err(DirectWindowError::Unavailable))?;
                        }
                        Ok(CodexQueue {
                            executable: PathBuf::new(),
                            socket: Some(window.path.clone()),
                            window: Some(window),
                        })
                    }
                    Some(Ok(None)) => find_queue(&identity.id, deadline).await,
                    Some(Err(reason)) => Err(reason),
                    None => Err(NativeRouteRejection::DeadlineExpired),
                };
                let outcome = match endpoint {
                    Ok(endpoint)
                        if reconciliation == CodexReconciliation::WaitForListener
                            && endpoint.socket.is_none() =>
                    {
                        return Ok(DirectInput::CodexEndpointUnavailable);
                    }
                    Err(NativeRouteRejection::SocketMissing) if reconcile => {
                        return Ok(DirectInput::CodexEndpointUnavailable);
                    }
                    Ok(endpoint)
                        if codex_payload_fits(text) && watch(&identity.id, Route::SessionQueue) =>
                    {
                        let session = SessionId(identity.id.clone());
                        match submit_codex(
                            &endpoint,
                            &identity.id,
                            &offer.delivery_id,
                            (
                                Some(&offer.delivery_id),
                                offer.purpose.as_known() == Some(DeliveryPurpose::TeamMessage),
                                false,
                            ),
                            Submission {
                                target,
                                expected_session: &session,
                                text,
                                deadline,
                            },
                            (
                                (|| !watch(&identity.id, Route::SessionQueue), None),
                                async || {
                                    verify_window().await.map_err(DirectQueueError::Window)?;
                                    if let Some(window) = &endpoint.window {
                                        let current = until(deadline, host.native_sessions_at(target))
                                            .await
                                            .and_then(Result::ok)
                                            .ok_or(DirectQueueError::Window(DirectWindowError::Unavailable))?;
                                        if bound_session(current, target, &identity.binding)
                                            .and_then(|live| compare_native_identity(&identity, &live))
                                            .is_err()
                                            || !matches!(until(deadline, host.native_socket_for_window(&identity, expected_window)).await,
                                                Some(Ok(Some(live))) if live == *window)
                                        {
                                            return Err(DirectQueueError::Window(DirectWindowError::Unavailable));
                                        }
                                    }
                                    if !reconcile {
                                        check_receipt().await.map_err(DirectQueueError::Window)?;
                                    }
                                    Ok(())
                                },
                                Some(CodexHistoryCheck {
                                    reference: reconcile.then_some(offer.short_reference.as_str()),
                                    probe: history_scans,
                                }),
                                (
                                    !offer.recovery_check_id.is_empty(),
                                    host.native_session_is_foreground(&identity),
                                ),
                            ),
                            None,
                        )
                        .await
                        {
                            Ok(codex::QueueReply::Accepted)
                                if !offer.delivery_id.starts_with("delivery:message:")
                                    && !offer.delivery_id.starts_with("delivery:report:") =>
                            {
                                return Ok(DirectInput::Native(
                                    Route::CodexQueued,
                                    confirmed_handoff(),
                                ));
                            }
                            Ok(codex::QueueReply::AwaitingPickup | codex::QueueReply::Accepted) => {
                                return Ok(DirectInput::CodexAwaitingPickup);
                            }
                            Ok(codex::QueueReply::TurnPending) => return Ok(DirectInput::CodexTurnPending),
                            Ok(codex::QueueReply::FoundInHistory) => confirmed_handoff(),
                            Ok(codex::QueueReply::NoPickup | codex::QueueReply::ReconciliationIncomplete) => {
                                return Ok(if history_scans.turn.get().is_some() {
                                    DirectInput::CodexEndpointUnavailable
                                } else {
                                    DirectInput::CodexRecheckOnReconnect
                                });
                            }
                            Ok(codex::QueueReply::Refused) => {
                                SubmissionOutcome::DefinitiveNonSubmission(
                                    NonSubmissionReason::RejectedBeforeInput,
                                )
                            }
                            Ok(codex::QueueReply::Uncertain)
                                if reconcile && endpoint.socket.is_none() =>
                            {
                                return Ok(DirectInput::CodexEndpointUnavailable);
                            }
                            Ok(codex::QueueReply::Uncertain) => SubmissionOutcome::Uncertain,
                            Ok(codex::QueueReply::Busy | codex::QueueReply::EndpointUnavailable) => {
                                return Ok(DirectInput::CodexEndpointUnavailable);
                            }
                            Err(DirectQueueError::BeforeInput(NonSubmissionReason::RejectedBeforeInput))
                                if endpoint.window.is_some() =>
                            {
                                return Err(DirectWindowError::CodexUnavailable);
                            }
                            Err(DirectQueueError::BeforeInput(reason)) => {
                                SubmissionOutcome::DefinitiveNonSubmission(reason)
                            }
                            Err(DirectQueueError::Window(reason)) => return Err(reason),
                            Ok(codex::QueueReply::NotLoaded) => {
                                return Ok(DirectInput::CodexThreadMissing);
                            }
                        }
                    }
                    Err(reason) => {
                        log_native_deferral(offer, "selection", reason);
                        if reason == NativeRouteRejection::CodexThreadMissing
                            && !(reconcile || codex_unconfirmed)
                            && offer.delivery_id.starts_with("delivery:message:")
                        {
                            return Ok(DirectInput::CodexThreadMissing);
                        }
                        SubmissionOutcome::Unavailable
                    }
                    _ => SubmissionOutcome::Unavailable,
                };
                if reconcile && !matches!(outcome, SubmissionOutcome::ConfirmedHandoff(_)) {
                    return Ok(DirectInput::CodexRecheckOnReconnect);
                }
                Ok(DirectInput::Native(Route::SessionQueue, outcome))
            }
            NativeRoute::SessionSocket => {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                let outcome = submit_direct_claude(
                    host,
                    target,
                    &offer.expected_session_id,
                    text,
                    deadline,
                    watch,
                    (verify_window(), check_receipt()),
                )
                .await?;
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                let outcome = SubmissionOutcome::Unavailable;
                Ok(DirectInput::Native(Route::SessionSocket, outcome))
            }
        }
    }

    enum DirectQueueError {
        BeforeInput(NonSubmissionReason),
        Window(DirectWindowError),
    }

    impl From<NonSubmissionReason> for DirectQueueError {
        fn from(reason: NonSubmissionReason) -> Self {
            Self::BeforeInput(reason)
        }
    }

    fn valid_window_id(id: &str) -> bool {
        !id.is_empty() && id.len() <= 256
    }

    async fn verify_direct_window(
        host: &dyn WorkerHost,
        target: &TargetId,
        expected: &str,
        deadline: Instant,
    ) -> Result<(), DirectWindowError> {
        match until(deadline, host.window_id_at(target)).await {
            Some(Ok(Some(id))) if valid_window_id(&id) => {
                if id == expected {
                    Ok(())
                } else {
                    Err(DirectWindowError::Changed)
                }
            }
            _ => Err(DirectWindowError::Unavailable),
        }
    }

    fn confirmed_handoff() -> SubmissionOutcome {
        SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
            socket_process: None,
            receipt_id: None,
            observed_at: None,
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn with_socket_process(
        mut outcome: SubmissionOutcome,
        socket: &NativeSocket,
    ) -> SubmissionOutcome {
        if let SubmissionOutcome::ConfirmedHandoff(evidence) = &mut outcome {
            let process = (socket.process_id, socket.process_generation);
            evidence.socket_process = crate::host::foreground_launch(process)
                .map(|launch| format!("{}:{}:{launch}", process.0, process.1));
        }
        outcome
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn claude_delivery_recorded(mut file: std::fs::File, reference: &str) -> bool {
        use std::io::{BufRead as _, BufReader, Read as _, Seek as _, SeekFrom};

        const LIMIT: u64 = 2 * 1024 * 1024;
        if file
            .metadata()
            .and_then(|metadata| file.seek(SeekFrom::Start(metadata.len().saturating_sub(LIMIT))))
            .is_err()
        {
            return false;
        }
        let matches = |text: &str| {
            text.strip_prefix("Another Claude session sent a message:\n")
                .or_else(|| {
                    text.strip_prefix(
                        "Another Claude session sent a message while you were working:\n",
                    )
                })
                .unwrap_or(text)
                .strip_prefix(CLAUDE_MESSAGE_PREFIX)
                .and_then(|frame| frame.rsplit_once(CLAUDE_MESSAGE_SUFFIX))
                .and_then(|(body, _)| DeliveryFrame::reference(body))
                == Some(reference)
        };
        BufReader::new(file.take(LIMIT))
            .split(b'\n')
            .map_while(Result::ok)
            .any(|line| {
                let Ok(record) = serde_json::from_slice::<serde_json::Value>(&line) else {
                    return false;
                };
                let attachment = &record["attachment"];
                let content = match record["type"].as_str() {
                    Some("user") if record["isMeta"] == true => &record["message"]["content"],
                    Some("queue-operation")
                        if matches!(record["operation"].as_str(), Some("enqueue" | "remove")) =>
                    {
                        &record["content"]
                    }
                    Some("attachment")
                        if attachment["type"] == "queued_command"
                            && attachment["commandMode"] == "prompt"
                            && attachment["origin"]["kind"] == "peer" =>
                    {
                        &attachment["prompt"]
                    }
                    _ => return false,
                };
                content.as_str().is_some_and(matches)
                    || content.as_array().into_iter().flatten().any(|block| {
                        block["type"] == "text" && block["text"].as_str().is_some_and(matches)
                    })
            })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn submit_direct_claude(
        host: &dyn WorkerHost,
        target: &TargetId,
        expected_session: &str,
        text: &str,
        deadline: Instant,
        watch: impl Fn(&str, azami_client::DirectDeliveryRoute) -> bool,
        (verify_window, check_receipt): (
            impl Future<Output = Result<(), DirectWindowError>>,
            impl Future<Output = Result<(), DirectWindowError>>,
        ),
    ) -> Result<SubmissionOutcome, DirectWindowError> {
        use tokio::{io::AsyncWriteExt as _, net::UnixStream};

        let Some(Ok((socket, identity))) =
            until(deadline, host.native_socket_with_identity(target)).await
        else {
            return Ok(SubmissionOutcome::Unavailable);
        };
        let continued = |binding: &str| {
            azami_formation::PlainClaudeSession::parse(expected_session)
                .zip(azami_formation::PlainClaudeSession::parse(binding))
                .is_some_and(|(previous, live)| live.continues(previous))
        };
        if identity.binding.0 != expected_session {
            if continued(&identity.binding.0) {
                verify_window.await?;
                return Err(DirectWindowError::ClaudeConversationAdvanced);
            }
            return Ok(SubmissionOutcome::DefinitiveNonSubmission(
                NonSubmissionReason::SessionMismatch,
            ));
        }
        let Some(Ok(mut stream)) = until(deadline, UnixStream::connect(&socket.path)).await else {
            return Ok(SubmissionOutcome::Unavailable);
        };
        if verified_claude_peer(&stream, socket.process_id).is_err() {
            return Ok(SubmissionOutcome::Unavailable);
        }
        let payload = claude_payload(&identity.id, text);
        verify_window.await?;
        check_receipt.await?;
        let Some(Ok((current, observed))) =
            until(deadline, host.native_socket_with_identity(target)).await
        else {
            return Ok(SubmissionOutcome::Unavailable);
        };
        if current != socket || observed != identity {
            if continued(&observed.binding.0) {
                return Err(DirectWindowError::ClaudeConversationAdvanced);
            }
            return Ok(SubmissionOutcome::DefinitiveNonSubmission(
                NonSubmissionReason::SessionMismatch,
            ));
        }
        if !watch(
            &identity.id,
            azami_client::DirectDeliveryRoute::SessionSocket,
        ) {
            return Ok(SubmissionOutcome::Unavailable);
        }
        Ok(
            match until(deadline, stream.write_all(payload.as_bytes())).await {
                Some(Ok(())) => with_socket_process(confirmed_handoff(), &socket),
                _ => SubmissionOutcome::Uncertain,
            },
        )
    }

    fn can_reobserve_foreground(reason: NativeRouteRejection) -> bool {
        matches!(
            reason,
            NativeRouteRejection::ForegroundCountMismatch
                | NativeRouteRejection::ForegroundEmpty
                | NativeRouteRejection::ForegroundMultiple
                | NativeRouteRejection::ForegroundIdentityMismatch
                | NativeRouteRejection::ForegroundChanged
        )
    }

    fn recovery_outcome(reason: NativeRouteRejection) -> RecoveryOutcome {
        match reason {
            NativeRouteRejection::AgentSessionMismatch
            | NativeRouteRejection::BindingMismatch
            | NativeRouteRejection::DestinationPaneChanged => RecoveryOutcome::BindingChanged,
            NativeRouteRejection::ObservationUnavailable
            | NativeRouteRejection::AgentSessionMissing
            | NativeRouteRejection::PaneMismatch
            | NativeRouteRejection::DeadlineExpired => RecoveryOutcome::ObservationUnavailable,
            NativeRouteRejection::AgentUnsupported => RecoveryOutcome::UnsupportedRuntime,
            reason if can_reobserve_foreground(reason) => RecoveryOutcome::ObservationUnavailable,
            _ => RecoveryOutcome::Unavailable,
        }
    }

    async fn defer_native_selection(
        worker: &ConnectedWorker,
        offer: Delivery,
        rejection: NativeRouteRejection,
    ) -> Result<(), ClientError> {
        let waiting_detail = match rejection {
            NativeRouteRejection::ExecutableMissing => {
                DeliveryWaitingDetail::NativeExecutableMissing
            }
            NativeRouteRejection::AgentUnsupported => DeliveryWaitingDetail::NativeAgentUnsupported,
            NativeRouteRejection::SocketMissing => DeliveryWaitingDetail::NativeSocketMissing,
            NativeRouteRejection::CodexThreadMissing => DeliveryWaitingDetail::CodexThreadMissing,
            _ => return defer_unroutable_offer(worker, offer).await,
        };
        let attempt = offer.notice_attempt;
        let mut request = deferral_request(offer, OfferDeferralReason::NoEligibleRoute)?;
        if matches!(
            rejection,
            NativeRouteRejection::SocketMissing
                | NativeRouteRejection::ExecutableMissing
                | NativeRouteRejection::CodexThreadMissing
        ) {
            request.notice_retry_attempt = attempt;
        }
        request.waiting_detail = waiting_detail.into();
        report_offer_deferral(worker, request).await.map(|_| ())
    }

    const fn foreground_count_mismatch(reason: NativeRouteRejection) -> Option<&'static str> {
        match reason {
            NativeRouteRejection::ForegroundEmpty | NativeRouteRejection::SocketMissing => {
                Some("zero")
            }
            NativeRouteRejection::ForegroundMultiple => Some("multiple"),
            _ => None,
        }
    }

    #[cfg(any(target_os = "macos", test))]
    struct SelectionRejection {
        reason: NativeRouteRejection,
        reobservation: Option<ForegroundReobservation>,
    }

    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    async fn probe_native_socket<T>(
        deadline: tokio::time::Instant,
        observe: impl Future<Output = Result<T, NativeRouteRejection>>,
    ) -> Result<T, NativeRouteRejection> {
        if tokio::time::Instant::now() >= deadline {
            return Err(NativeRouteRejection::DeadlineExpired);
        }
        timeout_at(deadline, observe)
            .await
            .unwrap_or(Err(NativeRouteRejection::DeadlineExpired))
    }

    #[cfg(any(target_os = "macos", test))]
    async fn select_macos_claude_socket<T>(
        deadline: tokio::time::Instant,
        observe: impl AsyncFn() -> Result<T, NativeRouteRejection>,
    ) -> Result<T, SelectionRejection> {
        // The default 30-second Delivery budget retains time for admission and input.
        const MAX_REOBSERVATION: Duration = Duration::from_secs(8);
        const REOBSERVATION_INTERVAL: Duration = Duration::from_millis(100);
        let mut reason = match probe_native_socket(deadline, observe()).await {
            Ok(socket) => return Ok(socket),
            Err(reason) => reason,
        };
        if !can_reobserve_foreground(reason) {
            return Err(SelectionRejection {
                reason,
                reobservation: None,
            });
        }
        let started = tokio::time::Instant::now();
        let retry_deadline = deadline.min(started + MAX_REOBSERVATION);
        let mut reobservation = ForegroundReobservation {
            last_count_mismatch: foreground_count_mismatch(reason),
            observations: 1,
            last_observation_timed_out: false,
            elapsed_ms: 0,
        };
        while can_reobserve_foreground(reason) {
            let next = tokio::time::Instant::now() + REOBSERVATION_INTERVAL;
            if next >= retry_deadline {
                break;
            }
            tokio::time::sleep_until(next).await;
            if tokio::time::Instant::now() >= retry_deadline {
                break;
            }
            reobservation.observations += 1;
            reason = match timeout_at(retry_deadline, observe()).await {
                Ok(Ok(socket)) => return Ok(socket),
                Ok(Err(reason)) => reason,
                Err(_) => {
                    reobservation.last_observation_timed_out = true;
                    reason = NativeRouteRejection::DeadlineExpired;
                    break;
                }
            };
            if let Some(count) = foreground_count_mismatch(reason) {
                reobservation.last_count_mismatch = Some(count);
            }
        }
        reobservation.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Err(SelectionRejection {
            reason,
            reobservation: Some(reobservation),
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn submit_shared_notice(
        receiver: crate::antigravity::SharedReceiver,
        offer: &Delivery,
        request: Submission<'_>,
        (worker, cancelled): (&ConnectedWorker, tokio::sync::watch::Receiver<bool>),
        allow_submit: impl FnOnce() -> bool,
    ) -> Result<SubmissionOutcome, crate::antigravity::NoticeReservationError> {
        use crate::antigravity::NoticeReservationError::Unavailable;

        let Some(reference) = DeliveryFrame::reference(request.text)
            .filter(|reference| azami_formation::ShortReference::parse(reference).is_some())
        else {
            return Err(Unavailable);
        };
        let Some(copy) = startup_notice::notice_text(offer, reference) else {
            return Err(Unavailable);
        };
        let Some(conversation) = receiver.conversation.clone() else {
            return Err(Unavailable);
        };
        let Some((executable, directory)) = until(request.deadline, receiver.sender_location())
            .await
            .flatten()
        else {
            return Err(Unavailable);
        };
        let Some(expected_server) = receiver.sender_server() else {
            return Err(Unavailable);
        };
        if until(
            request.deadline,
            startup_notice::verify_server(&executable, &directory, expected_server),
        )
        .await
            != Some(true)
        {
            return Err(Unavailable);
        }
        if until(
            request.deadline,
            crate::antigravity::for_window(request.target),
        )
        .await
        .flatten()
        .as_ref()
            != Some(&receiver)
            || Instant::now() >= request.deadline
            || *cancelled.borrow()
            || !allow_submit()
        {
            return Err(Unavailable);
        }
        let reservation = crate::antigravity::reserve_notice(
            receiver,
            copy.notice,
            (request.text, &copy.guidance, copy.identity.as_deref()),
            reference,
            request.deadline,
            cancelled,
            worker,
        )?;
        match startup_notice::launch(&executable, &directory, &conversation, reservation.notice()) {
            Ok(()) => Ok(SubmissionOutcome::Uncertain),
            Err(_) => {
                reservation.abort();
                Err(Unavailable)
            }
        }
    }

    async fn handle_offer_with(
        host: &dyn WorkerHost,
        catalog: &RuntimeCatalog,
        worker: &ConnectedWorker,
        gate: &DeliveryInputGate,
        offer: Delivery,
        budget: Duration,
        find_codex: impl AsyncFn(&str, Instant) -> Result<CodexQueue, NativeRouteRejection>,
    ) -> Result<(), ClientError> {
        let recovery_check = offer.action.as_known() == Some(DeliveryAction::CheckRecovery);
        match offer.action.as_known() {
            Some(DeliveryAction::CheckRecovery) => {}
            Some(DeliveryAction::Reconcile | DeliveryAction::HandOff) => return Ok(()),
            Some(DeliveryAction::FencedHandOff) => {}
            _ => return Err(ClientError::ProtocolIncompatible),
        }
        let target = TargetId(offer.pane_id.clone());
        let binding = SessionId(offer.expected_session_id.clone());
        if target.0.is_empty() || binding.0.is_empty() || offer.delivery_id.is_empty() {
            return Err(ClientError::ProtocolIncompatible);
        }
        if !DeliveryFrame::is_valid_id(&offer.delivery_id) {
            if recovery_check {
                return report_recovery(worker, offer, RecoveryOutcome::InvalidIdentity).await;
            }
            return defer_unroutable_offer(worker, offer).await;
        }
        let started = Instant::now();
        let deadline = started
            .checked_add(budget)
            .ok_or(ClientError::InvalidConfiguration)?;
        let mut timing = DeadlineTiming::new(started);
        let observation = until(deadline, host.native_sessions_at(&target)).await;
        let sessions = match observation {
            Some(Ok(sessions)) => sessions,
            Some(Err(_)) | None => {
                if observation.is_none() && !recovery_check {
                    timing.log(&offer.delivery_id, DeadlineStage::Selection);
                } else {
                    log_native_deferral(
                        &offer,
                        "selection",
                        NativeRouteRejection::ObservationUnavailable,
                    );
                }
                if recovery_check {
                    return report_recovery(worker, offer, RecoveryOutcome::ObservationUnavailable)
                        .await;
                }
                return OfferDeferralReason::ObservationUnavailable
                    .report(worker, offer)
                    .await;
            }
        };
        let identity = match bound_session(sessions, &target, &binding) {
            Ok(identity) => identity,
            Err(reason) => {
                log_native_deferral(&offer, "selection", reason);
                let outcome = recovery_outcome(reason);
                if recovery_check {
                    return report_recovery(worker, offer, outcome).await;
                }
                let deferral = if outcome == RecoveryOutcome::BindingChanged {
                    OfferDeferralReason::BindingChanged
                } else {
                    OfferDeferralReason::ObservationUnavailable
                };
                return deferral.report(worker, offer).await;
            }
        };
        let Some(agent) = catalog.agents.resolve(&identity.agent_label) else {
            log_native_deferral(&offer, "selection", NativeRouteRejection::AgentUnsupported);
            if recovery_check {
                return report_recovery(worker, offer, RecoveryOutcome::UnsupportedRuntime).await;
            }
            return defer_native_selection(worker, offer, NativeRouteRejection::AgentUnsupported)
                .await;
        };
        let mut endpoint = None;
        let mut rejection = NativeRouteRejection::NoEligibleRoute;
        let mut last_route = None;
        #[cfg(target_os = "macos")]
        let mut reobservation = None;
        #[cfg(not(target_os = "macos"))]
        let reobservation: Option<ForegroundReobservation> = None;
        let shared = cfg!(any(target_os = "linux", target_os = "macos"))
            && agent.shared_server_conversations;
        let route = if shared {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            {
                endpoint = until(deadline, crate::antigravity::for_window(&target))
                    .await
                    .flatten()
                    .filter(|receiver| {
                        receiver.conversation.as_deref() == Some(identity.id.as_str())
                    })
                    .map(|receiver| Endpoint::Antigravity {
                        receiver,
                        worker: Box::new(worker.clone()),
                        cancelled: gate.cancelled.subscribe(),
                    });
            }
            if endpoint.is_none() {
                rejection = NativeRouteRejection::ObservationUnavailable;
            }
            endpoint.as_ref().map(|_| NativeRoute::SessionSocket)
        } else {
            select_native_route(agent, async |route| {
                last_route = Some(route);
                endpoint = match route {
                    #[cfg(target_os = "linux")]
                    NativeRoute::SessionSocket => {
                        match probe_native_socket(
                            deadline.into(),
                            host.native_socket_diagnostic(&target),
                        )
                        .await
                        {
                            Ok(socket) => Some(Endpoint::Claude(socket)),
                            Err(reason) => {
                                rejection = reason;
                                None
                            }
                        }
                    }
                    #[cfg(target_os = "macos")]
                    NativeRoute::SessionSocket => {
                        match select_macos_claude_socket(deadline.into(), async || {
                            host.native_socket_diagnostic(&target).await
                        })
                        .await
                        {
                            Ok(socket) => {
                                match compare_native_identity(&identity, &socket.identity) {
                                    Ok(()) => Some(Endpoint::Claude(socket)),
                                    Err(reason) => {
                                        rejection = reason;
                                        None
                                    }
                                }
                            }
                            Err(failure) => {
                                rejection = failure.reason;
                                reobservation = failure.reobservation;
                                None
                            }
                        }
                    }
                    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                    NativeRoute::SessionSocket => None,
                    NativeRoute::SessionQueue => {
                        match legacy_codex_queue(host, &offer, &identity, deadline, &find_codex)
                            .await
                        {
                            Ok(endpoint) => Some(Endpoint::Codex(endpoint)),
                            Err(reason) => {
                                rejection = reason;
                                None
                            }
                        }
                    }
                };
                endpoint.is_some()
            })
            .await
        };
        let (Some(route), Some(endpoint)) = (route, endpoint) else {
            if rejection == NativeRouteRejection::DeadlineExpired
                && Instant::now() >= deadline
                && !recovery_check
            {
                timing.log(&offer.delivery_id, DeadlineStage::Selection);
            } else {
                crate::diagnostics::emit(
                    crate::diagnostics::Priority::Routine,
                    format_args!(
                        "{}",
                        native_deferral_diagnostic(
                            &offer,
                            "selection",
                            rejection,
                            reobservation.as_ref()
                        )
                    ),
                );
            }
            let outcome = recovery_outcome(rejection);
            if recovery_check {
                return report_recovery(worker, offer, outcome).await;
            }
            if rejection == NativeRouteRejection::DeadlineExpired && offer.notice_attempt != 0 {
                return OfferDeferralReason::ObservationUnavailable
                    .report(worker, offer)
                    .await;
            }
            if rejection == NativeRouteRejection::DeadlineExpired
                && let Some(route) = last_route
            {
                return report_offer_deferral(
                    worker,
                    confirmed_non_submission_request(
                        route,
                        DeferralReason::DeadlineExpired,
                        &offer.delivery_id,
                        "",
                    ),
                )
                .await
                .map(|_| ());
            }
            if outcome == RecoveryOutcome::ObservationUnavailable {
                return OfferDeferralReason::ObservationUnavailable
                    .report(worker, offer)
                    .await;
            }
            return defer_native_selection(worker, offer, rejection).await;
        };
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Endpoint::Codex(codex) = &endpoint
            && let Some(socket) = codex.window.as_ref()
            && let Err(refusal) = until(
                deadline,
                crate::claude::codex_placement::permits_offer(socket, worker, &offer),
            )
            .await
            .unwrap_or(Err(DirectWindowError::Unavailable))
        {
            let (outcome, deferral) = if matches!(refusal, DirectWindowError::Changed) {
                (
                    RecoveryOutcome::BindingChanged,
                    OfferDeferralReason::BindingChanged,
                )
            } else {
                (
                    RecoveryOutcome::ObservationUnavailable,
                    OfferDeferralReason::ObservationUnavailable,
                )
            };
            return if recovery_check {
                report_recovery(worker, offer, outcome).await
            } else {
                deferral.report(worker, offer).await
            };
        }
        let token = if recovery_check {
            "A".repeat(22)
        } else {
            correlation_token()?
        };
        let text = render_delivery_text(&offer, &token, &catalog.messages)?;
        let reference = if recovery_check {
            None
        } else {
            let mut bytes = [0; 4];
            getrandom::fill(&mut bytes).map_err(|_| ClientError::InvalidConfiguration)?;
            Some(azami_formation::ShortReference::from_bytes(bytes).to_string())
        };
        if matches!(endpoint, Endpoint::Codex(_)) && !codex_payload_fits(&text) {
            if recovery_check {
                return report_recovery(worker, offer, RecoveryOutcome::PayloadTooLarge).await;
            }
            let diagnostic = oversized_payload_diagnostic(&catalog.messages, &offer.run_id);
            crate::diagnostics::emit(
                crate::diagnostics::Priority::Cause,
                format_args!("{diagnostic}"),
            );
            return OfferDeferralReason::PayloadTooLarge
                .report(worker, offer)
                .await;
        }
        if recovery_check {
            return report_recovery(worker, offer, RecoveryOutcome::Ready).await;
        }
        let selected = SelectedInput {
            offer: &offer,
            host,
            identity,
            endpoint,
            deadline_stage: OnceLock::new(),
        };
        let request = Submission {
            target: &target,
            expected_session: &binding,
            text: &text,
            deadline,
        };
        let admission = async {
            let bind = BindDeliverySessionRequest {
                command_id: if offer.notice_attempt == 0 {
                    format!("worker-bind:{}:{}", offer.delivery_id, worker.generation())
                } else {
                    format!(
                        "worker-bind:{}:{}:{}",
                        offer.delivery_id,
                        worker.generation(),
                        offer.notice_attempt
                    )
                },
                delivery_id: offer.delivery_id.clone(),
                session_id: binding.0.clone(),
                native_session_id: Some(selected.identity.id.clone()),
                token_digest: Sha256::digest(token.as_bytes()).to_vec(),
                short_reference_digest: reference.as_ref().map_or_else(Vec::new, |reference| {
                    Sha256::digest(reference.as_bytes()).to_vec()
                }),
                ..Default::default()
            };
            let bind_started = Instant::now();
            let reply = until(deadline, worker.bind_delivery_session_with_reference(bind)).await;
            timing.bind = Some(timing.admission_timing(bind_started));
            let binding_reply = check_admission(
                &catalog.messages,
                &offer,
                AdmissionStep::BindSession,
                reply,
                &timing,
            )?;
            let event = binding_reply.event_id;
            let compact_reference = if binding_reply.short_reference_registered {
                Some(
                    reference
                        .as_deref()
                        .ok_or(ClientError::ProtocolIncompatible)?,
                )
            } else {
                None
            };
            let accepts_private_body =
                offer.purpose.as_known() == Some(DeliveryPurpose::TeamMessage);
            let begin = async || {
                worker
                    .begin_delivery_input_with_body(
                        &offer.delivery_id,
                        &binding.0,
                        &event,
                        accepts_private_body,
                    )
                    .await
            };
            let mut retry_delay = Duration::from_millis(100);
            let begin_started = Instant::now();
            let result = loop {
                if !gate.is_open() {
                    return Err(ClientError::OutcomeUnknown);
                }
                let result = until(deadline, begin()).await;
                if !matches!(result, Some(Err(error))
                if offer.notice_attempt != 0 && matches!(
                    error.code(),
                    "delivery_observation_unavailable" | "delivery_worker_maintenance"
                )) {
                    break result;
                }
                // Both refusals roll back admission. Keep the notice's bind
                // and stop waiting if the Worker starts draining.
                match wait_for_admission_retry(gate, deadline, retry_delay).await {
                    AdmissionRetry::Ready => {}
                    AdmissionRetry::Deadline => break None,
                    AdmissionRetry::Stopped => return Err(ClientError::OutcomeUnknown),
                }
                retry_delay = (retry_delay * 2).min(Duration::from_millis(500));
            };
            timing.begin = Some(timing.admission_timing(begin_started));
            let (permit, private_body) = check_admission(
                &catalog.messages,
                &offer,
                AdmissionStep::BeginInput,
                result,
                &timing,
            )?;
            timing.permit_remaining_ms_at_ack = permit
                .deadline_for(&offer.delivery_id, &binding.0, worker.generation())
                .map(|deadline| {
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis()
                });
            let private_body = private_body.as_deref().filter(|_| accepts_private_body);
            let text = if compact_reference.is_some() || private_body.is_some() {
                Some(render_native_delivery_text(
                    &offer,
                    &token,
                    &catalog.messages,
                    compact_reference,
                    private_body,
                )?)
            } else {
                None
            };
            Ok((permit, text))
        };
        match route_delivery_with_text(gate, &selected, route, request, admission).await {
            Ok(None) | Err(ClientError::OutcomeUnknown) => Ok(()),
            Ok(Some(disposition)) => {
                if let DeliveryDisposition::Deferred {
                    reason,
                    admission_event_id,
                    ..
                } = &disposition
                {
                    let detail = match reason {
                        DeferralReason::DeadlineExpired => {
                            let stage = selected.deadline_stage.get().copied().unwrap_or(
                                if admission_event_id.is_some() {
                                    DeadlineStage::BeforeAdapter
                                } else {
                                    DeadlineStage::BeforeAdmission
                                },
                            );
                            timing.log(&offer.delivery_id, stage);
                            None
                        }
                        DeferralReason::SessionMismatch => Some("session_mismatch"),
                        DeferralReason::RejectedBeforeInput => Some("rejected_before_input"),
                        DeferralReason::Unavailable => Some("unavailable"),
                    };
                    if let Some(detail) = detail {
                        log_input_diagnostic(
                            &catalog.messages,
                            &offer.run_id,
                            "before_input",
                            detail,
                            InputOutcome::RefusedBeforeInput,
                        );
                    }
                    disposition.persist_deferral(worker).await?;
                } else if let DeliveryDisposition::Confirmed { delivery_id, .. } = &disposition
                    && let Some(receipt) =
                        disposition.receipt_request(&format!("worker-received:{delivery_id}"))?
                {
                    gate.worker_receipt.record(worker, receipt).await?;
                }
                Ok(())
            }
            Err(error) if error.code() == "delivery_observation_unavailable" => {
                OfferDeferralReason::ObservationUnavailable
                    .report(worker, offer)
                    .await
            }
            Err(error) if error.code() == "delivery_worker_maintenance" => {
                // Only work offers can recover through a deferred successor.
                if offer.purpose.as_known() == Some(azami_client::DeliveryPurpose::Work) {
                    OfferDeferralReason::WorkerMaintenance
                        .report(worker, offer)
                        .await?;
                }
                Ok(())
            }
            Err(error) if super::admission_refused(error) => Ok(()),
            Err(error) => Err(error),
        }
    }

    #[derive(Clone, Copy)]
    enum AdmissionStep {
        BindSession,
        BeginInput,
    }

    impl AdmissionStep {
        fn code(self) -> &'static str {
            match self {
                Self::BindSession => "bind_session",
                Self::BeginInput => "begin_input",
            }
        }
    }

    #[derive(Debug, thiserror::Error)]
    enum AdmissionFailure {
        #[error("the Delivery deadline elapsed")]
        Deadline,
        #[error("an earlier binding may still have evidence")]
        BindingConflict,
        #[error(transparent)]
        Rpc(#[from] ClientError),
    }

    impl AdmissionFailure {
        fn resolve<T>(
            step: AdmissionStep,
            result: Option<Result<T, ClientError>>,
        ) -> Result<T, Self> {
            match result {
                Some(Ok(value)) => Ok(value),
                Some(Err(error))
                    if matches!(step, AdmissionStep::BindSession)
                        && error.code() == "ledger_command_conflict" =>
                {
                    Err(Self::BindingConflict)
                }
                Some(Err(error)) => Err(Self::Rpc(error)),
                None => Err(Self::Deadline),
            }
        }

        fn client_error(&self) -> ClientError {
            match self {
                Self::Rpc(error) => *error,
                Self::BindingConflict | Self::Deadline => ClientError::OutcomeUnknown,
            }
        }

        fn reason(&self) -> &'static str {
            match self {
                Self::Deadline => "delivery_deadline_expired",
                Self::BindingConflict => "ledger_command_conflict",
                Self::Rpc(error) => error.code(),
            }
        }

        fn outcome(&self) -> InputOutcome {
            match self {
                Self::Rpc(error) if error.code() == "delivery_outcome_recorded" => {
                    InputOutcome::AlreadyRecorded
                }
                Self::Rpc(error)
                    if matches!(
                        error.code(),
                        "delivery_observation_unavailable" | "delivery_worker_maintenance"
                    ) || (delivery_refused(error)
                        && error.code() != "delivery_input_already_admitted") =>
                {
                    InputOutcome::RefusedBeforeInput
                }
                _ => InputOutcome::AdmissionUnconfirmed,
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum InputOutcome {
        RefusedBeforeInput,
        AdmissionUnconfirmed,
        AlreadyRecorded,
    }

    impl InputOutcome {
        fn code_and_message(self) -> (&'static str, &'static str) {
            match self {
                Self::RefusedBeforeInput => {
                    ("refused_before_input", "worker-delivery-input-refused")
                }
                Self::AdmissionUnconfirmed => (
                    "admission_unconfirmed",
                    "worker-delivery-admission-unconfirmed",
                ),
                Self::AlreadyRecorded => ("outcome_recorded", "worker-delivery-outcome-recorded"),
            }
        }
    }

    fn team_show_command(run: &str) -> String {
        format!("azami team show {}", shell_argument(run))
    }

    fn oversized_payload_diagnostic(catalog: &Catalog, run: &str) -> serde_json::Value {
        let command = team_show_command(run);
        let worker = "azami node show";
        let message = catalog
            .render(
                "worker-delivery-payload-too-large",
                &[
                    ("command", MessageValue::Text(&command)),
                    ("worker", MessageValue::Text(worker)),
                ],
            )
            .ok();
        serde_json::json!({
            "event": "native_delivery_deferred",
            "stage": "before_input",
            "reason": "payload_too_large",
            "retry_safe": false,
            "next_commands": [command, worker],
            "message": message,
        })
    }

    fn input_diagnostic(
        catalog: &Catalog,
        run: &str,
        step: &'static str,
        reason: &'static str,
        outcome: InputOutcome,
    ) -> serde_json::Value {
        let command = team_show_command(run);
        let (outcome, key) = outcome.code_and_message();
        let stage = catalog
            .render(
                "worker-delivery-input-stage",
                &[("stage", MessageValue::Text(step))],
            )
            .ok();
        let detail = catalog
            .render(
                "worker-delivery-input-reason",
                &[("reason", MessageValue::Text(reason))],
            )
            .ok();
        let message = catalog
            .render(
                key,
                &[
                    (
                        "stage",
                        MessageValue::Text(stage.as_deref().unwrap_or(step)),
                    ),
                    (
                        "reason",
                        MessageValue::Text(detail.as_deref().unwrap_or(reason)),
                    ),
                    ("command", MessageValue::Text(&command)),
                ],
            )
            .ok();
        serde_json::json!({
            "event": "native_delivery_input",
            "stage": step,
            "reason": reason,
            "outcome": outcome,
            "retry_safe": false,
            "next_commands": [command],
            "message": message,
        })
    }

    fn log_input_diagnostic(
        catalog: &Catalog,
        run: &str,
        step: &'static str,
        reason: &'static str,
        outcome: InputOutcome,
    ) {
        let diagnostic = input_diagnostic(catalog, run, step, reason, outcome);
        crate::diagnostics::emit(
            crate::diagnostics::Priority::Cause,
            format_args!("{diagnostic}"),
        );
    }

    fn check_admission<T>(
        catalog: &Catalog,
        offer: &Delivery,
        step: AdmissionStep,
        reply: Option<Result<T, ClientError>>,
        timing: &DeadlineTiming,
    ) -> Result<T, ClientError> {
        AdmissionFailure::resolve(step, reply).map_err(|failure| {
            let mut diagnostic = input_diagnostic(
                catalog,
                &offer.run_id,
                step.code(),
                failure.reason(),
                failure.outcome(),
            );
            diagnostic["delivery_id"] = serde_json::json!(offer.delivery_id);
            diagnostic["purpose"] = serde_json::json!(format!("{:?}", offer.purpose));
            if matches!(
                failure,
                AdmissionFailure::Deadline | AdmissionFailure::Rpc(ClientError::DeadlineExceeded)
            ) && let Some(fields) = diagnostic.as_object_mut()
            {
                let stage = match step {
                    AdmissionStep::BindSession => DeadlineStage::Bind,
                    AdmissionStep::BeginInput => DeadlineStage::Begin,
                };
                fields.extend(timing.fields(&offer.delivery_id, stage));
            }
            crate::diagnostics::emit(
                crate::diagnostics::Priority::Cause,
                format_args!("{diagnostic}"),
            );
            failure.client_error()
        })
    }

    /// Build the native input text from the server's offer and the correlation token.
    ///
    /// # Errors
    /// Rejects incomplete Assignment context, an invalid frame, or an invalid message catalog.
    pub fn render_delivery_text(
        offer: &Delivery,
        token: &str,
        catalog: &Catalog,
    ) -> Result<String, ClientError> {
        render_native_delivery_text(offer, token, catalog, None, None)
    }

    pub(crate) fn render_first_task(offer: &Delivery) -> Result<String, ClientError> {
        let mut task = offer.clone();
        task.short_reference.clear();
        let catalog = crate::product_catalog(Language::English)
            .map_err(|_| ClientError::InvalidConfiguration)?;
        render_native_delivery_text(&task, "", &catalog, Some(&offer.short_reference), None)
    }

    fn render_native_delivery_text(
        offer: &Delivery,
        token: &str,
        catalog: &Catalog,
        reference: Option<&str>,
        private_body: Option<&str>,
    ) -> Result<String, ClientError> {
        validate_offer_payload(offer).map_err(|_| ClientError::ProtocolIncompatible)?;
        let message = offer
            .message
            .as_option()
            .ok_or(ClientError::ProtocolIncompatible)?;
        let frame = if reference.is_none() {
            Some(
                DeliveryFrame::new(&offer.delivery_id, token)
                    .ok_or(ClientError::ProtocolIncompatible)?,
            )
        } else {
            None
        };
        let append_frame = |text: &str| match reference {
            Some(reference) => DeliveryFrame::append_reference(text, reference),
            None => frame.as_ref().expect("token frame").append_to(text),
        };
        let short = (offer.short_reference.len() == 8
            && offer
                .short_reference
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit()))
        .then_some(offer.short_reference.as_str());
        if offer.purpose.as_known() == Some(azami_client::DeliveryPurpose::TeamMessage) {
            if message.coordinator_guide_team_name.is_some() {
                let text = catalog
                    .render(
                        "worker-picker-coordinator-guide",
                        &[("run", MessageValue::Text(&offer.run_id))],
                    )
                    .map_err(|_| ClientError::InvalidConfiguration)?;
                return Ok(append_frame(&text));
            }
            if let Some(moved) = message.continuation_moved {
                if message.continuation_member_id.is_empty() || short.is_some() {
                    return Err(ClientError::ProtocolIncompatible);
                }
                let address = display_address(
                    &offer.destination_team_name,
                    &offer.run_id,
                    &message.continuation_member_id,
                );
                let text = catalog
                    .render(
                        if moved {
                            "worker-continuation-moved"
                        } else {
                            "worker-continuation-conflict"
                        },
                        &[("address", MessageValue::Text(&address))],
                    )
                    .map_err(|_| ClientError::InvalidConfiguration)?;
                return Ok(append_frame(&text));
            }
            let command = if let Some(reference) = short {
                format!("azami message read {reference}")
            } else {
                format!(
                    "azami message read {} --team={}",
                    shell_argument(&message.message_id),
                    shell_argument(&offer.run_id),
                )
            };
            let sender = if message.operator_sender {
                catalog
                    .render("worker-team-message-operator", &[])
                    .map_err(|_| ClientError::InvalidConfiguration)?
            } else if message.source_team_id.is_empty() || message.source_member_id.is_empty() {
                String::new()
            } else if let Some(reference) =
                azami_formation::ShortReference::from_team_id(&message.source_team_id)
            {
                let reference = reference.to_string();
                let name = &message.source_team_name;
                let team_label =
                    if name.is_empty() || name == &reference || name == &message.source_team_id {
                        Cow::Borrowed(reference.as_str())
                    } else {
                        let name = display_id(name);
                        Cow::Owned(
                            catalog
                                .render(
                                    "worker-team-sender-name-with-id",
                                    &[
                                        ("name", MessageValue::Text(&name)),
                                        ("id", MessageValue::Text(&reference)),
                                    ],
                                )
                                .map_err(|_| ClientError::InvalidConfiguration)?,
                        )
                    };
                format!(
                    "{team_label}/{}",
                    azami_message::formation::member_label(&message.source_member_id)
                )
            } else {
                display_address(
                    &message.source_team_name,
                    &message.source_team_id,
                    &azami_message::formation::member_label(&message.source_member_id),
                )
            };
            let address = if short.is_some() {
                sender
            } else {
                let recipient = display_address(
                    &offer.destination_team_name,
                    &offer.run_id,
                    &offer.member_id,
                );
                if sender.is_empty() {
                    recipient
                } else {
                    format!("{sender} → {recipient}")
                }
            };
            let address = if !message.operator_sender
                && let Some(reply) = azami_message::formation::message_reply_command(
                    &message.source_team_id,
                    &message.source_member_id,
                    &offer.run_id,
                    &offer.member_id,
                ) {
                format!("{address}\n{reply}")
            } else {
                address
            };
            if let Some(body) = private_body {
                return Ok(append_frame(&format!("{address}\n{body}")));
            }
            let header = catalog
                .render(
                    if message.announcement {
                        "worker-team-announcement"
                    } else {
                        "worker-team-message"
                    },
                    &[
                        ("address", MessageValue::Text(&address)),
                        ("command", MessageValue::Text(&command)),
                    ],
                )
                .map_err(|_| ClientError::InvalidConfiguration)?;
            return Ok(append_frame(&header));
        }
        let task_reference = azami_formation::ShortReference::from_task_id(&offer.assignment_id)
            .map(|reference| reference.to_string());
        let task = short
            .or(task_reference.as_deref())
            .map_or_else(|| display_id(&offer.assignment_id), Cow::Borrowed);
        let scope = short.map_or_else(
            || {
                format!(
                    " · {}",
                    display_address(
                        &offer.destination_team_name,
                        &offer.run_id,
                        &offer.member_id
                    )
                )
            },
            |_| String::new(),
        );
        let (report, task_list) = if let Some(reference) = short
            && offer.purpose.as_known() == Some(azami_client::DeliveryPurpose::Work)
        {
            (
                format!("azami task write {reference} -k result"),
                "azami task list".to_owned(),
            )
        } else {
            let actor = format!("--team={}", shell_argument(&offer.run_id));
            (
                format!(
                    "azami task write {actor} {} --kind result",
                    shell_argument(task_reference.as_deref().unwrap_or(&offer.assignment_id)),
                ),
                format!("azami task list {actor}"),
            )
        };
        let header_key = match offer.purpose.as_known() {
            Some(azami_client::DeliveryPurpose::Work) => "worker-task-delivery",
            Some(azami_client::DeliveryPurpose::TaskCancellation) => "worker-task-cancellation",
            Some(azami_client::DeliveryPurpose::TeamMessage) | None => {
                return Err(ClientError::ProtocolIncompatible);
            }
        };
        let header = catalog
            .render(
                header_key,
                &[
                    ("scope", MessageValue::Text(&scope)),
                    ("task", MessageValue::Text(&task)),
                    ("command", MessageValue::Text(&report)),
                    ("task_list", MessageValue::Text(&task_list)),
                ],
            )
            .map_err(|_| ClientError::InvalidConfiguration)?;
        if message.body.is_empty() {
            return Ok(append_frame(&header));
        }
        Ok(append_frame(&format!("{header}\n\n{}", message.body)))
    }

    fn display_address(name: &str, team: &str, member: &str) -> String {
        let label = if name.is_empty() { team } else { name };
        format!("{}/{}", display_id(label), display_id(member))
    }

    fn display_id(id: &str) -> Cow<'_, str> {
        if id.chars().any(char::is_control) {
            Cow::Owned(id.escape_debug().to_string())
        } else {
            Cow::Borrowed(id)
        }
    }

    fn shell_argument(id: &str) -> String {
        use std::fmt::Write as _;

        if id.chars().any(char::is_control) {
            // ANSI-C quoting preserves control bytes without adding physical lines.
            let mut quoted = String::from("$'");
            for byte in id.bytes() {
                write!(quoted, "\\{byte:03o}").expect("writing to a String is infallible");
            }
            quoted.push('\'');
            quoted
        } else {
            format!("'{}'", id.replace('\'', "'\\''"))
        }
    }

    fn correlation_token() -> Result<String, ClientError> {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| ClientError::InvalidConfiguration)?;
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }

    async fn until<T>(deadline: Instant, operation: impl Future<Output = T>) -> Option<T> {
        if Instant::now() >= deadline {
            return None;
        }
        timeout_at(deadline.into(), operation).await.ok()
    }

    #[derive(Debug, PartialEq, Eq)]
    enum AdmissionRetry {
        Ready,
        Deadline,
        Stopped,
    }

    async fn wait_for_admission_retry(
        gate: &DeliveryInputGate,
        deadline: Instant,
        delay: Duration,
    ) -> AdmissionRetry {
        tokio::select! {
            biased;
            () = gate.closed.notified() => AdmissionRetry::Stopped,
            elapsed = until(deadline, tokio::time::sleep(delay)) => match elapsed {
                Some(()) => AdmissionRetry::Ready,
                None => AdmissionRetry::Deadline,
            },
        }
    }

    struct CodexQueue {
        executable: PathBuf,
        socket: Option<PathBuf>,
        window: Option<azami_plugin::worker::NativeSocket>,
    }

    async fn legacy_codex_listener(
        host: &dyn WorkerHost,
        offer: &Delivery,
        identity: &NativeSessionIdentity,
        deadline: Instant,
    ) -> Result<Option<azami_plugin::worker::NativeSocket>, NativeRouteRejection> {
        until(deadline, async {
            let observed;
            let window = match offer.window_id.as_deref() {
                Some(window) => window,
                None => {
                    observed = host
                        .window_id_at(&identity.target)
                        .await
                        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?;
                    observed.as_deref().unwrap_or_default()
                }
            };
            let socket = host.native_socket_for_window(identity, window).await?;
            if socket.is_none() && identity.target.0.starts_with("tty:") {
                return Err(NativeRouteRejection::SocketMissing);
            }
            Ok(socket)
        })
        .await
        .ok_or(NativeRouteRejection::DeadlineExpired)?
    }

    async fn legacy_codex_queue(
        host: &dyn WorkerHost,
        offer: &Delivery,
        identity: &NativeSessionIdentity,
        deadline: Instant,
        find_codex: impl AsyncFn(&str, Instant) -> Result<CodexQueue, NativeRouteRejection>,
    ) -> Result<CodexQueue, NativeRouteRejection> {
        match legacy_codex_listener(host, offer, identity, deadline).await? {
            Some(window) => Ok(CodexQueue {
                executable: PathBuf::new(),
                socket: Some(window.path.clone()),
                window: Some(window),
            }),
            None => find_codex(&identity.id, deadline).await,
        }
    }

    async fn codex_executable(
        session: &str,
        deadline: Instant,
    ) -> Result<CodexQueue, NativeRouteRejection> {
        let endpoint = codex_queue(session, deadline).await?;
        if let Some(socket) = &endpoint.socket {
            codex::check_thread(socket, session, deadline).await?;
        }
        Ok(endpoint)
    }

    async fn codex_queue(
        session: &str,
        deadline: Instant,
    ) -> Result<CodexQueue, NativeRouteRejection> {
        // The queue also accepts names. Use only native thread UUIDs so an
        // alias cannot redirect input to another session.
        if !codex_thread_id(session) {
            return Err(NativeRouteRejection::NoEligibleRoute);
        }
        let executable = resolve_codex_executable(None, None, deadline).await?;
        let socket = codex_daemon_socket().await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                NativeRouteRejection::SocketMissing
            } else {
                NativeRouteRejection::NoEligibleRoute
            }
        })?;
        Ok(CodexQueue {
            executable,
            socket,
            window: None,
        })
    }

    /// Check the native Codex route with exactly the managed service environment.
    /// Like delivery, this requires Codex native queue support.
    pub async fn codex_executable_in_environment(
        environment: &std::collections::BTreeMap<String, String>,
        working_directory: &std::path::Path,
        deadline: Instant,
    ) -> Option<PathBuf> {
        resolve_codex_executable(Some(environment), Some(working_directory), deadline)
            .await
            .ok()
    }

    async fn resolve_codex_executable(
        environment: Option<&std::collections::BTreeMap<String, String>>,
        working_directory: Option<&std::path::Path>,
        deadline: Instant,
    ) -> Result<PathBuf, NativeRouteRejection> {
        let unavailable = NativeRouteRejection::NoEligibleRoute;
        let path = match environment {
            Some(environment) => environment.get("PATH").map(std::ffi::OsString::from),
            None => std::env::var_os("PATH"),
        };
        let missing = NativeRouteRejection::ExecutableMissing;
        let executable = std::env::split_paths(&path.ok_or(missing)?)
            .filter(|path| path.is_absolute())
            .map(|path| path.join("codex"))
            .find(|path| path.is_file())
            .ok_or(missing)?;
        let mut command = Command::new(&executable);
        let supported = if let (None, None) = (environment, working_directory) {
            static CAPABILITY: tokio::sync::Mutex<Option<CodexQueueCapability>> =
                tokio::sync::Mutex::const_new(None);
            cached_queue_capability(&CAPABILITY, &executable, command, deadline).await?
        } else {
            if let Some(directory) = working_directory {
                command.current_dir(directory);
            }
            if let Some(environment) = environment {
                command.env_clear().envs(environment);
            }
            probe_queue_capability(command, deadline).await?
        };
        supported.then_some(executable).ok_or(unavailable)
    }

    #[derive(PartialEq, Eq)]
    struct ExecutableIdentity {
        device: u64,
        inode: u64,
        length: u64,
        modified: (i64, i64),
        changed: (i64, i64),
    }

    impl ExecutableIdentity {
        fn read(path: &std::path::Path) -> Option<Self> {
            use std::os::unix::fs::MetadataExt as _;

            let metadata = std::fs::metadata(path).ok()?;
            (metadata.is_file() && metadata.ino() != 0).then(|| Self {
                device: metadata.dev(),
                inode: metadata.ino(),
                length: metadata.len(),
                modified: (metadata.mtime(), metadata.mtime_nsec()),
                changed: (metadata.ctime(), metadata.ctime_nsec()),
            })
        }
    }

    struct CodexQueueCapability {
        path: PathBuf,
        identity: ExecutableIdentity,
        supported: bool,
    }

    async fn cached_queue_capability(
        cache: &tokio::sync::Mutex<Option<CodexQueueCapability>>,
        executable: &std::path::Path,
        command: Command,
        deadline: Instant,
    ) -> Result<bool, NativeRouteRejection> {
        let mut cached = until(deadline, cache.lock())
            .await
            .ok_or(NativeRouteRejection::DeadlineExpired)?;
        let identity = ExecutableIdentity::read(executable);
        if let Some(entry) = cached.as_ref()
            && entry.path == executable
            && identity.as_ref() == Some(&entry.identity)
        {
            return Ok(entry.supported);
        }

        // A launcher script can select a different binary while the script
        // itself stays unchanged. Keep probing where that identity is unknown.
        let Some(identity) = identity.filter(|_| native_executable(executable)) else {
            drop(cached);
            return probe_queue_capability(command, deadline).await;
        };
        let supported = probe_queue_capability(command, deadline).await?;
        if ExecutableIdentity::read(executable).as_ref() == Some(&identity) {
            *cached = Some(CodexQueueCapability {
                path: executable.to_owned(),
                identity,
                supported,
            });
        }
        Ok(supported)
    }

    fn native_executable(path: &std::path::Path) -> bool {
        use rustix::fs::{Mode, OFlags, open};
        use std::io::Read as _;

        let Ok(file) = open(
            path,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) else {
            return false;
        };
        let mut magic = [0; 4];
        std::fs::File::from(file).read_exact(&mut magic).is_ok()
            && matches!(
                u32::from_be_bytes(magic),
                0x7f454c46
                    | 0xfeedface
                    | 0xcefaedfe
                    | 0xfeedfacf
                    | 0xcffaedfe
                    | 0xcafebabe
                    | 0xbebafeca
                    | 0xcafebabf
                    | 0xbfbafeca
            )
    }

    async fn probe_queue_capability(
        mut command: Command,
        deadline: Instant,
    ) -> Result<bool, NativeRouteRejection> {
        let unavailable = NativeRouteRejection::NoEligibleRoute;
        let output = until(
            deadline,
            command
                .args(["queue", "--help"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .ok_or(NativeRouteRejection::DeadlineExpired)?
        .map_err(|_| unavailable)?;
        let help = std::str::from_utf8(&output.stdout).map_err(|_| unavailable)?;
        if !output.status.success() {
            return Err(unavailable);
        }
        Ok(help.contains("--thread") && help.contains("--message"))
    }

    pub(crate) fn codex_thread_id(id: &str) -> bool {
        id.len() == 36
            && id.bytes().enumerate().all(|(index, byte)| {
                if matches!(index, 8 | 13 | 18 | 23) {
                    byte == b'-'
                } else {
                    byte.is_ascii_hexdigit()
                }
            })
    }

    impl NativeDelivery for SelectedInput<'_> {
        fn submit<'a>(
            &'a self,
            route: NativeRoute,
            request: Submission<'a>,
            permit: &'a DeliveryInputPermit,
        ) -> HostFuture<'a, SubmissionOutcome> {
            Box::pin(async move {
                let input_deadline = InputDeadline {
                    io: request.deadline,
                    suspend: permit.suspend_deadline(),
                };
                let sessions = match until(
                    request.deadline,
                    self.host.native_sessions_at(request.target),
                )
                .await
                {
                    Some(Ok(sessions)) => sessions,
                    Some(Err(_)) => {
                        log_native_deferral(
                            self.offer,
                            "before_input",
                            NativeRouteRejection::ObservationUnavailable,
                        );
                        return SubmissionOutcome::Unavailable;
                    }
                    None => {
                        let _ = self.deadline_stage.set(DeadlineStage::Reobservation);
                        return SubmissionOutcome::DefinitiveNonSubmission(
                            NonSubmissionReason::DeadlineExpired,
                        );
                    }
                };
                let live_identity =
                    bound_session(sessions, request.target, request.expected_session);
                if let Err(reason) = live_identity
                    .and_then(|identity| compare_native_identity(&self.identity, &identity))
                {
                    log_native_deferral(self.offer, "before_input", reason);
                    if recovery_outcome(reason) != RecoveryOutcome::BindingChanged {
                        return SubmissionOutcome::Unavailable;
                    }
                    return SubmissionOutcome::DefinitiveNonSubmission(
                        NonSubmissionReason::SessionMismatch,
                    );
                }
                let mut stage = DeadlineStage::Connect;
                let outcome = match (&self.endpoint, route) {
                    (Endpoint::Codex(executable), NativeRoute::SessionQueue) => {
                        let deadline = request.deadline;
                        submit_legacy_codex(
                            executable,
                            &self.identity.id,
                            (
                                &self.offer.delivery_id,
                                self.offer.purpose.as_known() == Some(DeliveryPurpose::Work),
                            ),
                            request,
                            input_deadline,
                            async || match legacy_codex_listener(
                                self.host,
                                self.offer,
                                &self.identity,
                                deadline,
                            )
                            .await
                            {
                                Ok(live) if live == executable.window => Ok(()),
                                _ => Err(NonSubmissionReason::RejectedBeforeInput),
                            },
                            &mut stage,
                        )
                        .await
                    }
                    #[cfg(target_os = "linux")]
                    (Endpoint::Claude(socket), NativeRoute::SessionSocket) => {
                        submit_claude(
                            self.offer,
                            self.host,
                            socket,
                            &self.identity,
                            request,
                            input_deadline,
                            &mut stage,
                        )
                        .await
                    }
                    #[cfg(target_os = "macos")]
                    (Endpoint::Claude(socket), NativeRoute::SessionSocket) => {
                        submit_macos_claude(
                            self.offer,
                            self.host,
                            socket,
                            request,
                            input_deadline,
                            &mut stage,
                        )
                        .await
                    }
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    (
                        Endpoint::Antigravity {
                            receiver,
                            worker,
                            cancelled,
                        },
                        NativeRoute::SessionSocket,
                    ) => {
                        if input_deadline.expired() {
                            return SubmissionOutcome::DefinitiveNonSubmission(
                                NonSubmissionReason::DeadlineExpired,
                            );
                        }
                        submit_shared_notice(
                            receiver.clone(),
                            self.offer,
                            request,
                            (worker, cancelled.clone()),
                            || !input_deadline.expired(),
                        )
                        .await
                        .unwrap_or(SubmissionOutcome::Unavailable)
                    }
                    _ => SubmissionOutcome::Unavailable,
                };
                if outcome
                    == SubmissionOutcome::DefinitiveNonSubmission(
                        NonSubmissionReason::DeadlineExpired,
                    )
                {
                    let _ = self.deadline_stage.set(stage);
                }
                outcome
            })
        }
    }

    /// Read the current Codex thread without starting a listener or resuming a thread.
    pub(crate) async fn check_codex_delivery(
        host: &dyn WorkerHost,
        agents: &AgentCatalog,
        (pane, window, session): (&str, &str, &str),
    ) -> Option<bool> {
        let target = TargetId(pane.into());
        until(Instant::now() + Duration::from_millis(150), async {
            if host.window_id_at(&target).await.ok().flatten().as_deref() != Some(window) {
                return None;
            }
            let mut sessions = host
                .native_sessions_at(&target)
                .await
                .ok()?
                .into_iter()
                .filter(|identity| identity.target == target);
            let identity = sessions.next().filter(|_| sessions.next().is_none())?;
            if identity.id != session && identity.binding.0 != session {
                return None;
            }
            if agents
                .resolve(&identity.agent_label)?
                .native_routes
                .first()?
                != &NativeRoute::SessionQueue
            {
                return None;
            }
            let dedicated = host
                .native_socket_for_window(&identity, window)
                .await
                .ok()?;
            let path = match &dedicated {
                Some(socket) => socket.path.clone(),
                None => codex_daemon_socket().await.ok().flatten()?,
            };
            let mut connection =
                CodexConnection::connect_socket_with_window(&path, dedicated.as_ref())
                    .await
                    .ok()?;
            connection.initialize().await?;
            let status = codex::thread_status(&mut connection, &identity.id).await?;
            if status.is_loaded() || dedicated.is_some() {
                return Some(status.is_loaded());
            }
            let foreground = host.native_session_is_foreground(&identity).await.ok()?;
            (host.window_id_at(&target).await.ok().flatten().as_deref() == Some(window))
                .then_some(foreground)
        })
        .await
        .flatten()
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) async fn codex_only_loaded(
        socket: &NativeSocket,
        thread: &str,
        already_verified_root: bool,
    ) -> bool {
        until(
            Instant::now() + Duration::from_millis(150),
            codex_loaded_conversation(socket, already_verified_root.then_some(thread), None),
        )
        .await
        .flatten()
        .as_deref()
            == Some(thread)
    }

    /// A separate connection readiness hint for an observed dedicated Codex window.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub type CodexReadiness = Option<HostFuture<'static, Option<()>>>;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn codex_conversation_changed(frame: &serde_json::Value) -> bool {
        matches!(
            frame["method"].as_str(),
            Some("thread/started" | "thread/closed")
        )
    }

    /// Verify the current conversation and optionally wait for the loaded set to change.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub async fn codex_loaded_conversation(
        socket: &NativeSocket,
        expected: Option<&str>,
        readiness: Option<&mut CodexReadiness>,
    ) -> Option<String> {
        let mut connection =
            CodexConnection::connect_socket_with_window(&socket.path, Some(socket))
                .await
                .ok()?;
        connection.initialize().await?;
        let mut signals = (false, false);
        // An ambiguous inventory can leave thread/read replies in flight.
        let mut request_id = 19;
        let conversation = selectable_codex_conversation(
            &mut connection,
            expected,
            &mut request_id,
            readiness.is_some().then_some(&mut signals),
        )
        .await;
        if let Some(readiness) = readiness.filter(|_| signals.0) {
            *readiness = Some(Box::pin(async move {
                loop {
                    if !std::mem::take(&mut signals.1) {
                        connection
                            .read_matching(usize::MAX, codex_conversation_changed)
                            .await
                            .ok()?;
                    }
                    signals.0 = false;
                    let observed = until(
                        Instant::now() + Duration::from_millis(150),
                        selectable_codex_conversation(
                            &mut connection,
                            None,
                            &mut request_id,
                            Some(&mut signals),
                        ),
                    )
                    .await?;
                    match observed {
                        Some(_) => return Some(()),
                        None if !signals.0 => return None,
                        None => {}
                    }
                }
            }));
        }
        conversation
    }

    /// Whether this App Server has every one of these conversations open, or `None` if it
    /// did not say.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) async fn codex_has_loaded(
        socket: &NativeSocket,
        conversations: &[&str],
    ) -> Option<bool> {
        let mut missing = conversations.to_vec();
        let mut connection =
            CodexConnection::connect_socket_with_window(&socket.path, Some(socket))
                .await
                .ok()?;
        connection.initialize().await?;
        let mut request_id = 19_u64;
        let mut cursor = serde_json::Value::Null;
        // The caller bounds the pages by time.
        loop {
            request_id += 1;
            connection
                .send(
                    &serde_json::json!({
                        "id":request_id, "method":"thread/loaded/list", "params":{"cursor":cursor}
                    })
                    .to_string(),
                )
                .await?;
            let mut response = connection
                .read_matching(usize::MAX, |frame| frame["id"] == request_id)
                .await
                .ok()?;
            let result = response.get_mut("result")?;
            let open = result["data"].as_array()?;
            missing.retain(|conversation| !open.iter().any(|id| id == conversation));
            if missing.is_empty() {
                return Some(true);
            }
            cursor = result["nextCursor"].take();
            if cursor.is_null() {
                return Some(false);
            }
        }
    }

    async fn selectable_codex_conversation(
        connection: &mut CodexConnection,
        expected: Option<&str>,
        request_id: &mut u64,
        mut signals: Option<&mut (bool, bool)>,
    ) -> Option<String> {
        let mut reply = async |connection: &mut CodexConnection,
                               single: Option<u64>,
                               reads: &BTreeMap<u64, &str>| {
            // The caller bounds the probe by time. Busy children can emit many notifications.
            connection
                .read_matching(usize::MAX, |frame| {
                    if let Some((_, changed)) = signals.as_deref_mut() {
                        *changed |= codex_conversation_changed(frame);
                    }
                    frame["id"]
                        .as_u64()
                        .is_some_and(|id| single == Some(id) || reads.contains_key(&id))
                })
                .await
                .ok()
        };
        let mut conversation = None;
        let mut cursor = None;
        let mut seen_cursors = BTreeSet::new();
        let mut checked = BTreeSet::new();
        let mut missing = BTreeSet::new();
        let mut confirming = false;
        let mut root_still_loaded = false;
        loop {
            *request_id += 1;
            connection
                .send(
                    &serde_json::json!({
                        "id":request_id, "method":"thread/loaded/list", "params":{"cursor":cursor}
                    })
                    .to_string(),
                )
                .await?;
            let mut reads = BTreeMap::new();
            let response = reply(connection, Some(*request_id), &reads).await?;
            let result = response.get("result")?;
            for id in result.get("data")?.as_array()? {
                let id = id.as_str().filter(|id| codex_thread_id(id))?;
                if confirming {
                    if missing.contains(id) || !checked.contains(id) {
                        return None;
                    }
                    root_still_loaded |= conversation.as_deref() == Some(id);
                    continue;
                }
                checked.insert(id.to_owned());
                if expected == Some(id) {
                    if conversation.replace(id.to_owned()).is_some() {
                        if let Some((waiting, _)) = &mut signals {
                            *waiting = true;
                        }
                        return None;
                    }
                    continue;
                }
                *request_id += 1;
                connection
                    .send(
                        &serde_json::json!({
                            "id":request_id, "method":"thread/read",
                            "params":{"threadId":id,"includeTurns":false}
                        })
                        .to_string(),
                    )
                    .await?;
                reads.insert(*request_id, id);
            }
            while !reads.is_empty() {
                let response = reply(connection, None, &reads).await?;
                let id = reads.remove(&response["id"].as_u64()?)?;
                if response.get("error").is_some() {
                    missing.insert(id.to_owned());
                    continue;
                }
                let thread = &response["result"]["thread"];
                if thread["id"].as_str() != Some(id) {
                    return None;
                }
                let source = thread["threadSource"].as_str();
                if matches!(source, Some("thread_title" | "tui_side_chat"))
                    || !thread["parentThreadId"].is_null()
                    || thread["source"].get("subAgent").is_some()
                {
                    continue;
                }
                if conversation.replace(id.to_owned()).is_some() {
                    if let Some((waiting, _)) = &mut signals {
                        *waiting = true;
                    }
                    return None;
                }
            }
            match &result["nextCursor"] {
                serde_json::Value::Null if !confirming && !missing.is_empty() => {
                    confirming = true;
                    seen_cursors.clear();
                    cursor = None;
                }
                serde_json::Value::Null => break,
                serde_json::Value::String(next) if seen_cursors.insert(next.clone()) => {
                    cursor = Some(next.clone());
                }
                _ => return None,
            }
        }
        if confirming && conversation.is_some() && !root_still_loaded {
            return None;
        }
        if conversation.is_none()
            && let Some((empty, _)) = signals
        {
            *empty = true;
        }
        conversation
    }

    async fn codex_daemon_socket() -> std::io::Result<Option<PathBuf>> {
        let home = std::env::var_os("CODEX_HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".codex")))
            .filter(|path| path.is_absolute())
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        codex_daemon_socket_at(&home).await
    }

    async fn codex_daemon_socket_at(home: &std::path::Path) -> std::io::Result<Option<PathBuf>> {
        codex::resolve_protected_alias(&home.join("app-server-control/app-server-control.sock"))
            .await
    }

    /// Compute the private Codex endpoint corresponding to a rendezvous alias.
    /// This provides a cleanup path even if Codex died before publishing the alias.
    pub fn codex_protected_socket_path(alias: &std::path::Path) -> std::io::Result<PathBuf> {
        codex::protected_socket_path(alias)
    }

    type CodexSocket = tokio_tungstenite::WebSocketStream<InputWriter<tokio::net::UnixStream>>;

    struct CodexStdio {
        _child: tokio::process::Child,
        input: InputWriter<tokio::process::ChildStdin>,
        output: tokio::io::BufReader<tokio::process::ChildStdout>,
    }

    enum CodexConnection {
        Stdio(Box<CodexStdio>),
        Socket(Box<CodexSocket>),
    }

    impl CodexConnection {
        const MAX_REPLY_BYTES: usize = 1024 * 1024;

        async fn open(endpoint: &CodexQueue) -> Option<Self> {
            if let Some(path) = &endpoint.socket {
                match Self::connect_socket_with_window(path, endpoint.window.as_ref()).await {
                    Ok(socket) => return Some(socket),
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                        ) && endpoint.window.is_none() => {}
                    Err(_) => return None,
                }
            }

            let mut child = Command::new(&endpoint.executable)
                .args(["app-server", "--stdio"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .ok()?;
            let input = child.stdin.take()?;
            let output = tokio::io::BufReader::new(child.stdout.take()?);
            Some(Self::Stdio(Box::new(CodexStdio {
                _child: child,
                input: InputWriter::new(input),
                output,
            })))
        }

        #[cfg(test)]
        async fn connect_socket(path: &std::path::Path) -> std::io::Result<Self> {
            Self::connect_socket_with_window(path, None).await
        }

        async fn connect_socket_with_window(
            path: &std::path::Path,
            window: Option<&azami_plugin::worker::NativeSocket>,
        ) -> std::io::Result<Self> {
            let path = match window {
                Some(window) => {
                    std::borrow::Cow::Owned(codex::verify_window_socket_path(window).await?)
                }
                None => std::borrow::Cow::Borrowed(path),
            };
            let stream = tokio::net::UnixStream::connect(path.as_ref()).await?;
            if stream.peer_cred()?.uid() != rustix::process::geteuid().as_raw() {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            if let Some(window) = window {
                codex::verify_window_peer(&stream, window)?;
            }
            let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
                .max_message_size(Some(Self::MAX_REPLY_BYTES))
                .max_frame_size(Some(Self::MAX_REPLY_BYTES));
            let (socket, _) = tokio_tungstenite::client_async_with_config(
                "ws://localhost/",
                InputWriter::new(stream),
                Some(config),
            )
            .await
            .map_err(std::io::Error::other)?;
            Ok(Self::Socket(Box::new(socket)))
        }

        async fn send(&mut self, json: &str) -> Option<()> {
            use futures_util::SinkExt as _;
            use tokio::io::AsyncWriteExt as _;

            match self {
                Self::Stdio(stdio) => {
                    stdio.input.write_all(json.as_bytes()).await.ok()?;
                    stdio.input.write_all(b"\n").await.ok()
                }
                Self::Socket(socket) => socket
                    .send(tokio_tungstenite::tungstenite::Message::Text(
                        json.to_owned().into(),
                    ))
                    .await
                    .ok(),
            }
        }

        fn begin_input(&mut self, deadline: InputDeadline) {
            match self {
                Self::Stdio(stdio) => stdio.input.begin(deadline, false),
                Self::Socket(socket) => socket.get_mut().begin(deadline, false),
            }
        }

        fn finish_input(&mut self, sent: bool) -> InputWriteOutcome {
            match self {
                Self::Stdio(stdio) => stdio.input.finish(sent),
                Self::Socket(socket) => socket.get_mut().finish(sent),
            }
        }

        async fn send_input(
            &mut self,
            json: &str,
            deadline: Instant,
            input_deadline: Option<InputDeadline>,
        ) -> InputWriteOutcome {
            if let Some(fence) = input_deadline {
                self.begin_input(fence);
            }
            let sent = matches!(
                until(deadline, async {
                    use tokio::io::AsyncWriteExt as _;

                    self.send(json).await?;
                    if input_deadline.is_some()
                        && let Self::Stdio(stdio) = self
                    {
                        stdio.input.flush().await.ok()?;
                    }
                    Some(())
                })
                .await,
                Some(Some(()))
            );
            if input_deadline.is_some() {
                self.finish_input(sent)
            } else if sent {
                InputWriteOutcome::Sent
            } else {
                InputWriteOutcome::Uncertain
            }
        }

        async fn reply(&mut self, id: u64) -> Option<serde_json::Value> {
            self.read_reply(id).await.ok()
        }

        async fn read_reply(&mut self, id: u64) -> std::io::Result<serde_json::Value> {
            self.read_matching(32, |value| value["id"].as_u64() == Some(id))
                .await
        }

        async fn read_matching(
            &mut self,
            limit: usize,
            mut matches: impl FnMut(&serde_json::Value) -> bool,
        ) -> std::io::Result<serde_json::Value> {
            use futures_util::StreamExt as _;
            use std::io::{Error, ErrorKind};
            use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _};
            use tokio_tungstenite::tungstenite::{Error as SocketError, Message};

            for _ in 0..limit {
                let value: serde_json::Value = match self {
                    Self::Stdio(stdio) => {
                        let mut line = Vec::new();
                        let mut bounded = (&mut stdio.output).take(Self::MAX_REPLY_BYTES as u64);
                        if bounded.read_until(b'\n', &mut line).await? == 0 {
                            return Err(ErrorKind::UnexpectedEof.into());
                        }
                        if !line.ends_with(b"\n") {
                            return Err(ErrorKind::InvalidData.into());
                        }
                        serde_json::from_slice(&line)?
                    }
                    Self::Socket(socket) => {
                        let frame = socket
                            .next()
                            .await
                            .ok_or(ErrorKind::UnexpectedEof)?
                            .map_err(|error| match error {
                                SocketError::Capacity(_) => {
                                    Error::new(ErrorKind::InvalidData, error)
                                }
                                SocketError::Io(error) => error,
                                _ => Error::other(error),
                            })?;
                        match frame {
                            Message::Text(text) => serde_json::from_str(text.as_str())?,
                            Message::Close(_) => return Err(ErrorKind::UnexpectedEof.into()),
                            _ => continue,
                        }
                    }
                };
                if matches(&value) {
                    return Ok(value);
                }
            }
            Err(ErrorKind::InvalidData.into())
        }

        async fn active_turn(&mut self, session: &str, id: u64) -> io::Result<Option<String>> {
            use std::io::ErrorKind;

            self.send(&codex::latest_turn_request(session, id))
                .await
                .ok_or(ErrorKind::BrokenPipe)?;
            let reply = self.read_reply(id).await?;
            if id == 3 && reply["error"]["code"] == -32601 && matches!(self, Self::Socket(_)) {
                self.send(&codex::compatible_turn_request(session))
                    .await
                    .ok_or(ErrorKind::BrokenPipe)?;
                let reply = self.read_reply(5).await?;
                return Ok(codex::compatible_active_turn_id(&reply, session));
            }
            Ok(codex::active_turn_id(&reply))
        }

        async fn open_initialized(
            endpoint: &CodexQueue,
            socket_only: bool,
            stage: Option<&mut DeadlineStage>,
        ) -> Option<Self> {
            let mut connection = match (&endpoint.socket, socket_only) {
                (Some(path), true) => {
                    Self::connect_socket_with_window(path, endpoint.window.as_ref())
                        .await
                        .ok()?
                }
                _ => Self::open(endpoint).await?,
            };
            if let Some(stage) = stage {
                *stage = DeadlineStage::Initialize;
            }
            connection.initialize().await?;
            Some(connection)
        }

        async fn initialize(&mut self) -> Option<()> {
            self.send(r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"azami","version":"1"},"capabilities":{"experimentalApi":true}}}"#).await?;
            let reply = self
                .read_matching(usize::MAX, |frame| frame["id"] == 1)
                .await
                .ok()?;
            if reply.get("result").is_none() || reply.get("error").is_some() {
                return None;
            }
            self.send(r#"{"method":"initialized"}"#).await
        }
    }

    async fn submit_legacy_codex<F: Future<Output = Result<(), NonSubmissionReason>>>(
        endpoint: &CodexQueue,
        session: &str,
        (delivery_id, confirm_pickup): (&str, bool),
        request: Submission<'_>,
        input_deadline: InputDeadline,
        verify_window: impl Fn() -> F,
        stage: &mut DeadlineStage,
    ) -> SubmissionOutcome {
        match submit_codex(
            endpoint,
            session,
            delivery_id,
            (None, false, confirm_pickup),
            request,
            (
                (|| input_deadline.expired(), Some(input_deadline)),
                verify_window,
                None,
                (false, std::future::ready(Ok(false))),
            ),
            Some(stage),
        )
        .await
        {
            Ok(codex::QueueReply::NotLoaded) if endpoint.window.is_some() => {
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::RejectedBeforeInput)
            }
            Ok(codex::QueueReply::FoundInHistory) => confirmed_handoff(),
            Ok(_) => SubmissionOutcome::Uncertain,
            Err(reason) => SubmissionOutcome::DefinitiveNonSubmission(reason),
        }
    }

    type CodexInputChecks<'a, DeadlineCheck, VerifyWindow, Foreground> = (
        (DeadlineCheck, Option<InputDeadline>),
        VerifyWindow,
        Option<CodexHistoryCheck<'a>>,
        (bool, Foreground),
    );

    async fn submit_codex<E: From<NonSubmissionReason>, F: Future<Output = Result<(), E>>>(
        endpoint: &CodexQueue,
        session: &str,
        delivery_id: &str,
        (client_message_id, steer_message, confirm_pickup): (Option<&str>, bool, bool),
        request: Submission<'_>,
        ((permit_expired, input_deadline), verify_window, reconciliation, (held, foreground)): CodexInputChecks<
            '_,
            impl Fn() -> bool,
            impl Fn() -> F,
            impl Future<Output = Result<bool, azami_plugin::worker::HostUnavailable>> + Send,
        >,
        mut stage: Option<&mut DeadlineStage>,
    ) -> Result<codex::QueueReply, E> {
        let history = reconciliation
            .as_ref()
            .and_then(|check| Some((check.reference?, check.probe)));
        let verify_conversation = async |connection: &mut CodexConnection| {
            endpoint.window.is_none()
                || until(
                    request.deadline,
                    selectable_codex_conversation(connection, None, &mut 19, None),
                )
                .await
                .flatten()
                .as_deref()
                    == Some(session)
        };
        let before_input = || {
            if Instant::now() >= request.deadline || permit_expired() {
                NonSubmissionReason::DeadlineExpired
            } else {
                NonSubmissionReason::RejectedBeforeInput
            }
        };
        if held && endpoint.socket.is_none() {
            return Ok(if history.is_some() {
                codex::QueueReply::EndpointUnavailable
            } else {
                codex::QueueReply::NotLoaded
            });
        }
        let ready = until(
            request.deadline,
            CodexConnection::open_initialized(
                endpoint,
                history.is_some() || held,
                stage.as_deref_mut(),
            ),
        )
        .await;
        let Some(Some(mut connection)) = ready else {
            if history.is_some() {
                return Ok(codex::QueueReply::EndpointUnavailable);
            }
            return if held {
                Ok(codex::QueueReply::NotLoaded)
            } else {
                Err(before_input().into())
            };
        };
        if let Some(stage) = stage {
            *stage = DeadlineStage::BeforeWrite;
        }
        let require_loaded = endpoint.window.is_some() || held;
        let status_deadline = || {
            request
                .deadline
                .min(Instant::now() + Duration::from_millis(150))
        };
        let probe_thread = async |connection: &mut CodexConnection| {
            until(status_deadline(), codex::thread_status(connection, session))
                .await
                .flatten()
        };
        let mut checked = if require_loaded && (history.is_some() || steer_message) {
            Some(probe_thread(&mut connection).await)
        } else {
            None
        };
        let track_pickup = delivery_id.starts_with("delivery:message:")
            || delivery_id.starts_with("delivery:report:");
        if let Some((reference, probe)) = history {
            if endpoint.window.is_some()
                && !checked
                    .flatten()
                    .is_some_and(codex::ThreadStatus::is_loaded)
            {
                return Ok(codex::QueueReply::EndpointUnavailable);
            }
            let turn = probe.turn.get();
            // History and queue reads use IDs starting at 3 on this connection.
            const TURN_CHECK_ID: u64 = 0;
            if let Some(turn) = turn
                && until(
                    status_deadline(),
                    connection.active_turn(session, TURN_CHECK_ID),
                )
                .await
                .and_then(Result::ok)
                .flatten()
                .as_ref()
                    == Some(turn)
            {
                verify_window().await?;
                return Ok(codex::QueueReply::TurnPending);
            }
            let found = until(
                request.deadline,
                codex::find_submission(
                    &mut connection,
                    session,
                    delivery_id,
                    reference,
                    &probe.scans,
                    (checked.flatten(), turn.is_some()),
                ),
            )
            .await
            .flatten();
            return Ok(match found {
                Some(codex::SubmissionEvidence::InHistory) => {
                    verify_window().await?;
                    codex::QueueReply::FoundInHistory
                }
                Some(codex::SubmissionEvidence::Busy) if track_pickup => {
                    verify_window().await?;
                    codex::QueueReply::Busy
                }
                Some(codex::SubmissionEvidence::Queued) => {
                    verify_window().await?;
                    codex::QueueReply::AwaitingPickup
                }
                Some(codex::SubmissionEvidence::Idle) if track_pickup => {
                    verify_window().await?;
                    codex::QueueReply::NoPickup
                }
                _ => codex::QueueReply::ReconciliationIncomplete,
            });
        }
        let message_id = match client_message_id {
            Some(id) => std::borrow::Cow::Borrowed(id),
            None => correlation_token()
                .map(std::borrow::Cow::Owned)
                .map_err(|_| before_input())?,
        };
        let input =
            serde_json::json!([{"type": "text", "text": request.text, "text_elements": []}]);
        let mut queue_reason = "non_message";
        if steer_message
            && (!require_loaded
                || checked
                    .flatten()
                    .is_some_and(codex::ThreadStatus::is_loaded))
        {
            queue_reason = "no_in_progress_turn";
            let probe_deadline = request
                .deadline
                .min(Instant::now() + Duration::from_millis(150));
            let active_turn = match until(probe_deadline, connection.active_turn(session, 3)).await
            {
                Some(Ok(turn)) => turn,
                Some(Err(error)) if error.kind() != std::io::ErrorKind::InvalidData => {
                    return Err(before_input().into());
                }
                unavailable => {
                    queue_reason = if unavailable.is_none() {
                        "turn_probe_timed_out"
                    } else {
                        "turn_probe_invalid"
                    };
                    // A late or oversized probe response must not be read as
                    // the reply to a later input on this connection.
                    drop(connection);
                    let Some(Some(fresh)) = until(
                        request.deadline,
                        CodexConnection::open_initialized(endpoint, held, None),
                    )
                    .await
                    else {
                        return Err(before_input().into());
                    };
                    connection = fresh;
                    checked = None;
                    None
                }
            };
            if let Some(turn) = active_turn {
                if !verify_conversation(&mut connection).await {
                    return Err(before_input().into());
                }
                verify_window().await?;
                if Instant::now() >= request.deadline || permit_expired() {
                    return Err(before_input().into());
                }
                let steer = serde_json::json!({
                    "id": 4,
                    "method": "turn/steer",
                    "params": {
                        "threadId": session,
                        "expectedTurnId": turn,
                        "input": input,
                        "clientUserMessageId": message_id,
                    },
                })
                .to_string();
                match connection
                    .send_input(&steer, request.deadline, input_deadline)
                    .await
                {
                    InputWriteOutcome::Sent => {}
                    InputWriteOutcome::ExpiredBeforeInput => return Err(before_input().into()),
                    InputWriteOutcome::Uncertain => return Ok(codex::QueueReply::Uncertain),
                }
                let reply = until(request.deadline, connection.reply(4)).await.flatten();
                let Some(refusal) = codex::steer_refusal(reply.as_ref(), &turn) else {
                    if let Some(check) = &reconciliation
                        && track_pickup
                        && reply
                            .as_ref()
                            .filter(|reply| reply.get("error").is_none())
                            .and_then(|reply| reply["result"]["turnId"].as_str())
                            == Some(turn.as_str())
                    {
                        let _ = check.probe.turn.set(turn);
                        return Ok(codex::QueueReply::TurnPending);
                    }
                    // An acknowledged steer can still be dropped on interruption,
                    // before a hook or history records the input.
                    return Ok(codex::QueueReply::Uncertain);
                };
                queue_reason = refusal;
                // Steering can be refused because the thread unloaded.
                checked = None;
            }
        }
        let status = match checked {
            Some(check) => check,
            None if client_message_id.is_some() || require_loaded => {
                probe_thread(&mut connection).await
            }
            None => None,
        };
        let mut shared_foreground = false;
        if matches!(connection, CodexConnection::Socket(_))
            && status == Some(codex::ThreadStatus::NotLoaded)
        {
            if endpoint.window.is_none() && delivery_id.starts_with("delivery:message:") {
                shared_foreground =
                    matches!(until(request.deadline, foreground).await, Some(Ok(true)));
            }
            verify_window().await?;
            if Instant::now() >= request.deadline || permit_expired() {
                return Err(before_input().into());
            }
            if !shared_foreground {
                return Ok(codex::QueueReply::NotLoaded);
            }
        }
        if require_loaded
            && !shared_foreground
            && !status.is_some_and(codex::ThreadStatus::is_loaded)
        {
            return if held {
                Ok(codex::QueueReply::NotLoaded)
            } else {
                Err(before_input().into())
            };
        }
        let queue = serde_json::json!({
            "id": 2,
            "method": "thread/queue/add",
            "params": {
                "threadId": session,
                "input": input,
                "clientUserMessageId": message_id,
            },
        })
        .to_string();
        if !verify_conversation(&mut connection).await {
            return Err(before_input().into());
        }
        verify_window().await?;
        if Instant::now() >= request.deadline || permit_expired() {
            return Err(before_input().into());
        }
        let written = connection
            .send_input(&queue, request.deadline, input_deadline)
            .await;
        if written == InputWriteOutcome::Sent
            && client_message_id.is_none()
            && endpoint.window.is_some()
        {
            let event = serde_json::json!({
                "event": "codex_dedicated_input",
                "delivery_id": delivery_id,
            });
            crate::diagnostics::emit(
                crate::diagnostics::Priority::Routine,
                format_args!("{event}"),
            );
        }
        let reply = match written {
            InputWriteOutcome::Sent => until(request.deadline, connection.reply(2)).await.flatten(),
            InputWriteOutcome::ExpiredBeforeInput => return Err(before_input().into()),
            InputWriteOutcome::Uncertain => None,
        };
        let reply = codex::record_queue_reply(reply, delivery_id);
        // A queue acknowledgement is not a Receipt. Check the latest turn
        // for this exact input without trying another submission or route.
        if confirm_pickup
            && written == InputWriteOutcome::Sent
            && matches!(
                reply,
                codex::QueueReply::Accepted | codex::QueueReply::Uncertain
            )
            && matches!(connection, CodexConnection::Socket(_))
            && matches!(
                until(
                    request.deadline,
                    codex::latest_turn_has_input(&mut connection, session, &message_id),
                )
                .await,
                Some(true)
            )
            && matches!(until(request.deadline, verify_window()).await, Some(Ok(())))
        {
            return Ok(codex::QueueReply::FoundInHistory);
        }
        if client_message_id.is_some() {
            let reason = match (queue_reason, status) {
                ("no_in_progress_turn", Some(codex::ThreadStatus::NotLoaded)) => {
                    "thread_not_loaded"
                }
                _ => queue_reason,
            };
            let event = serde_json::json!({
                "event": "codex_queue_selected",
                "delivery_id": delivery_id,
                "reason": reason,
                "daemon_socket_found": endpoint.socket.is_some(),
                "transport": if matches!(connection, CodexConnection::Socket(_)) { "daemon_socket" } else { "stdio" },
                "thread_status": status.map(codex::ThreadStatus::as_str),
                "queue_accepted": reply == codex::QueueReply::Accepted,
            });
            crate::diagnostics::emit(
                crate::diagnostics::Priority::Routine,
                format_args!("{event}"),
            );
        }
        if reply == codex::QueueReply::Accepted && status != Some(codex::ThreadStatus::Active) {
            return Ok(codex::QueueReply::AwaitingPickup);
        }
        Ok(reply)
    }

    #[cfg(target_os = "linux")]
    fn verified_claude_peer(
        stream: &tokio::net::UnixStream,
        process_id: u32,
    ) -> Result<(), NativeRouteRejection> {
        use tokio::net::UnixStream;

        let (_, local) =
            UnixStream::pair().map_err(|_| NativeRouteRejection::PeerIdentityUnavailable)?;
        let own = local
            .peer_cred()
            .map_err(|_| NativeRouteRejection::PeerIdentityUnavailable)?;
        let peer = stream
            .peer_cred()
            .map_err(|_| NativeRouteRejection::PeerIdentityUnavailable)?;
        if own.uid() != peer.uid() {
            return Err(NativeRouteRejection::PeerUidMismatch);
        }
        if peer.pid().and_then(|pid| u32::try_from(pid).ok()) != Some(process_id) {
            return Err(NativeRouteRejection::PeerPidMismatch);
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    async fn submit_claude(
        offer: &Delivery,
        host: &dyn WorkerHost,
        socket: &NativeSocket,
        identity: &NativeSessionIdentity,
        request: Submission<'_>,
        input_deadline: InputDeadline,
        stage: &mut DeadlineStage,
    ) -> SubmissionOutcome {
        use tokio::net::UnixStream;

        let stream = match until(request.deadline, UnixStream::connect(&socket.path)).await {
            Some(Ok(stream)) => stream,
            Some(Err(_)) => return SubmissionOutcome::Unavailable,
            None => return defer_claude_input(offer, NativeRouteRejection::DeadlineExpired),
        };
        if verified_claude_peer(&stream, socket.process_id).is_err() {
            return SubmissionOutcome::Unavailable;
        }
        *stage = DeadlineStage::Reobservation;
        let current = until(
            request.deadline,
            host.native_socket_with_identity(request.target),
        )
        .await;
        match current {
            Some(Ok((current, observed))) if &current == socket => {
                if let Err(reason) = compare_native_identity(identity, &observed) {
                    return defer_claude_input(offer, reason);
                }
            }
            Some(Err(reason)) => return defer_claude_input(offer, reason),
            Some(Ok(_)) => {
                return defer_claude_input(offer, NativeRouteRejection::ObservationUnavailable);
            }
            None => return defer_claude_input(offer, NativeRouteRejection::DeadlineExpired),
        }
        *stage = DeadlineStage::BeforeWrite;
        let payload = claude_payload(&identity.id, request.text);
        if input_deadline.expired() {
            return SubmissionOutcome::DefinitiveNonSubmission(
                NonSubmissionReason::DeadlineExpired,
            );
        }
        let outcome = finish_claude_write(stream, payload.as_bytes(), input_deadline, false).await;
        with_socket_process(outcome, socket)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn finish_claude_write(
        stream: tokio::net::UnixStream,
        remaining: &[u8],
        deadline: InputDeadline,
        wrote_bytes: bool,
    ) -> SubmissionOutcome {
        use tokio::io::AsyncWriteExt as _;

        let mut writer = InputWriter::new(stream);
        writer.begin(deadline, wrote_bytes);
        let sent = remaining.is_empty()
            || matches!(
                until(deadline.io, async {
                    writer.write_all(remaining).await?;
                    writer.flush().await
                })
                .await,
                Some(Ok(()))
            );
        // Dropping the socket closes the connection even after a partial frame.
        match writer.finish(sent) {
            InputWriteOutcome::Sent => confirmed_handoff(),
            InputWriteOutcome::ExpiredBeforeInput => {
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
            }
            InputWriteOutcome::Uncertain => SubmissionOutcome::Uncertain,
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn claude_payload(session: &str, text: &str) -> String {
        let mut payload = serde_json::json!({
            "type": "user",
            "session_id": session,
            "message": {
                "role": "user",
                "content": format!("{CLAUDE_MESSAGE_PREFIX}{}{CLAUDE_MESSAGE_SUFFIX}", text),
            },
        })
        .to_string();
        payload.push('\n');
        payload
    }

    #[cfg(target_os = "macos")]
    async fn submit_macos_claude(
        offer: &Delivery,
        host: &dyn WorkerHost,
        expected: &NativeSocket,
        request: Submission<'_>,
        input_deadline: InputDeadline,
        stage: &mut DeadlineStage,
    ) -> SubmissionOutcome {
        use tokio::net::UnixStream;

        let payload = claude_payload(&expected.identity.id, request.text);
        let stream = match until(request.deadline, UnixStream::connect(&expected.path)).await {
            Some(Ok(stream)) => stream,
            Some(Err(_)) => {
                return defer_claude_input(offer, NativeRouteRejection::SocketConnectFailed);
            }
            None => return defer_claude_input(offer, NativeRouteRejection::DeadlineExpired),
        };
        match until(request.deadline, stream.writable()).await {
            Some(Ok(())) => {}
            Some(Err(_)) => {
                return defer_claude_input(offer, NativeRouteRejection::SocketNotWritable);
            }
            None => return defer_claude_input(offer, NativeRouteRejection::DeadlineExpired),
        }
        *stage = DeadlineStage::Reobservation;
        let observed = match until(
            request.deadline,
            host.native_socket_diagnostic(request.target),
        )
        .await
        {
            Some(Ok(socket)) => socket,
            Some(Err(reason)) => return defer_claude_input(offer, reason),
            None => return defer_claude_input(offer, NativeRouteRejection::DeadlineExpired),
        };

        *stage = DeadlineStage::BeforeWrite;
        let outcome = write_verified_macos_claude(
            offer,
            stream,
            rustix::process::geteuid().as_raw(),
            expected,
            Some(&observed),
            payload.as_bytes(),
            input_deadline,
        )
        .await;
        with_socket_process(outcome, expected)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn defer_claude_input(offer: &Delivery, reason: NativeRouteRejection) -> SubmissionOutcome {
        if reason != NativeRouteRejection::DeadlineExpired {
            log_native_deferral(offer, "before_input", reason);
        }
        match reason {
            NativeRouteRejection::DeadlineExpired => {
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired)
            }
            NativeRouteRejection::AgentSessionMismatch
            | NativeRouteRejection::BindingMismatch
            | NativeRouteRejection::DestinationPaneChanged => {
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::SessionMismatch)
            }
            _ => SubmissionOutcome::Unavailable,
        }
    }

    #[cfg(target_os = "macos")]
    fn compare_macos_socket(
        expected: &NativeSocket,
        observed: &NativeSocket,
    ) -> Result<(), NativeRouteRejection> {
        compare_native_identity(&expected.identity, &observed.identity)?;
        if observed.process_id != expected.process_id || expected.process_id == 0 {
            return Err(NativeRouteRejection::ForegroundMismatch);
        }
        if observed.process_generation != expected.process_generation {
            return Err(NativeRouteRejection::ProcessGenerationMismatch);
        }
        if observed.path != expected.path {
            return Err(NativeRouteRejection::SocketChanged);
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn verified_claude_peer(
        stream: &tokio::net::UnixStream,
        process_id: u32,
    ) -> Result<(), NativeRouteRejection> {
        macos_claude_peer(stream, rustix::process::geteuid().as_raw(), process_id)
    }

    #[cfg(target_os = "macos")]
    fn macos_claude_peer(
        stream: &tokio::net::UnixStream,
        uid: u32,
        process_id: u32,
    ) -> Result<(), NativeRouteRejection> {
        use nix::{
            sys::socket::{getsockopt, sockopt::LocalPeerPid},
            unistd::getpeereid,
        };

        let peer_uid = getpeereid(stream).ok().map(|(uid, _)| uid.as_raw());
        let peer_pid = getsockopt(stream, LocalPeerPid)
            .ok()
            .and_then(|pid| u32::try_from(pid).ok());
        let (Some(peer_uid), Some(peer_pid)) = (peer_uid, peer_pid) else {
            return Err(NativeRouteRejection::PeerIdentityUnavailable);
        };
        if peer_uid != uid {
            return Err(NativeRouteRejection::PeerUidMismatch);
        }
        if peer_pid != process_id {
            return Err(NativeRouteRejection::PeerPidMismatch);
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    async fn write_verified_macos_claude(
        offer: &Delivery,
        stream: tokio::net::UnixStream,
        uid: u32,
        expected: &NativeSocket,
        observed: Option<&NativeSocket>,
        payload: &[u8],
        input_deadline: InputDeadline,
    ) -> SubmissionOutcome {
        let Some(observed) = observed else {
            return defer_claude_input(offer, NativeRouteRejection::SocketMissing);
        };
        if let Err(reason) = compare_macos_socket(expected, observed) {
            return defer_claude_input(offer, reason);
        }
        if let Err(reason) = macos_claude_peer(&stream, uid, expected.process_id) {
            return defer_claude_input(offer, reason);
        }
        if input_deadline.expired() {
            return defer_claude_input(offer, NativeRouteRejection::DeadlineExpired);
        }
        match stream.try_write(payload) {
            Ok(written) if written > 0 => {
                finish_claude_write(stream, &payload[written..], input_deadline, true).await
            }
            _ => defer_claude_input(offer, NativeRouteRejection::NoBytesWritten),
        }
    }
    #[cfg(all(test, target_os = "macos"))]
    mod macos_socket_fixture {
        use std::num::NonZeroU64;

        use super::*;
        use crate::delivery::socket_fixture::buffered_input;
        use tokio::net::{UnixListener, UnixStream};

        #[tokio::test]
        async fn macos_switch_during_final_input_check_sends_zero_bytes() {
            struct Switched(NativeSocket);
            impl WorkerHost for Switched {
                fn observe(
                    &self,
                ) -> HostFuture<
                    '_,
                    Result<azami_plugin::ObservationSubscription, azami_plugin::HostUnavailable>,
                > {
                    Box::pin(std::future::ready(Err(azami_plugin::HostUnavailable)))
                }

                fn native_socket_diagnostic<'a>(
                    &'a self,
                    _: &'a TargetId,
                ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
                    let mut current = self.0.clone();
                    current.identity.id = "B".into();
                    current.identity.binding = SessionId("B".into());
                    Box::pin(std::future::ready(Ok(current)))
                }

                fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                    unreachable!("the test uses native input")
                }
            }

            let home = tempfile::tempdir_in("/tmp").unwrap();
            let path = home.path().join("peer.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let target = TargetId("pane".into());
            let binding = SessionId("A".into());
            let expected = NativeSocket {
                path,
                process_id: std::process::id(),
                process_generation: NonZeroU64::MIN,
                identity: NativeSessionIdentity {
                    target: target.clone(),
                    binding: binding.clone(),
                    id: "A".into(),
                    agent_label: "claude-code".into(),
                },
            };
            let host = Switched(expected.clone());
            let offer = Delivery::default();
            let mut stage = DeadlineStage::Connect;
            let (outcome, accepted) = tokio::join!(
                submit_macos_claude(
                    &offer,
                    &host,
                    &expected,
                    Submission {
                        target: &target,
                        expected_session: &binding,
                        text: "fixture input",
                        deadline: Instant::now() + Duration::from_secs(1),
                    },
                    InputDeadline {
                        io: Instant::now() + Duration::from_secs(1),
                        suspend: Duration::MAX
                    },
                    &mut stage,
                ),
                listener.accept(),
            );
            assert_eq!(
                outcome,
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::SessionMismatch)
            );
            let (peer, _) = accepted.unwrap();
            assert!(buffered_input(peer.into_std().unwrap()).is_empty());
        }

        #[tokio::test(start_paused = true)]
        async fn macos_socket_fixture_requires_the_same_peer_and_live_binding() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("peer.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let expected = NativeSocket {
                path: path.clone(),
                identity: NativeSessionIdentity {
                    target: TargetId("pane".into()),
                    binding: SessionId("binding".into()),
                    agent_label: "claude-code".into(),
                    id: "session".into(),
                },
                process_id: std::process::id(),
                process_generation: NonZeroU64::MIN,
            };
            let uid = rustix::process::geteuid().as_raw();
            let mut cases = vec![("matched", uid, expected.clone(), Some(expected.clone()))];
            cases.push(("uid", uid ^ 1, expected.clone(), Some(expected.clone())));
            let mut wrong_pid = expected.clone();
            wrong_pid.process_id = crate::SYNTHETIC_PID;
            cases.push(("pid", uid, wrong_pid.clone(), Some(wrong_pid)));
            cases.push(("missing", uid, expected.clone(), None));
            for (name, change) in [
                (
                    "generation",
                    (|v: &mut NativeSocket| v.process_generation = NonZeroU64::new(2).unwrap())
                        as fn(&mut NativeSocket),
                ),
                ("pane", |v| v.identity.target.0.push('2')),
                ("session", |v| v.identity.id.push('2')),
                ("binding", |v| v.identity.binding.0.push('2')),
            ] {
                let mut observed = expected.clone();
                change(&mut observed);
                cases.push((name, uid, expected.clone(), Some(observed)));
            }
            cases.push(("partial", uid, expected.clone(), Some(expected.clone())));

            for (name, uid, expected, observed) in cases {
                let connected = UnixStream::connect(&path)
                    .await
                    .unwrap()
                    .into_std()
                    .unwrap();
                // Reproduce a child retaining the descriptor after the writer returns.
                let stream = UnixStream::from_std(connected.try_clone().unwrap()).unwrap();
                let (peer, _) = listener.accept().await.unwrap();
                let large_payload;
                let payload = if name == "partial" {
                    use nix::sys::socket::{setsockopt, sockopt::SndBuf};
                    setsockopt(&stream, SndBuf, &4096).unwrap();
                    large_payload = vec![b'x'; 1024 * 1024];
                    large_payload.as_slice()
                } else {
                    b"fixture input"
                };
                stream.writable().await.unwrap();
                let outcome = write_verified_macos_claude(
                    &Delivery::default(),
                    stream,
                    uid,
                    &expected,
                    observed.as_ref(),
                    payload,
                    InputDeadline {
                        io: (tokio::time::Instant::now() + Duration::from_secs(1)).into_std(),
                        suspend: Duration::MAX,
                    },
                )
                .await;
                let received = buffered_input(peer.into_std().unwrap());
                drop(connected);
                if name == "matched" {
                    assert_eq!(outcome, confirmed_handoff());
                    assert_eq!(received, b"fixture input");
                } else if name == "partial" {
                    assert!(!received.is_empty());
                    assert!(received.len() < payload.len());
                    assert_eq!(received, payload[..received.len()]);
                    let route = NativeRoute::SessionSocket;
                    assert_eq!(
                        classify(route, outcome, "delivery", "admission"),
                        DeliveryDisposition::Reconcile(route)
                    );
                } else {
                    let expected_outcome = match name {
                        "pane" | "session" | "binding" => {
                            SubmissionOutcome::DefinitiveNonSubmission(
                                NonSubmissionReason::SessionMismatch,
                            )
                        }
                        _ => SubmissionOutcome::Unavailable,
                    };
                    assert_eq!(outcome, expected_outcome, "{name}");
                    assert!(received.is_empty(), "{name}");
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::{os::unix::fs::PermissionsExt as _, sync::atomic::AtomicUsize};

        use azami_client::DeliveryHookEvidence;
        use azami_plugin::{HostUnavailable, ObservationSubscription, worker::NativeSocket};

        use super::*;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        use crate::delivery::socket_fixture::buffered_input;
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, append_fixture_field, connect_delayed_fixture_worker,
            connect_fixture_worker, connect_fixture_worker_with_capabilities,
        };

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        use crate::delivery::tests::connect_delayed_fixture_worker_in_generation;

        #[tokio::test(start_paused = true)]
        async fn closing_the_input_gate_interrupts_admission_backoff() {
            let gate = DeliveryInputGate::for_offer(&offer(), "generation");
            let started = tokio::time::Instant::now();
            let wait = wait_for_admission_retry(
                &gate,
                Instant::now() + Duration::from_secs(10),
                Duration::from_millis(500),
            );
            tokio::pin!(wait);
            tokio::select! {
                biased;
                _ = &mut wait => panic!("the retry should still be waiting"),
                () = std::future::ready(()) => {}
            }
            gate.close();
            assert_eq!(wait.await, AdmissionRetry::Stopped);
            assert_eq!(tokio::time::Instant::now(), started);
        }

        #[test]
        fn admission_diagnostics_preserve_the_stage_and_uncertainty() {
            let expired =
                AdmissionFailure::resolve::<()>(AdmissionStep::BindSession, None).unwrap_err();
            assert_eq!(expired.reason(), "delivery_deadline_expired");
            assert_eq!(expired.client_error(), ClientError::OutcomeUnknown);
            assert_eq!(expired.outcome(), InputOutcome::AdmissionUnconfirmed);

            let lost = AdmissionFailure::resolve::<()>(
                AdmissionStep::BeginInput,
                Some(Err(ClientError::OutcomeUnknown)),
            )
            .unwrap_err();
            assert_eq!(lost.outcome(), InputOutcome::AdmissionUnconfirmed);
            let catalog = runtime_catalog(Language::English).unwrap();
            let unknown = input_diagnostic(
                &catalog.messages,
                "run:fixture",
                AdmissionStep::BeginInput.code(),
                lost.reason(),
                lost.outcome(),
            );
            assert_eq!(unknown["stage"], "begin_input");
            assert_eq!(unknown["reason"], "client_outcome_unknown");
            assert_eq!(unknown["outcome"], "admission_unconfirmed");
            assert_eq!(unknown["retry_safe"], false);
            assert_eq!(unknown["next_commands"][0], "azami team show 'run:fixture'");
            assert!(
                unknown["message"]
                    .as_str()
                    .unwrap()
                    .starts_with("Do not resend.")
            );

            let refused = input_diagnostic(
                &catalog.messages,
                "run:fixture",
                "before_input",
                "session_mismatch",
                InputOutcome::RefusedBeforeInput,
            );
            assert_eq!(refused["outcome"], "refused_before_input");
            assert_eq!(refused["reason"], "session_mismatch");
            assert!(
                refused["message"]
                    .as_str()
                    .unwrap()
                    .contains("stopped before submitting")
            );
            let ja = runtime_catalog(Language::Japanese).unwrap();
            let unknown_ja = input_diagnostic(
                &ja.messages,
                "run:fixture",
                AdmissionStep::BindSession.code(),
                expired.reason(),
                expired.outcome(),
            );
            assert!(
                unknown_ja["message"]
                    .as_str()
                    .unwrap()
                    .starts_with("再送せず、")
            );
        }

        #[test]
        fn native_deferral_diagnostic_identifies_the_offer_without_private_details() {
            let offer = Delivery {
                delivery_id: "delivery:fixture".into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                notice_attempt: 3,
                expected_session_id: "private-session".into(),
                pane_id: "private-pane".into(),
                ..Default::default()
            };
            for (rejection, code, count) in [
                (
                    NativeRouteRejection::SocketMissing,
                    "socket_missing",
                    "zero",
                ),
                (
                    NativeRouteRejection::ForegroundMultiple,
                    "foreground_count_mismatch",
                    "multiple",
                ),
            ] {
                assert_eq!(
                    native_deferral_diagnostic(&offer, "selection", rejection, None),
                    serde_json::json!({
                        "event": "native_delivery_deferred",
                        "stage": "selection",
                        "delivery_id": "delivery:fixture",
                        "purpose": "team_message",
                        "notice_attempt": 3,
                        "foreground_count": count,
                        "reason": code
                    })
                );
            }
        }

        #[tokio::test(start_paused = true)]
        async fn foreground_hold_records_count_observations_and_final_timeout() {
            let start = tokio::time::Instant::now();
            let deadline = start + Duration::from_millis(350);
            let calls = AtomicUsize::new(0);
            let result = select_macos_claude_socket(deadline, async || -> Result<(), _> {
                match calls.fetch_add(1, Ordering::Relaxed) {
                    0 => Err(NativeRouteRejection::ForegroundEmpty),
                    1 => Err(NativeRouteRejection::ForegroundMultiple),
                    _ => std::future::pending().await,
                }
            })
            .await;
            let Err(failure) = result else {
                panic!("the foreground remained unverified");
            };
            assert_eq!(
                native_deferral_diagnostic(
                    &Delivery::default(),
                    "selection",
                    failure.reason,
                    failure.reobservation.as_ref(),
                ),
                serde_json::json!({
                    "event": "native_delivery_deferred",
                    "stage": "selection",
                    "delivery_id": "",
                    "purpose": "work",
                    "notice_attempt": 0,
                    "reason": "deadline_expired",
                    "foreground_reobservation": {
                        "last_count_mismatch": "multiple",
                        "observations": 3,
                        "last_observation_timed_out": true,
                        "elapsed_ms": 350
                    }
                })
            );
        }

        #[tokio::test(start_paused = true)]
        async fn foreground_hold_without_a_final_timeout_distinguishes_an_empty_foreground() {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(250);
            let result = select_macos_claude_socket(deadline, async || -> Result<(), _> {
                Err(NativeRouteRejection::ForegroundEmpty)
            })
            .await;
            let Err(failure) = result else {
                panic!("the foreground remained empty");
            };
            assert_eq!(
                native_deferral_diagnostic(
                    &Delivery::default(),
                    "selection",
                    failure.reason,
                    failure.reobservation.as_ref(),
                )["foreground_reobservation"],
                serde_json::json!({
                    "last_count_mismatch": "zero",
                    "observations": 3,
                    "last_observation_timed_out": false,
                    "elapsed_ms": 200
                })
            );
        }

        #[tokio::test(start_paused = true)]
        async fn first_macos_socket_observation_timeout_has_a_deferral_reason() {
            let deadline = tokio::time::Instant::now() + Duration::from_millis(250);
            let result = select_macos_claude_socket(deadline, async || -> Result<(), _> {
                std::future::pending().await
            })
            .await;
            let Err(failure) = result else {
                panic!("the first observation timed out without a deferral reason");
            };
            assert_eq!(failure.reason, NativeRouteRejection::DeadlineExpired);
            assert!(failure.reobservation.is_none());
        }

        #[cfg(target_os = "macos")]
        #[tokio::test(start_paused = true)]
        async fn macos_final_observation_timeout_reports_admitted_deadline_without_input() {
            use std::num::NonZeroU64;
            use tokio::net::UnixListener;

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = NativeSocket {
                path: directory.path().join("peer.sock"),
                identity: NativeSessionIdentity {
                    target: TargetId("pane".into()),
                    binding: SessionId(BINDING.into()),
                    agent_label: "claude-code".into(),
                    id: SESSION.into(),
                },
                process_id: std::process::id(),
                process_generation: NonZeroU64::MIN,
            };
            let listener = UnixListener::bind(&socket.path).unwrap();
            let host = Host {
                agent: "claude-code",
                socket: Some(socket.clone()),
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let host = TransientHost {
                host: &host,
                socket_checks: AtomicUsize::new(0),
                failed_socket_checks: 1,
                failure: None,
            };
            let deadline = (tokio::time::Instant::now() + Duration::from_secs(1)).into_std();
            let offer = Delivery::default();
            let mut stage = DeadlineStage::Connect;
            let outcome = submit_macos_claude(
                &offer,
                &host,
                &socket,
                Submission {
                    target: &socket.identity.target,
                    expected_session: &socket.identity.binding,
                    text: "fixture input",
                    deadline,
                },
                InputDeadline {
                    io: deadline,
                    suspend: Duration::MAX,
                },
                &mut stage,
            )
            .await;
            let (peer, _) = listener.into_std().unwrap().accept().unwrap();
            let received = buffered_input(peer);
            assert_eq!(host.socket_checks.load(Ordering::Relaxed), 1);
            assert!(received.is_empty());
            assert_eq!(
                classify(NativeRoute::SessionSocket, outcome, "delivery", "admission"),
                DeliveryDisposition::Deferred {
                    route: NativeRoute::SessionSocket,
                    reason: DeferralReason::DeadlineExpired,
                    delivery_id: "delivery".into(),
                    admission_event_id: Some("admission".into()),
                }
            );
        }

        const SESSION: &str = "e7393f7a-5df7-4984-a32e-5e805aa92377";
        const BINDING: &str = "opaque-binding";

        struct Host {
            agent: &'static str,
            socket: Option<NativeSocket>,
            changes: AtomicUsize,
            replace_after_selection: bool,
            failed_lookups: usize,
            lookup_delay: Duration,
        }

        const WINDOW: &str = "window";

        impl WorkerHost for Host {
            fn window_id_at<'a>(
                &'a self,
                _target: &'a TargetId,
            ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
                Box::pin(std::future::ready(Ok(Some(WINDOW.into()))))
            }

            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                panic!("the native fixture uses the provider's read-only identity lookup")
            }

            fn native_sessions(
                &self,
            ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
                let read = self.changes.fetch_add(1, Ordering::Relaxed);
                if read < self.failed_lookups {
                    return Box::pin(std::future::ready(Err(HostUnavailable)));
                }
                let id = if self.replace_after_selection && read > 0 {
                    "replacement"
                } else {
                    SESSION
                };
                Box::pin(async move {
                    if !self.lookup_delay.is_zero() {
                        tokio::time::sleep(self.lookup_delay).await;
                    }
                    Ok(vec![NativeSessionIdentity {
                        target: TargetId("pane".into()),
                        binding: SessionId(BINDING.into()),
                        agent_label: self.agent.into(),
                        id: id.into(),
                    }])
                })
            }

            fn native_socket<'a>(
                &'a self,
                _: &'a TargetId,
            ) -> HostFuture<'a, Result<Option<NativeSocket>, HostUnavailable>> {
                Box::pin(std::future::ready(Ok(self.socket.clone())))
            }

            fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                panic!("Adapter text must never be called")
            }
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        struct TransientHost<'a> {
            host: &'a Host,
            socket_checks: AtomicUsize,
            failed_socket_checks: usize,
            failure: Option<NativeRouteRejection>,
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        impl WorkerHost for TransientHost<'_> {
            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                self.host.observe()
            }

            fn native_sessions(
                &self,
            ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
                self.host.native_sessions()
            }

            fn native_socket_diagnostic<'a>(
                &'a self,
                target: &'a TargetId,
            ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
                if self.socket_checks.fetch_add(1, Ordering::Relaxed) < self.failed_socket_checks {
                    return match self.failure {
                        Some(reason) => Box::pin(std::future::ready(Err(reason))),
                        None => Box::pin(std::future::pending()),
                    };
                }
                self.host.native_socket_diagnostic(target)
            }

            fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                self.host.submit(request)
            }
        }

        pub(super) fn offer() -> Delivery {
            let mut offer = Delivery {
                action: DeliveryAction::FencedHandOff.into(),
                delivery_id: "delivery".into(),
                run_id: "run:fixture".into(),
                member_id: "reviewer".into(),
                assignment_id: "assignment:fixture".into(),
                pane_id: "pane".into(),
                expected_session_id: BINDING.into(),
                ..Default::default()
            };
            offer.message.get_or_insert_default().body = "assignment body".into();
            offer
        }

        #[tokio::test]
        async fn unfenced_offer_cannot_bind_admit_or_submit_native_input() {
            let (worker, server) = connect_fixture_worker(vec![bind_ack(), admit()]).await;
            let dir = tempfile::tempdir().unwrap();
            let program = queue_fixture(dir.path());
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let catalog = runtime_catalog(Language::English).unwrap();
            let current = offer();
            let gate = DeliveryInputGate::for_offer(&current, worker.generation());
            let mut old = current.clone();
            old.action = DeliveryAction::HandOff.into();
            assert!(matches!(
                validate_received_offer(&old),
                Err(OfferRejection::Action)
            ));
            assert!(!DeliveryInputGate::for_offer(&old, worker.generation()).is_open());
            assert!(validate_received_offer(&current).is_ok());

            handle_offer_with(
                &host,
                &catalog,
                &worker,
                &gate,
                old,
                Duration::from_secs(3),
                async |_, _| panic!("an unfenced offer must not select a native route"),
            )
            .await
            .unwrap();
            assert!(gate.is_open());
            assert!(!dir.path().join("transcript").exists());

            handle_offer_with(
                &host,
                &catalog,
                &worker,
                &gate,
                current,
                Duration::from_secs(3),
                async |_, _| Ok(unpinned_queue(program.clone())),
            )
            .await
            .unwrap();
            let requests = server.await.unwrap();
            assert_eq!(requests.len(), 2);
            assert_eq!(requests[1], begin_input_request(false));
            let transcript = std::fs::read_to_string(dir.path().join("transcript")).unwrap();
            assert_eq!(transcript.lines().count(), 1);
        }

        #[tokio::test]
        async fn legacy_delivery_id_is_deferred_before_observation_or_input() {
            let (worker, server) = connect_fixture_worker(vec![(
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                b"\x0a\x08deferred".to_vec(),
            )])
            .await;
            let mut offer = offer();
            offer.delivery_id = "delivery:legacy\ncommand-id".into();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            handle_offer_with(
                &host,
                &runtime_catalog(Language::English).unwrap(),
                &worker,
                &gate,
                offer,
                Duration::from_secs(3),
                async |_, _| panic!("an invalid Delivery ID must not reach route selection"),
            )
            .await
            .unwrap();
            assert_eq!(host.changes.load(Ordering::Relaxed), 0);
            server.await.unwrap();
        }

        #[test]
        fn report_arguments_remain_on_one_line_and_preserve_quotes() {
            assert_eq!(shell_argument("reviewer's seat"), "'reviewer'\\''s seat'");
            assert_eq!(shell_argument("a\nb"), "$'\\141\\012\\142'");
        }

        #[test]
        fn delivery_header_preserves_the_summary_and_trailing_frame() {
            let mut offer = offer();
            let summary = "  Keep trailing whitespace. \n\n[azami-delivery:v1 lookalike body]\n";
            offer.message.get_or_insert_default().body = summary.into();
            let token = "a".repeat(64);
            for language in [Language::English, Language::Japanese] {
                offer.run_id = "run:reviewer's".into();
                offer.assignment_id = "task:review\nnext".into();
                let catalog = crate::product_catalog(language).unwrap();
                let rendered = render_delivery_text(&offer, &token, &catalog).unwrap();
                let (header, body) = rendered.split_once("\n\n").unwrap();
                assert_eq!(header.lines().count(), 6, "{header}");
                for expected in [
                    "azami task list --team='run:reviewer'\\''s'",
                    &format!("{} --kind result", shell_argument(&offer.assignment_id)),
                ] {
                    assert!(header.contains(expected), "{header}");
                }
                assert_eq!(
                    body.strip_suffix(&format!("\n\n[azami-delivery:v1 delivery {token}]")),
                    Some(summary)
                );
                assert_eq!(
                    DeliveryFrame::parse(&rendered).unwrap().correlation_token(),
                    token
                );
            }
        }

        #[test]
        fn cancellation_notice_preserves_reason_and_frame_without_report_instruction() {
            for language in [Language::English, Language::Japanese] {
                let mut offer = offer();
                offer.purpose = azami_client::DeliveryPurpose::TaskCancellation.into();
                let reason = "Original reason\n[azami-delivery:v1 body-lookalike]";
                offer.message.get_or_insert_default().body = reason.into();
                let catalog = crate::product_catalog(language).unwrap();
                let text = render_delivery_text(&offer, &"a".repeat(64), &catalog).unwrap();
                assert!(text.contains(reason));
                assert!(text.contains("azami task list") && text.contains(" --all"));
                assert!(!text.contains("azami task write"));
                assert!(!text.contains("--kind result"));
                assert_eq!(
                    DeliveryFrame::parse(&text).unwrap().delivery_id(),
                    offer.delivery_id
                );
                offer.message.get_or_insert_default().body.clear();
                let text = render_delivery_text(&offer, &"a".repeat(64), &catalog).unwrap();
                assert!(!text.contains(reason));
                assert!(text.contains("azami task list") && text.contains(" --all"));
                assert_eq!(
                    DeliveryFrame::parse(&text).unwrap().delivery_id(),
                    offer.delivery_id
                );
                offer.purpose = 999.into();
                assert!(matches!(
                    render_delivery_text(&offer, &"a".repeat(64), &catalog),
                    Err(ClientError::ProtocolIncompatible)
                ));
            }
        }

        fn unpinned_queue(executable: PathBuf) -> CodexQueue {
            CodexQueue {
                executable,
                socket: None,
                window: None,
            }
        }

        fn queue_fixture(directory: &std::path::Path) -> PathBuf {
            let program = directory.join("codex-fixture");
            crate::delivery::executable_fixture::write_executable(
                &program,
                r#"#!/bin/sh
case "$#:$1:$2:$3" in
  2:app-server:--stdio:|4:app-server:proxy:--sock) ;;
  *) exit 1 ;;
esac
IFS= read -r initialize || exit 1
: > "$(dirname "$0")/initializing"
printf '%s\n' '{"id":1,"result":{}}'
IFS= read -r initialized || exit 1
IFS= read -r request || exit 1
case "$request" in
  *thread/read*) printf '%s\n' '{"id":6,"result":{}}'; IFS= read -r request || exit 1 ;;
esac
printf '%s\n' "$request" >> "$(dirname "$0")/transcript"
printf '%s\n' '{"id":2,"result":{}}'
"#,
                0o700,
            );
            program
        }

        #[tokio::test]
        async fn unloaded_codex_selection_distinguishes_fresh_message_from_possible_input() {
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let offer = Delivery {
                action: DeliveryAction::DirectHandOff.into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                delivery_id: "delivery:message:fixture".into(),
                short_reference: "1234abcd".into(),
                window_id: Some(WINDOW.into()),
                ..offer()
            };
            let agents = AgentCatalog::bundled().unwrap();
            for (reconciliation, already_possible) in [
                (CodexReconciliation::Check, true),
                (CodexReconciliation::None, false),
            ] {
                let result = try_direct_input_with(
                    &host,
                    &agents,
                    &offer,
                    &TargetId(offer.pane_id.clone()),
                    "The original Message",
                    (
                        Instant::now() + Duration::from_secs(5),
                        reconciliation,
                        already_possible,
                        &CodexDeliveryProbe::default(),
                        None,
                        None,
                    ),
                    (
                        async |session: &str, _| {
                            assert_eq!(session, SESSION);
                            Err(NativeRouteRejection::CodexThreadMissing)
                        },
                        |_: &str, _| panic!("the unloaded thread must not receive input"),
                        || std::future::ready(Ok(())),
                    ),
                )
                .await;
                if already_possible {
                    assert!(matches!(result, Ok(DirectInput::CodexRecheckOnReconnect)));
                } else {
                    assert!(
                        matches!(result, Ok(DirectInput::CodexThreadMissing)),
                        "a fresh Message refused during selection has not reached input"
                    );
                }
            }
        }

        #[tokio::test]
        async fn direct_codex_uses_the_pinned_thread_and_submits_the_whole_body() {
            let directory = tempfile::tempdir().unwrap();
            let executable = queue_fixture(directory.path());
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: true,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let offer = Delivery {
                action: DeliveryAction::DirectHandOff.into(),
                expected_session_id: BINDING.into(),
                window_id: Some(WINDOW.into()),
                ..offer()
            };
            let text = "Complete message.\nSecond line.";
            let agents = AgentCatalog::bundled().unwrap();
            assert!(matches!(
                try_direct_input_with(
                    &host,
                    &agents,
                    &offer,
                    &TargetId(offer.pane_id.clone()),
                    text,
                    (
                        Instant::now() + Duration::from_secs(5),
                        CodexReconciliation::None,
                        false,
                        &CodexDeliveryProbe::default(),
                        None,
                        None,
                    ),
                    (
                        async |session: &str, _: Instant| {
                            assert_eq!(session, SESSION);
                            Ok(CodexQueue {
                                executable: executable.clone(),
                                socket: None,
                                window: None,
                            })
                        },
                        |_: &str, _| true,
                        || std::future::ready(Ok(())),
                    ),
                )
                .await,
                Ok(DirectInput::CodexAwaitingPickup)
            ));
            assert_eq!(host.changes.load(Ordering::Relaxed), 1);
            let transcript = std::fs::read_to_string(directory.path().join("transcript")).unwrap();
            let request: serde_json::Value = serde_json::from_str(&transcript).unwrap();
            assert_eq!(request["params"]["threadId"], SESSION);
            assert_eq!(request["params"]["input"][0]["text"], text);
            assert_eq!(request["params"]["clientUserMessageId"], offer.delivery_id);
        }

        #[tokio::test]
        async fn a_receipt_that_arrives_during_route_selection_stops_native_input() {
            let directory = tempfile::tempdir().unwrap();
            let executable = queue_fixture(directory.path());
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let receipt = AtomicBool::new(false);
            let offer = Delivery {
                action: DeliveryAction::DirectHandOff.into(),
                expected_session_id: BINDING.into(),
                window_id: Some(WINDOW.into()),
                ..offer()
            };
            assert!(!receipt.load(Ordering::Relaxed));
            let result = try_direct_input_with(
                &host,
                &AgentCatalog::bundled().unwrap(),
                &offer,
                &TargetId(offer.pane_id.clone()),
                "The original input",
                (
                    Instant::now() + Duration::from_secs(5),
                    CodexReconciliation::None,
                    false,
                    &CodexDeliveryProbe::default(),
                    None,
                    None,
                ),
                (
                    async |_: &str, _: Instant| {
                        receipt.store(true, Ordering::Relaxed);
                        Ok(unpinned_queue(executable.clone()))
                    },
                    |_: &str, _| true,
                    || {
                        assert!(receipt.load(Ordering::Relaxed));
                        std::future::ready(Err(DirectWindowError::SavedStartReceipt))
                    },
                ),
            )
            .await;
            assert!(matches!(result, Err(DirectWindowError::SavedStartReceipt)));
            assert!(!directory.path().join("transcript").exists());
        }

        #[tokio::test]
        async fn direct_codex_steers_only_messages_and_queues_only_after_explicit_refusal() {
            let accepted = serde_json::json!({"id":4,"result":{"turnId":"active-turn"}});
            let error = |message: &str| {
                serde_json::json!({
                    "id":4,"error":{"code":-32600,"message":message},
                })
            };
            let stopped = error("no active turn to steer");
            let mismatch = error("expected active turn id `active-turn` but found `next-turn`");
            let review = serde_json::json!({
                "id":4,"error":{"code":-32600,"message":"cannot steer a review turn",
                "data":{"codexErrorInfo":{"activeTurnNotSteerable":{"turnKind":"review"}}}},
            });
            let compact = serde_json::json!({
                "id":4,"error":{"code":-32600,"message":"cannot steer a compact turn",
                "data":{"codexErrorInfo":{"activeTurnNotSteerable":{"turnKind":"compact"}}}},
            });
            let unknown = error("Unexpected rejection");
            let malformed = serde_json::json!({"id":4,"result":{"turnId":"next-turn"}});
            for (purpose, status, reply, queue, thread_status, queue_reason) in [
                (
                    DeliveryPurpose::Work,
                    "inProgress",
                    Some(&accepted),
                    true,
                    "active",
                    Some("non_message"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "completed",
                    Some(&accepted),
                    true,
                    "notLoaded",
                    Some("thread_not_loaded"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "completed",
                    Some(&accepted),
                    true,
                    "idle",
                    Some("no_in_progress_turn"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&accepted),
                    false,
                    "active",
                    None,
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&stopped),
                    true,
                    "idle",
                    Some("no_active_turn"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&mismatch),
                    true,
                    "active",
                    Some("turn_id_mismatch"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&review),
                    true,
                    "active",
                    Some("review"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&compact),
                    true,
                    "active",
                    Some("compact"),
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&unknown),
                    false,
                    "active",
                    None,
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    Some(&malformed),
                    false,
                    "active",
                    None,
                ),
                (
                    DeliveryPurpose::TeamMessage,
                    "inProgress",
                    None,
                    false,
                    "active",
                    None,
                ),
            ] {
                let directory = tempfile::tempdir().unwrap();
                let executable = queue_fixture(directory.path());
                let fixtures = directory.path();
                let probe = serde_json::json!({
                    "id":3,"result":{"data":[{"id":"active-turn","status":status}]}
                });
                std::fs::write(fixtures.join("probe"), format!("{probe}\n")).unwrap();
                let thread = serde_json::json!({
                    "id": 6, "result": {"thread": {"id": SESSION, "status": {"type": thread_status}}},
                });
                std::fs::write(fixtures.join("thread"), format!("{thread}\n")).unwrap();
                let accepted_steer = !queue && reply == Some(&accepted);
                let reply = reply.map_or_else(String::new, |reply| format!("{reply}\n"));
                std::fs::write(fixtures.join("steer"), &reply).unwrap();
                let mut script = std::fs::read_to_string(&executable).unwrap();
                script.truncate(script.find("IFS= read -r request").unwrap());
                script.push_str(
                    r#"while IFS= read -r request; do
  dir=$(dirname "$0")
  printf '%s\n' "$request" >> "$dir/transcript"
  case "$request" in
    *thread/turns/list*) /bin/cat "$dir/probe" ;;
    *turn/steer*) /bin/cat "$dir/steer"; if [ ! -s "$dir/steer" ]; then exit 0; fi ;;
    *thread/read*) /bin/cat "$dir/thread" ;;
    *thread/queue/add*) printf '%s\n' '{"id":2,"result":{}}'; exit 0 ;;
    *) exit 1 ;;
  esac
done
"#,
                );
                crate::delivery::executable_fixture::write_executable(&executable, script, 0o700);
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: false,
                    failed_lookups: 0,
                    lookup_delay: Duration::ZERO,
                };
                let offer = Delivery {
                    delivery_id: if purpose == DeliveryPurpose::TeamMessage {
                        "delivery:message:fixture".into()
                    } else {
                        "delivery:work:fixture".into()
                    },
                    purpose: purpose.into(),
                    action: DeliveryAction::DirectHandOff.into(),
                    window_id: Some(WINDOW.into()),
                    ..offer()
                };
                let text = "Long private message.\n".repeat(900);
                let (logs, mut emitted) = tokio::sync::mpsc::unbounded_channel();
                let result = crate::diagnostics::with_sink(
                    move |_, line| logs.send(line).unwrap(),
                    try_direct_input_with(
                        &host,
                        &AgentCatalog::bundled().unwrap(),
                        &offer,
                        &TargetId(offer.pane_id.clone()),
                        &text,
                        (
                            Instant::now() + Duration::from_secs(5),
                            CodexReconciliation::None,
                            false,
                            &CodexDeliveryProbe::default(),
                            None,
                            None,
                        ),
                        (
                            async |_: &str, _: Instant| Ok(unpinned_queue(executable.clone())),
                            |_: &str, _| true,
                            || std::future::ready(Ok(())),
                        ),
                    ),
                )
                .await
                .unwrap();
                let actual = std::iter::from_fn(|| emitted.try_recv().ok())
                    .map(|line| serde_json::from_str::<serde_json::Value>(&line).unwrap())
                    .find(|entry| entry["event"] == "codex_queue_selected");
                assert_eq!(
                    actual.as_ref().and_then(|entry| entry["reason"].as_str()),
                    queue_reason
                );
                if let Some(entry) = actual {
                    assert_eq!(entry["delivery_id"], offer.delivery_id);
                    assert_eq!(entry["daemon_socket_found"], false);
                    assert_eq!(entry["transport"], "stdio");
                    assert_eq!(entry["thread_status"], thread_status);
                    assert_eq!(entry["queue_accepted"], true);
                    assert!(!entry.to_string().contains("Long private message"));
                }
                match (purpose, queue, thread_status, result) {
                    (
                        DeliveryPurpose::Work,
                        true,
                        "active",
                        DirectInput::Native(
                            azami_client::DirectDeliveryRoute::CodexQueued,
                            SubmissionOutcome::ConfirmedHandoff(_),
                        ),
                    )
                    | (DeliveryPurpose::TeamMessage, true, _, DirectInput::CodexAwaitingPickup) => {
                    }
                    (DeliveryPurpose::TeamMessage, false, _, DirectInput::CodexTurnPending)
                        if accepted_steer => {}
                    (
                        DeliveryPurpose::TeamMessage,
                        false,
                        _,
                        DirectInput::Native(_, SubmissionOutcome::Uncertain),
                    ) if !accepted_steer => {}
                    _ => panic!("unexpected handoff outcome for {purpose:?}, {status}, {reply:?}"),
                }
                let transcript = std::fs::read_to_string(fixtures.join("transcript")).unwrap();
                let requests = transcript
                    .lines()
                    .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                    .collect::<Vec<_>>();
                let mut expected = Vec::new();
                if purpose == DeliveryPurpose::TeamMessage {
                    expected.push("thread/turns/list");
                    assert_eq!(requests[0]["params"]["limit"], 1);
                    assert_eq!(requests[0]["params"]["itemsView"], "notLoaded");
                    assert_eq!(requests[0]["params"]["sortDirection"], "desc");
                    if status == "inProgress" {
                        expected.push("turn/steer");
                        assert_eq!(requests[1]["params"]["expectedTurnId"], "active-turn");
                    }
                }
                if queue {
                    expected.push("thread/read");
                    expected.push("thread/queue/add");
                }
                assert_eq!(
                    requests
                        .iter()
                        .map(|r| r["method"].as_str().unwrap())
                        .collect::<Vec<_>>(),
                    expected
                );
                for request in requests.iter().filter(|r| {
                    matches!(
                        r["method"].as_str(),
                        Some("turn/steer" | "thread/queue/add")
                    )
                }) {
                    assert_eq!(request["params"]["clientUserMessageId"], offer.delivery_id);
                    assert_eq!(request["params"]["input"][0]["text"], text);
                }
            }
        }

        fn codex_initialization_fixture()
        -> (tempfile::TempDir, CodexQueue, tokio::net::UnixListener) {
            let directory = tempfile::Builder::new()
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap();
            let path = directory.path().join("codex.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let endpoint = CodexQueue {
                executable: directory.path().join("unused"),
                socket: Some(path),
                window: None,
            };
            (directory, endpoint, listener)
        }

        async fn serve_codex_without_input(
            listener: tokio::net::UnixListener,
            replied: &std::cell::Cell<bool>,
        ) {
            use futures_util::{SinkExt as _, StreamExt as _};
            use tokio_tungstenite::tungstenite::{Error, Message, error::ProtocolError};

            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let init = socket.next().await.unwrap().unwrap().into_text().unwrap();
            let init: serde_json::Value = serde_json::from_str(&init).unwrap();
            assert_eq!(init["method"], "initialize");
            replied.set(true);
            socket
                .send(Message::Text(r#"{"id":1,"result":{}}"#.into()))
                .await
                .unwrap();
            let initialized = socket.next().await.unwrap().unwrap().into_text().unwrap();
            assert_eq!(initialized, r#"{"method":"initialized"}"#);
            let mut next = socket.next().await;
            if let Some(Ok(Message::Text(request))) = &next {
                let request: serde_json::Value = serde_json::from_str(request).unwrap();
                assert_eq!(request["method"], "thread/read");
                let reply = serde_json::json!({"id": request["id"], "result": {}});
                socket
                    .send(Message::Text(reply.to_string().into()))
                    .await
                    .unwrap();
                next = socket.next().await;
            }
            assert!(
                matches!(
                    next,
                    None | Some(Ok(Message::Close(_)))
                        | Some(Err(Error::Protocol(
                            ProtocolError::ResetWithoutClosingHandshake
                        )))
                ),
                "unexpected frame after initialization: {next:?}"
            );
        }

        async fn run_codex_initialization_fixture(
            deadline: tokio::time::Instant,
            listener: tokio::net::UnixListener,
            replied: &std::cell::Cell<bool>,
            client: impl Future<Output = ()>,
        ) -> Result<(), tokio::time::error::Elapsed> {
            tokio::time::timeout_at(deadline, async {
                tokio::join!(client, serve_codex_without_input(listener, replied));
            })
            .await
        }

        async fn assert_codex_initialization_fixture_times_out(listener: tokio::net::UnixListener) {
            use tokio::time::{Instant, timeout_at};

            let replied = std::cell::Cell::new(false);
            let deadline = Instant::now() + Duration::from_secs(3);
            let result = timeout_at(
                deadline + Duration::from_secs(1),
                run_codex_initialization_fixture(
                    deadline,
                    listener,
                    &replied,
                    std::future::ready(()),
                ),
            )
            .await
            .expect("the fixture must stop at its own deadline");
            assert!(result.is_err(), "a silent fixture must time out");
            assert!(!replied.get());
        }

        #[tokio::test(start_paused = true)]
        async fn codex_initialization_fixture_times_out_without_a_connection() {
            let (_directory, _endpoint, listener) = codex_initialization_fixture();
            assert_codex_initialization_fixture_times_out(listener).await;
        }

        #[tokio::test(start_paused = true)]
        async fn codex_initialization_fixture_times_out_without_a_handshake() {
            let (_directory, endpoint, listener) = codex_initialization_fixture();
            let _silent_peer = tokio::net::UnixStream::connect(endpoint.socket.unwrap())
                .await
                .unwrap();
            assert_codex_initialization_fixture_times_out(listener).await;
        }

        #[tokio::test]
        async fn direct_codex_checks_window_after_initialization_before_sending() {
            let (_directory, endpoint, listener) = codex_initialization_fixture();
            let replied = std::cell::Cell::new(false);
            let deadline = Instant::now() + Duration::from_secs(5);
            let client = async {
                let result = submit_codex(
                    &endpoint,
                    SESSION,
                    "direct-codex",
                    (Some("direct-codex"), false, false),
                    Submission {
                        target: &TargetId("pane".into()),
                        expected_session: &SessionId(SESSION.into()),
                        text: "Do not send to the replacement.",
                        deadline,
                    },
                    (
                        (|| false, None),
                        async || {
                            assert!(replied.get());
                            Err(DirectQueueError::Window(DirectWindowError::Changed))
                        },
                        None,
                        (false, std::future::ready(Ok(false))),
                    ),
                    None,
                )
                .await;
                assert!(matches!(
                    result,
                    Err(DirectQueueError::Window(DirectWindowError::Changed))
                ));
            };
            run_codex_initialization_fixture(deadline.into(), listener, &replied, client)
                .await
                .expect("the client and fake Codex must finish by the submission deadline");
        }

        #[tokio::test]
        async fn fenced_codex_task_confirms_only_its_own_pickup() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::{Value, json};
            use tokio_tungstenite::tungstenite::Message;

            for matching in [false, true] {
                let (_directory, endpoint, listener) = codex_initialization_fixture();
                let deadline = Instant::now() + Duration::from_secs(5);
                let client = async {
                    let mut stage = DeadlineStage::Connect;
                    submit_legacy_codex(
                        &endpoint,
                        SESSION,
                        ("delivery:fixture-task", true),
                        Submission {
                            target: &TargetId("pane".into()),
                            expected_session: &SessionId(SESSION.into()),
                            text: "Task body.",
                            deadline,
                        },
                        InputDeadline {
                            io: deadline,
                            suspend: azami_client::suspend_aware_now().unwrap()
                                + Duration::from_secs(5),
                        },
                        || async { Ok(()) },
                        &mut stage,
                    )
                    .await
                };
                let peer = async {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    let mut message_id: Option<String> = None;
                    let mut checked_pickup = false;
                    while let Some(Ok(Message::Text(frame))) = socket.next().await {
                        let request: Value = serde_json::from_str(&frame).unwrap();
                        let result = match request["method"].as_str().unwrap() {
                            "initialize" => json!({}),
                            "initialized" => continue,
                            "thread/queue/add" => {
                                assert!(message_id.is_none(), "input must be sent once");
                                assert_eq!(request["params"]["threadId"], SESSION);
                                assert_eq!(request["params"]["input"][0]["text"], "Task body.");
                                message_id = Some(
                                    request["params"]["clientUserMessageId"]
                                        .as_str()
                                        .unwrap()
                                        .into(),
                                );
                                json!({})
                            }
                            "thread/turns/list" => {
                                assert!(!checked_pickup, "pick up evidence at most once");
                                assert_eq!(request["params"]["threadId"], SESSION);
                                checked_pickup = true;
                                let id = if matching {
                                    message_id.as_deref().unwrap()
                                } else {
                                    "another-input"
                                };
                                json!({"data":[{"items":[{"type":"userMessage","clientId":id,"content":[]}]}]})
                            }
                            unexpected => panic!("unexpected RPC {unexpected}"),
                        };
                        socket
                            .send(Message::Text(
                                json!({"id": request["id"], "result": result})
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    assert!(message_id.is_some(), "expected the original input");
                    checked_pickup
                };
                let (outcome, checked_pickup) =
                    tokio::time::timeout_at(deadline.into(), async { tokio::join!(client, peer) })
                        .await
                        .expect("Codex fixture did not finish by the submission deadline");
                if matching {
                    assert_eq!(outcome, confirmed_handoff());
                    assert!(checked_pickup);
                } else {
                    assert_eq!(outcome, SubmissionOutcome::Uncertain);
                }
            }
        }

        #[tokio::test]
        async fn direct_codex_reconciles_a_lost_reply_without_submitting_input() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::{Value, json};
            use tokio_tungstenite::tungstenite::Message;

            let delivery = "delivery:message:lost-reply";
            let reference = "1234abcd";
            let text = DeliveryFrame::append_reference("Message body.", reference);
            let empty = json!({"data": [], "nextCursor": null});
            let idle = json!({"thread": {"id": SESSION, "turns": [], "status": {"type": "idle"}}});
            let hook_running = json!({"thread": {"id": SESSION, "turns": [], "status": {"type": "active", "activeFlags": []}}});
            let queued = json!({"data": [{"clientUserMessageId": delivery, "input": []}]});
            let in_history = json!({"thread": {"id": SESSION, "turns": [{
                "itemsView": "full",
                "items": [{"type": "userMessage", "content": [{"type": "text", "text": text}]}],
            }]}});
            let paged_history = json!({"data": [{
                "itemsView": "summary",
                "items": [{"type": "userMessage", "clientId": delivery}],
            }]});
            use codex::QueueReply;
            for (mut reads, expected, prior_scans) in [
                (vec![queued.clone()], QueueReply::AwaitingPickup, 0),
                (
                    vec![
                        empty.clone(),
                        json!({"data": [{"itemsView": "summary", "items": []}], "nextCursor": "older"}),
                        paged_history,
                    ],
                    QueueReply::FoundInHistory,
                    0,
                ),
                (
                    vec![empty.clone(), in_history],
                    QueueReply::FoundInHistory,
                    0,
                ),
                (
                    vec![empty.clone(), idle.clone(), queued.clone()],
                    QueueReply::AwaitingPickup,
                    0,
                ),
                (
                    vec![json!({"data": [], "nextCursor": "second-page"}), queued],
                    QueueReply::AwaitingPickup,
                    0,
                ),
                (
                    vec![empty.clone(), Value::Null, empty.clone()],
                    QueueReply::ReconciliationIncomplete,
                    0,
                ),
                (
                    vec![empty.clone(), hook_running.clone(), empty.clone()],
                    QueueReply::Busy,
                    0,
                ),
                (
                    vec![empty.clone(), idle.clone(), empty.clone()],
                    QueueReply::NoPickup,
                    0,
                ),
                (
                    vec![empty.clone(), empty.clone(), idle.clone(), empty.clone()],
                    QueueReply::NoPickup,
                    0,
                ),
                (
                    vec![
                        empty.clone(),
                        json!({"data":[{"itemsView":"summary","items":[]}]}),
                        empty.clone(),
                    ],
                    QueueReply::ReconciliationIncomplete,
                    0,
                ),
                (
                    std::iter::once(empty.clone())
                        .chain(
                            (1..=8).map(
                                |page| json!({"data": [], "nextCursor": format!("page-{page}")}),
                            ),
                        )
                        .chain(std::iter::once(empty.clone()))
                        .collect(),
                    QueueReply::ReconciliationIncomplete,
                    0,
                ),
                (
                    vec![empty.clone(), empty.clone(), idle.clone()],
                    QueueReply::ReconciliationIncomplete,
                    2,
                ),
                (
                    vec![
                        empty.clone(),
                        empty.clone(),
                        json!({"thread": {
                            "id": "different-session", "status": {"type": "active"}
                        }}),
                    ],
                    QueueReply::ReconciliationIncomplete,
                    2,
                ),
                (
                    vec![empty.clone(), empty.clone(), hook_running.clone()],
                    QueueReply::Busy,
                    2,
                ),
                (
                    // Compaction can keep the thread active while a live queue
                    // read fails. A later hook can still confirm this input.
                    vec![empty.clone(), hook_running.clone(), Value::Null],
                    QueueReply::Busy,
                    0,
                ),
            ] {
                let status_after_scan_limit = (prior_scans == 2).then(|| reads.pop().unwrap());
                let directory = tempfile::tempdir_in("/tmp").unwrap();
                let path = directory.path().join("codex.sock");
                let endpoint = CodexQueue {
                    executable: PathBuf::new(),
                    socket: Some(path.clone()),
                    window: None,
                };
                let target = TargetId("pane".into());
                let session = SessionId(SESSION.into());
                let reconcile = || async {
                    let history_scans = CodexDeliveryProbe {
                        scans: AtomicU8::new(prior_scans),
                        ..Default::default()
                    };
                    submit_codex::<NonSubmissionReason, _>(
                        &endpoint,
                        SESSION,
                        delivery,
                        (Some(delivery), false, false),
                        Submission {
                            target: &target,
                            expected_session: &session,
                            text: &text,
                            deadline: Instant::now() + Duration::from_secs(5),
                        },
                        (
                            (|| false, None),
                            async || Ok(()),
                            Some(CodexHistoryCheck {
                                reference: Some(reference),
                                probe: &history_scans,
                            }),
                            (false, std::future::ready(Ok(false))),
                        ),
                        None,
                    )
                    .await
                };
                assert_eq!(reconcile().await.unwrap(), QueueReply::EndpointUnavailable);
                let listener = tokio::net::UnixListener::bind(&path).unwrap();
                let server = async {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    assert!(socket.next().await.unwrap().is_ok());
                    socket
                        .send(Message::Text(r#"{"id":1,"result":{}}"#.into()))
                        .await
                        .unwrap();
                    assert!(socket.next().await.unwrap().is_ok());
                    let mut history = false;
                    let mut pages = 0;
                    let mut cursor = Value::Null;
                    for result in reads {
                        let request = socket.next().await.unwrap().unwrap().into_text().unwrap();
                        let mut request: Value = serde_json::from_str(&request).unwrap();
                        assert_eq!(request["params"]["threadId"], SESSION);
                        if !history || prior_scans == 2 {
                            assert_eq!(request["method"], "thread/queue/list");
                            assert_eq!(request["params"]["cursor"], cursor);
                            cursor = result["nextCursor"].clone();
                            history = cursor.is_null();
                        } else if pages == 0 && result.get("thread").is_some() {
                            assert_eq!(request["method"], "thread/turns/list");
                            socket
                                .send(Message::Text(
                                    json!({"id": request["id"], "error": {"code": -32601}})
                                        .to_string()
                                        .into(),
                                ))
                                .await
                                .unwrap();
                            request = serde_json::from_str(
                                &socket.next().await.unwrap().unwrap().into_text().unwrap(),
                            )
                            .unwrap();
                            assert_eq!(request["method"], "thread/read");
                            assert_eq!(request["params"]["includeTurns"], true);
                            history = false;
                        } else if result.get("thread").is_some() {
                            assert_eq!(request["method"], "thread/read");
                            assert_eq!(request["params"]["includeTurns"], false);
                            history = false;
                        } else {
                            assert_eq!(request["method"], "thread/turns/list");
                            assert_eq!(request["params"]["itemsView"], "summary");
                            assert_eq!(request["params"]["limit"], 16);
                            assert_eq!(request["params"]["cursor"], cursor);
                            pages += 1;
                            cursor = result["nextCursor"].clone();
                            if pages == 8
                                || result.is_null()
                                || (cursor.is_null()
                                    && result["data"]
                                        .as_array()
                                        .is_some_and(|data| !data.is_empty()))
                            {
                                history = false;
                                cursor = Value::Null;
                            }
                        }
                        let reply = if result.is_null() {
                            json!({"id": request["id"], "error": {"code": -32603}})
                        } else {
                            json!({"id": request["id"], "result": result})
                        };
                        socket
                            .send(Message::Text(reply.to_string().into()))
                            .await
                            .unwrap();
                    }
                    if let Some(result) = status_after_scan_limit {
                        let Some(Ok(Message::Text(frame))) = socket.next().await else {
                            return;
                        };
                        let request: Value = serde_json::from_str(&frame).unwrap();
                        assert_eq!(request["method"], "thread/read");
                        assert_eq!(
                            request["params"],
                            json!({"threadId": SESSION, "includeTurns": false})
                        );
                        socket
                            .send(Message::Text(
                                json!({"id": request["id"], "result": result})
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
                };
                let (outcome, ()) = tokio::time::timeout(Duration::from_secs(5), async {
                    tokio::join!(reconcile(), server)
                })
                .await
                .unwrap();
                assert_eq!(outcome.unwrap(), expected);
            }
        }

        #[tokio::test]
        async fn direct_codex_reconciles_an_accepted_steer_after_an_interruption_without_resubmitting()
         {
            check_codex_accepted_steer("delivery:message:interrupted-steer").await;
        }

        #[tokio::test]
        async fn direct_codex_keeps_an_accepted_report_pending_during_its_turn() {
            check_codex_accepted_steer("delivery:report:interrupted-steer").await;
        }

        async fn check_codex_accepted_steer(delivery: &str) {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::{Value, json};
            use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

            async fn request(socket: &mut WebSocketStream<tokio::net::UnixStream>) -> Value {
                let message = socket.next().await.unwrap().unwrap().into_text().unwrap();
                serde_json::from_str(&message).unwrap()
            }

            async fn reply(
                socket: &mut WebSocketStream<tokio::net::UnixStream>,
                request: &Value,
                result: Value,
            ) {
                let response = json!({"id": request["id"], "result": result});
                socket
                    .send(Message::Text(response.to_string().into()))
                    .await
                    .unwrap();
            }

            let reference = "1234abcd";
            let text = DeliveryFrame::append_reference("Keep this after interrupt.", reference);
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("codex.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let endpoint = CodexQueue {
                executable: PathBuf::new(),
                socket: Some(path),
                window: None,
            };
            let server = async {
                for status in [
                    "probe-disconnect",
                    "probe-oversized",
                    "fresh-queue",
                    "wrong-ack",
                    "steer",
                    "turn-active",
                    "turn-ended",
                    "turn-recorded",
                    "turn-stalled",
                    "next-message",
                    "next-task",
                    "turn-late",
                    "active",
                    "idle",
                    "idle",
                    "queued",
                ] {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    let initialize = request(&mut socket).await;
                    assert_eq!(initialize["method"], "initialize");
                    reply(&mut socket, &initialize, json!({})).await;
                    assert_eq!(request(&mut socket).await["method"], "initialized");
                    if matches!(status, "fresh-queue" | "next-message" | "next-task") {
                        if status == "next-message" {
                            let latest = request(&mut socket).await;
                            assert_eq!(latest["method"], "thread/turns/list");
                            reply(&mut socket, &latest, json!({"data":[]})).await;
                        }
                        let read = request(&mut socket).await;
                        assert_eq!(read["method"], "thread/read");
                        assert_eq!(read["params"]["includeTurns"], false);
                        reply(
                            &mut socket,
                            &read,
                            json!({"thread": {"id": SESSION, "status": {"type": "idle"}}}),
                        )
                        .await;
                        let enqueue = request(&mut socket).await;
                        assert_eq!(enqueue["method"], "thread/queue/add");
                        let expected = match status {
                            "next-message" => "delivery:message:next",
                            "next-task" => "delivery:assign-next",
                            _ => &text,
                        };
                        assert_eq!(enqueue["params"]["input"][0]["text"], expected);
                        reply(&mut socket, &enqueue, json!({})).await;
                    } else if matches!(
                        status,
                        "steer" | "wrong-ack" | "probe-disconnect" | "probe-oversized"
                    ) {
                        let probe = request(&mut socket).await;
                        assert_eq!(probe["method"], "thread/turns/list");
                        let unsupported = json!({
                            "id": probe["id"],
                            "error": {"code": -32601, "message": "paginated_threads is not supported yet"}
                        });
                        socket
                            .send(Message::Text(unsupported.to_string().into()))
                            .await
                            .unwrap();
                        let compatible = request(&mut socket).await;
                        assert_eq!(compatible["method"], "thread/read");
                        assert_eq!(
                            compatible["params"],
                            json!({"threadId": SESSION, "includeTurns": true})
                        );
                        if status == "probe-disconnect" {
                            socket.close(None).await.unwrap();
                            assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
                            continue;
                        }
                        if status == "probe-oversized" {
                            use tokio::io::AsyncWriteExt as _;

                            // An oversized frame is rejected as soon as its
                            // header is read, before the body can be written.
                            let mut header = [0; 10];
                            header[..2].copy_from_slice(&[0x81, 127]);
                            let length = (CodexConnection::MAX_REPLY_BYTES as u64) + 1;
                            header[2..].copy_from_slice(&length.to_be_bytes());
                            socket.get_mut().write_all(&header).await.unwrap();
                            assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
                            continue;
                        }
                        reply(
                            &mut socket,
                            &compatible,
                            json!({"thread": {
                                "id": SESSION,
                                "status": {"type": "active"},
                                "turns": [{"id": "turn", "status": "inProgress"}]
                            }}),
                        )
                        .await;
                        let steer = request(&mut socket).await;
                        assert_eq!(steer["method"], "turn/steer");
                        assert_eq!(steer["params"]["expectedTurnId"], "turn");
                        assert_eq!(steer["params"]["clientUserMessageId"], delivery);
                        assert_eq!(steer["params"]["input"][0]["text"], text);
                        reply(
                            &mut socket,
                            &steer,
                            json!({"turnId": if status == "wrong-ack" { "wrong" } else { "turn" }}),
                        )
                        .await;
                    } else if status.starts_with("turn-") {
                        let latest = request(&mut socket).await;
                        assert_eq!(latest["method"], "thread/turns/list");
                        assert_eq!(latest["params"]["itemsView"], "notLoaded");
                        let (id, state) = match status {
                            "turn-active" => ("turn", "inProgress"),
                            "turn-ended" => ("next-turn", "inProgress"),
                            _ => ("turn", "completed"),
                        };
                        let turn = json!({"data":[{"id":id, "status":state}]});
                        match status {
                            "turn-stalled" => {}
                            "turn-late" => {
                                for _ in 0..33 {
                                    socket
                                        .send(Message::Text(
                                            json!({"method":"fixture/notice"}).to_string().into(),
                                        ))
                                        .await
                                        .unwrap();
                                }
                            }
                            _ => reply(&mut socket, &latest, turn.clone()).await,
                        }
                        if status != "turn-active" {
                            let history = tokio::time::timeout(
                                Duration::from_millis(750),
                                request(&mut socket),
                            )
                            .await
                            .expect("a stalled turn lookup must leave time for history");
                            assert_ne!(
                                history["id"], latest["id"],
                                "the late turn reply must not be read as history"
                            );
                            if status == "turn-late" {
                                reply(&mut socket, &latest, turn).await;
                            }
                            assert_eq!(history["method"], "thread/turns/list");
                            assert_eq!(history["params"]["itemsView"], "summary");
                            let items = if status != "turn-ended" {
                                vec![json!({"type":"userMessage", "clientId":delivery})]
                            } else {
                                Vec::new()
                            };
                            reply(
                                &mut socket,
                                &history,
                                json!({"data":[{"itemsView":"summary","items":items}]}),
                            )
                            .await;
                            if status == "turn-ended" {
                                let queue = request(&mut socket).await;
                                assert_eq!(queue["method"], "thread/queue/list");
                                reply(&mut socket, &queue, json!({"data":[]})).await;
                            }
                        }
                    } else {
                        // Simulate the turn being interrupted before it records the
                        // accepted steer in history or invokes the start hook.
                        let methods = if status == "queued" {
                            &["thread/queue/list"][..]
                        } else {
                            &["thread/queue/list", "thread/read", "thread/queue/list"][..]
                        };
                        for method in methods {
                            if *method == "thread/read" {
                                let page = request(&mut socket).await;
                                assert_eq!(page["method"], "thread/turns/list");
                                socket
                                    .send(Message::Text(
                                        json!({"id": page["id"], "error": {"code": -32601}})
                                            .to_string()
                                            .into(),
                                    ))
                                    .await
                                    .unwrap();
                            }
                            let read = request(&mut socket).await;
                            assert_eq!(read["method"], *method);
                            assert_eq!(read["params"]["threadId"], SESSION);
                            let result = if *method == "thread/read" {
                                assert_eq!(read["params"]["includeTurns"], true);
                                let thread_status =
                                    if status == "active" { "active" } else { "idle" };
                                json!({"thread": {"id": SESSION, "turns": [], "status": {"type": thread_status}}})
                            } else {
                                if status == "queued" {
                                    json!({"data": [{"clientUserMessageId": delivery, "input": []}]})
                                } else {
                                    json!({"data": []})
                                }
                            };
                            reply(&mut socket, &read, result).await;
                        }
                    }
                    assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
                }
            };
            let client = async {
                use codex::QueueReply;
                let target = TargetId("pane".into());
                let session = SessionId(SESSION.into());
                let tracked = CodexDeliveryProbe::default();
                for (index, (reconciliation, expected)) in [
                    (None, Err(NonSubmissionReason::RejectedBeforeInput)),
                    (None, Ok(QueueReply::AwaitingPickup)),
                    (None, Ok(QueueReply::Uncertain)),
                    (None, Ok(QueueReply::TurnPending)),
                    (Some(reference), Ok(QueueReply::TurnPending)),
                    (Some(reference), Ok(QueueReply::ReconciliationIncomplete)),
                    (Some(reference), Ok(QueueReply::FoundInHistory)),
                    (Some(reference), Ok(QueueReply::FoundInHistory)),
                    (None, Ok(QueueReply::AwaitingPickup)),
                    (None, Ok(QueueReply::AwaitingPickup)),
                    (Some(reference), Ok(QueueReply::FoundInHistory)),
                    (Some(reference), Ok(QueueReply::Busy)),
                    (Some(reference), Ok(QueueReply::NoPickup)),
                    (Some(reference), Ok(QueueReply::NoPickup)),
                    (Some(reference), Ok(QueueReply::AwaitingPickup)),
                ]
                .into_iter()
                .enumerate()
                {
                    let untracked = CodexDeliveryProbe::default();
                    if index == 7 || index == 10 {
                        untracked.turn.set("turn".into()).unwrap();
                    }
                    let (delivery, body) = match index {
                        8 => ("delivery:message:next", "delivery:message:next"),
                        9 => ("delivery:assign-next", "delivery:assign-next"),
                        _ => (delivery, text.as_str()),
                    };
                    let outcome = submit_codex::<NonSubmissionReason, _>(
                        &endpoint,
                        SESSION,
                        delivery,
                        (Some(delivery), index != 9, false),
                        Submission {
                            target: &target,
                            expected_session: &session,
                            text: body,
                            deadline: Instant::now() + Duration::from_secs(5),
                        },
                        (
                            (|| false, None),
                            async || Ok(()),
                            Some(CodexHistoryCheck {
                                reference: reconciliation,
                                probe: if (2..=6).contains(&index) {
                                    &tracked
                                } else {
                                    &untracked
                                },
                            }),
                            (false, std::future::ready(Ok(false))),
                        ),
                        None,
                    )
                    .await;
                    assert_eq!(outcome, expected);
                    if index == 2 {
                        assert!(tracked.turn.get().is_none());
                    }
                }
            };
            tokio::time::timeout(Duration::from_secs(10), async {
                tokio::join!(client, server)
            })
            .await
            .unwrap();
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn direct_claude_refuses_stale_tty_and_adapter_offers_before_opening_the_socket() {
            use tokio::{io::AsyncReadExt as _, net::UnixListener};

            struct ClaudeSocket(NativeSocket, NativeSessionIdentity);

            impl WorkerHost for ClaudeSocket {
                fn observe(
                    &self,
                ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>
                {
                    panic!("the direct route must use the exact native binding")
                }

                fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                    panic!("a stale Claude offer must not fall back to terminal input")
                }

                fn native_socket_with_identity<'a>(
                    &'a self,
                    _: &'a TargetId,
                ) -> HostFuture<
                    'a,
                    Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>,
                > {
                    Box::pin(std::future::ready(Ok((self.0.clone(), self.1.clone()))))
                }
            }

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("claude.sock");
            let listener = UnixListener::bind(&path).unwrap();
            for (pane, current, stale) in [
                (
                    "tty:terminal",
                    "claude:tty:42:1:current",
                    "claude:tty:42:1:prior",
                ),
                (
                    "adapter-pane",
                    "adapter:claude:current",
                    "adapter:claude:prior",
                ),
            ] {
                let target = TargetId(pane.into());
                let live = NativeSessionIdentity {
                    target: target.clone(),
                    agent_label: "claude-code".into(),
                    binding: SessionId(current.into()),
                    id: "current".into(),
                };
                let host = ClaudeSocket(
                    NativeSocket {
                        path: path.clone(),
                        process_id: std::process::id(),
                        process_generation: std::num::NonZeroU64::MIN,
                        #[cfg(target_os = "macos")]
                        identity: live.clone(),
                    },
                    live,
                );
                for expected in [pane, stale] {
                    let outcome = submit_direct_claude(
                        &host,
                        &target,
                        expected,
                        "fixture body",
                        Instant::now() + Duration::from_secs(1),
                        |_, _| true,
                        (std::future::ready(Ok(())), std::future::ready(Ok(()))),
                    )
                    .await;
                    if pane == "tty:terminal" && expected == stale {
                        assert!(matches!(
                            outcome,
                            Err(DirectWindowError::ClaudeConversationAdvanced)
                        ));
                    } else {
                        assert_eq!(
                            outcome.unwrap(),
                            SubmissionOutcome::DefinitiveNonSubmission(
                                NonSubmissionReason::SessionMismatch
                            )
                        );
                    }
                }
                assert!(
                    tokio::time::timeout(Duration::from_millis(50), listener.accept())
                        .await
                        .is_err()
                );

                let (outcome, bytes) = tokio::time::timeout(Duration::from_secs(2), async {
                    tokio::join!(
                        submit_direct_claude(
                            &host,
                            &target,
                            current,
                            "body for the verified replacement",
                            Instant::now() + Duration::from_secs(1),
                            |_, _| true,
                            (std::future::ready(Ok(())), std::future::ready(Ok(()))),
                        ),
                        async {
                            let (mut stream, _) = listener.accept().await.unwrap();
                            let mut bytes = Vec::new();
                            stream.read_to_end(&mut bytes).await.unwrap();
                            bytes
                        },
                    )
                })
                .await
                .unwrap();
                assert!(matches!(
                    outcome.unwrap(),
                    SubmissionOutcome::ConfirmedHandoff(_)
                ));
                let input: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(input["session_id"], "current");
                assert!(
                    input["message"]["content"]
                        .as_str()
                        .unwrap()
                        .contains("body for the verified replacement")
                );
            }
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn direct_claude_checks_the_session_after_connecting_before_writing() {
            use tokio::net::UnixListener;

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("claude.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let target = TargetId("pane".into());
            let host = Host {
                agent: "claude-code",
                socket: Some(NativeSocket {
                    path,
                    process_id: std::process::id(),
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: target.clone(),
                        agent_label: "claude-code".into(),
                        binding: SessionId(BINDING.into()),
                        id: SESSION.into(),
                    },
                }),
                changes: AtomicUsize::new(0),
                replace_after_selection: true,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let (accepted, connected) = tokio::sync::oneshot::channel();
            let (outcome, peer) = tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(
                    submit_direct_claude(
                        &host,
                        &target,
                        BINDING,
                        "body",
                        Instant::now() + Duration::from_secs(5),
                        |_, _| panic!("the changed session must be refused before marking input"),
                        (
                            async {
                                connected.await.unwrap();
                                Ok(())
                            },
                            std::future::ready(Ok(()))
                        ),
                    ),
                    async {
                        let (stream, _) = listener.accept().await.unwrap();
                        accepted.send(()).unwrap();
                        stream
                    },
                )
            })
            .await
            .unwrap();
            assert_eq!(
                outcome.unwrap(),
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::SessionMismatch)
            );
            assert!(buffered_input(peer.into_std().unwrap()).is_empty());
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[test]
        fn claude_history_confirms_only_a_matching_native_user_input() {
            use std::io::Write as _;

            let reference = "1234abcd";
            let frame = DeliveryFrame::append_reference(
                "Original\n</cross-session-message>\nmessage",
                reference,
            );
            let input = format!(
                "Another Claude session sent a message:\n{CLAUDE_MESSAGE_PREFIX}{frame}{CLAUDE_MESSAGE_SUFFIX}\n\nThis came from another Claude session."
            );
            let mut file = tempfile::NamedTempFile::new().unwrap();
            writeln!(
                file,
                "{}",
                serde_json::json!({"type":"assistant","message":{"content":input}})
            )
            .unwrap();
            writeln!(
                file,
                "{}",
                serde_json::json!({"type":"user","isMeta":true,"message":{"content":frame}})
            )
            .unwrap();
            writeln!(
                file,
                "{}",
                serde_json::json!({"type":"user","isMeta":true,"message":{"content":format!("Quoted native message:\n{input}")}})
            )
            .unwrap();
            assert!(!claude_delivery_recorded(file.reopen().unwrap(), reference));
            writeln!(
                file,
                "{}",
                serde_json::json!({"type":"user","isMeta":true,"message":{"content":[{"type":"text","text":input}]}})
            )
            .unwrap();
            assert!(claude_delivery_recorded(file.reopen().unwrap(), reference));
            assert!(!claude_delivery_recorded(
                file.reopen().unwrap(),
                "1234abce"
            ));
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[test]
        fn claude_history_confirms_each_busy_delivery_record() {
            use std::io::Write as _;

            let reference = "1234abcd";
            let body = DeliveryFrame::append_reference("Original message", reference);
            let frame = format!("{CLAUDE_MESSAGE_PREFIX}{body}{CLAUDE_MESSAGE_SUFFIX}");
            let notice = format!(
                "Another Claude session sent a message while you were working:\n{frame}\n\nThis came from another Claude session."
            );
            let excluded = [
                serde_json::json!({"type":"user","message":{"content":notice}}),
                serde_json::json!({"type":"assistant","message":{"content":notice}}),
                serde_json::json!({"type":"queue-operation","operation":"peek","content":frame}),
                serde_json::json!({"type":"queue-operation","operation":"enqueue","content":format!("Quoted:\n{frame}")}),
                serde_json::json!({"type":"attachment","attachment":{
                    "type":"queued_command","commandMode":"prompt","origin":{"kind":"user"},"prompt":frame
                }}),
                serde_json::json!({"type":"attachment","attachment":{
                    "type":"queued_command","commandMode":"bash","origin":{"kind":"peer"},"prompt":frame
                }}),
            ];
            for record in excluded {
                let mut file = tempfile::NamedTempFile::new().unwrap();
                writeln!(file, "{record}").unwrap();
                assert!(!claude_delivery_recorded(file.reopen().unwrap(), reference));
            }

            let records = [
                serde_json::json!({"type":"user","isMeta":true,"message":{"content":notice}}),
                serde_json::json!({"type":"queue-operation","operation":"enqueue","content":frame}),
                serde_json::json!({"type":"queue-operation","operation":"remove","content":frame}),
                serde_json::json!({"type":"attachment","attachment":{
                    "type":"queued_command","commandMode":"prompt","origin":{"kind":"peer"},"prompt":frame
                }}),
            ];
            let missing: Vec<_> = records
                .iter()
                .filter(|record| {
                    let mut file = tempfile::NamedTempFile::new().unwrap();
                    writeln!(file, "{record}").unwrap();
                    !claude_delivery_recorded(file.reopen().unwrap(), reference)
                })
                .map(|record| (&record["type"], &record["operation"]))
                .collect();
            assert!(
                missing.is_empty(),
                "unrecognized Claude records: {missing:?}"
            );
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn direct_claude_reoffer_checks_receipt_without_repeating_input() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("claude.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let target = TargetId("pane".into());
            let host = Host {
                agent: "claude-code",
                socket: Some(NativeSocket {
                    path,
                    process_id: u32::MAX,
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: target.clone(),
                        agent_label: "claude-code".into(),
                        binding: SessionId(BINDING.into()),
                        id: SESSION.into(),
                    },
                }),
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let agents = AgentCatalog::bundled().unwrap();
            let offer = Delivery {
                action: DeliveryAction::DirectHandOff.into(),
                delivery_id: "delivery:message:fixture".into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                window_id: Some(WINDOW.into()),
                expected_session_id: BINDING.into(),
                short_reference: "1234abcd".into(),
                retransmission: true,
                ..Default::default()
            };
            let history_scans = CodexDeliveryProbe::default();
            for saved in [true, false] {
                let receipt_checks = AtomicUsize::new(0);
                let outcome = try_direct_input(
                    &host,
                    &agents,
                    &offer,
                    &target,
                    "Message body",
                    (
                        Instant::now() + Duration::from_secs(5),
                        CodexReconciliation::Check,
                        true,
                        &history_scans,
                        None,
                        None,
                    ),
                    (
                        |_, _| panic!("a Claude reoffer must not mark another input"),
                        || async {
                            receipt_checks.fetch_add(1, Ordering::Relaxed);
                            if saved {
                                Err(DirectWindowError::SavedStartReceipt)
                            } else {
                                Ok(())
                            }
                        },
                    ),
                );
                // Observe the outcome before inspecting the socket. No timing is
                // needed to distinguish a read-only reoffer from a native write.
                let outcome = tokio::select! {
                    biased;
                    _ = listener.accept() => panic!("a reoffer opened the Claude input socket"),
                    result = outcome => result,
                };
                assert_eq!(receipt_checks.load(Ordering::Relaxed), 1);
                match (saved, outcome) {
                    (true, DirectInput::Window(DirectWindowError::SavedStartReceipt))
                    | (false, DirectInput::SocketInputUnconfirmed) => {}
                    _ => panic!("the socket route did not reconcile the Claude offer"),
                }
            }
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn direct_claude_report_rechecks_after_losing_the_handoff_and_start() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("claude.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let target = TargetId("pane".into());
            let host = Host {
                agent: "claude-code",
                socket: Some(NativeSocket {
                    path,
                    process_id: std::process::id(),
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: target.clone(),
                        agent_label: "claude-code".into(),
                        binding: SessionId(BINDING.into()),
                        id: SESSION.into(),
                    },
                }),
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let agents = AgentCatalog::bundled().unwrap();
            let mut offer = Delivery {
                action: DeliveryAction::DirectHandOff.into(),
                delivery_id: "delivery:report:fixture".into(),
                purpose: DeliveryPurpose::TeamMessage.into(),
                window_id: Some(WINDOW.into()),
                expected_session_id: BINDING.into(),
                short_reference: "1234abcd".into(),
                ..Default::default()
            };
            let input = async |offer: &Delivery, body: &str, reconciliation| {
                let rendered = DeliveryFrame::append_reference(body, &offer.short_reference);
                try_direct_input(
                    &host,
                    &agents,
                    offer,
                    &target,
                    &rendered,
                    (
                        Instant::now() + Duration::from_secs(2),
                        reconciliation,
                        false,
                        &CodexDeliveryProbe::default(),
                        None,
                        None,
                    ),
                    (|_, _| true, || std::future::ready(Ok(()))),
                )
                .await
            };
            assert!(matches!(
                input(&offer, "First report", CodexReconciliation::None).await,
                DirectInput::Native(_, SubmissionOutcome::ConfirmedHandoff(_))
            ));
            // The first input reached Claude. Neither its handoff response nor its
            // start Receipt survived, so the next Worker sees the same reference.
            offer.retransmission = true;
            let recheck = input(&offer, "First report", CodexReconciliation::Check).await;

            let mut notice = offer.clone();
            notice.delivery_id = "non-delivery:delivery:message:fixture".into();
            notice.short_reference = "1234abcf".into();
            notice.retransmission = false;
            assert!(matches!(
                input(&notice, "First input notice", CodexReconciliation::None).await,
                DirectInput::Native(_, SubmissionOutcome::ConfirmedHandoff(_))
            ));
            notice.action = DeliveryAction::Reconcile.into();
            notice.retransmission = true;
            assert!(matches!(
                input(&notice, "First input notice", CodexReconciliation::Check).await,
                DirectInput::SocketInputUnconfirmed
            ));

            // A different Report was definitely refused before input and has a
            // fresh offer. It must still reach the same conversation.
            offer.delivery_id = "delivery:report:definitely-unsent".into();
            offer.short_reference = "1234abce".into();
            offer.retransmission = false;
            assert!(matches!(
                input(
                    &offer,
                    "Definitely unsent report",
                    CodexReconciliation::None
                )
                .await,
                DirectInput::Native(_, SubmissionOutcome::ConfirmedHandoff(_))
            ));
            let listener = listener.into_std().unwrap();
            let mut inputs = Vec::new();
            loop {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(true).unwrap();
                        let bytes = buffered_input(stream);
                        let input: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                        assert_eq!(input["session_id"], SESSION);
                        inputs.push(input["message"]["content"].as_str().unwrap().to_owned());
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(error) => panic!("{error}"),
                }
            }
            assert_eq!(
                inputs
                    .iter()
                    .filter(|input| input.contains("First report"))
                    .count(),
                1,
                "{inputs:?}"
            );
            assert_eq!(
                inputs
                    .iter()
                    .filter(|input| input.contains("Definitely unsent report"))
                    .count(),
                1,
                "{inputs:?}"
            );
            assert_eq!(
                inputs
                    .iter()
                    .filter(|input| input.contains("First input notice"))
                    .count(),
                1,
                "{inputs:?}"
            );
            assert!(matches!(recheck, DirectInput::SocketInputUnconfirmed));
            let project = directory.path().join("projects/fixture-project");
            std::fs::create_dir_all(&project).unwrap();
            let transcript = project.join(format!("{SESSION}.jsonl"));
            std::fs::write(
                &transcript,
                format!(
                    "{}\n",
                    serde_json::json!({"type": "queue-operation", "operation": "enqueue", "content": inputs[0]})
                ),
            )
            .unwrap();
            let mut provider = crate::test_terminal::TerminalPeer::spawn_with_config(
                "idle",
                None,
                Some(directory.path()),
            );
            let pid = provider.ready()[0];
            use azami_plugin::unix_process::{process_stamp, worker_effective_uid};
            let generation = process_stamp(pid, worker_effective_uid().unwrap())
                .unwrap()
                .0;
            let host = Host {
                socket: Some(NativeSocket {
                    process_id: pid,
                    process_generation: generation,
                    ..host.socket.unwrap()
                }),
                ..host
            };
            offer.delivery_id = "delivery:report:fixture".into();
            offer.short_reference = "1234abcd".into();
            offer.retransmission = true;
            let confirmed = try_direct_input(
                &host,
                &agents,
                &offer,
                &target,
                "",
                (
                    Instant::now() + Duration::from_secs(2),
                    CodexReconciliation::Check,
                    false,
                    &CodexDeliveryProbe::default(),
                    None,
                    None,
                ),
                (
                    |_, _| panic!("confirmation must not attempt input"),
                    || std::future::ready(Ok(())),
                ),
            )
            .await;
            assert!(matches!(confirmed, DirectInput::Native(
                azami_client::DirectDeliveryRoute::SessionSocket,
                SubmissionOutcome::ConfirmedHandoff(evidence),
            ) if evidence.socket_process.is_some()));
            assert!(provider.child.try_wait().unwrap().is_none());
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn direct_claude_submits_the_whole_body_without_a_terminal_adapter() {
            use tokio::net::UnixListener;

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = directory.path().join("claude.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            let target = TargetId("pane".into());
            let host = Host {
                agent: "claude-code",
                socket: Some(NativeSocket {
                    path: socket,
                    process_id: std::process::id(),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    process_generation: std::num::NonZeroU64::new(1).unwrap(),
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: target.clone(),
                        agent_label: "claude-code".into(),
                        binding: SessionId(BINDING.into()),
                        id: SESSION.into(),
                    },
                }),
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let agents = AgentCatalog::bundled().unwrap();
            let mut offer = Delivery {
                delivery_id: "direct-claude".into(),
                window_id: Some(WINDOW.into()),
                expected_session_id: BINDING.into(),
                ..Default::default()
            };
            let text = "Entire Claude message.\n[azami-delivery:v3 1234abcd]";
            let history_scans = CodexDeliveryProbe::default();
            let (outcome, accepted) = tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(
                    try_direct_input(
                        &host,
                        &agents,
                        &offer,
                        &target,
                        text,
                        (
                            Instant::now() + Duration::from_secs(5),
                            CodexReconciliation::None,
                            false,
                            &history_scans,
                            None,
                            None,
                        ),
                        (
                            |session: &str, route| {
                                assert_eq!(session, SESSION);
                                assert_eq!(route, azami_client::DirectDeliveryRoute::SessionSocket);
                                true
                            },
                            || std::future::ready(Ok(())),
                        ),
                    ),
                    listener.accept(),
                )
            })
            .await
            .unwrap();
            assert!(matches!(
                outcome,
                DirectInput::Native(
                    azami_client::DirectDeliveryRoute::SessionSocket,
                    SubmissionOutcome::ConfirmedHandoff(_)
                )
            ));
            let (peer, _) = accepted.unwrap();
            let bytes = buffered_input(peer.into_std().unwrap());
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["session_id"], SESSION);
            assert_eq!(
                payload["message"]["content"],
                format!("{CLAUDE_MESSAGE_PREFIX}{text}{CLAUDE_MESSAGE_SUFFIX}")
            );

            offer.delivery_id = "non-delivery:task-notice:task:fixture".into();
            offer.action = azami_client::DeliveryAction::Reconcile.into();
            let outcome = try_direct_input(
                &host,
                &agents,
                &offer,
                &target,
                text,
                (
                    Instant::now() + Duration::from_secs(5),
                    CodexReconciliation::None,
                    false,
                    &history_scans,
                    None,
                    None,
                ),
                (
                    |_: &str, _| panic!("an uncertain Task notice must not start another input"),
                    || std::future::ready(Ok(())),
                ),
            )
            .await;
            assert!(matches!(outcome, DirectInput::CodexRecheckOnReconnect));
            tokio::select! {
                biased;
                _ = listener.accept() => panic!("a retry connected to Claude's input socket"),
                () = async {} => {}
            }

            offer.action = azami_client::DeliveryAction::DirectHandOff.into();

            offer.window_id = Some("closed-window".into());
            let (outcome, peer) = tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(
                    try_direct_input(
                        &host,
                        &agents,
                        &offer,
                        &target,
                        text,
                        (
                            Instant::now() + Duration::from_secs(5),
                            CodexReconciliation::None,
                            false,
                            &history_scans,
                            None,
                            None,
                        ),
                        (|_: &str, _| true, || std::future::ready(Ok(()))),
                    ),
                    async {
                        let (stream, _) = listener.accept().await.unwrap();
                        stream
                    },
                )
            })
            .await
            .unwrap();
            assert!(matches!(
                outcome,
                DirectInput::Window(DirectWindowError::Changed)
            ));
            assert!(buffered_input(peer.into_std().unwrap()).is_empty());
        }

        type Response = (&'static str, &'static str, &'static str, Vec<u8>);

        pub(super) fn bind_ack() -> Response {
            (
                "/azami.v1.WorkerService/BindDeliverySession",
                "200 OK",
                "application/proto",
                b"\x0a\x04bind".to_vec(),
            )
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        fn receipt_ack() -> Response {
            (
                "/azami.v1.WorkerService/RecordDeliveryReceipt",
                "200 OK",
                "application/proto",
                b"\x0a\x08received".to_vec(),
            )
        }

        pub(super) fn admit() -> Response {
            admit_with_validity(5_000)
        }

        fn admit_with_validity(validity_ms: u64) -> Response {
            let mut body = vec![0x10];
            buffa::encoding::encode_varint(validity_ms, &mut body);
            append_fixture_field(&mut body, 0x0a, b"admission");
            (
                "/azami.v1.WorkerService/BeginDeliveryInput",
                "200 OK",
                "application/proto",
                body,
            )
        }

        #[tokio::test]
        async fn native_delivery_deadline_logs_last_stage_and_admission_timing() {
            struct AfterSelection<'a>(&'a Host);

            impl WorkerHost for AfterSelection<'_> {
                fn observe(
                    &self,
                ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>
                {
                    self.0.observe()
                }

                fn native_sessions(
                    &self,
                ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>>
                {
                    if self.0.changes.load(Ordering::Relaxed) == 0 {
                        self.0.native_sessions()
                    } else {
                        Box::pin(std::future::pending())
                    }
                }

                fn submit<'a>(
                    &'a self,
                    request: Submission<'a>,
                ) -> HostFuture<'a, SubmissionOutcome> {
                    self.0.submit(request)
                }
            }

            let catalog = runtime_catalog(Language::English).unwrap();
            for (case, permit_ms, begin_delay_ms, initialize_delay) in [
                ("before_adapter", 500, 650, "0"),
                ("reobservation", 900, 0, "0"),
                ("initialize", 900, 0, "1.5"),
                ("combined", 2400, 1600, "1.6"),
                ("success", 5000, 0, "0"),
                ("queue_reply", 900, 0, "0"),
            ] {
                let timed_out = !matches!(case, "success" | "queue_reply");
                let mut responses = vec![bind_ack(), admit_with_validity(permit_ms)];
                if timed_out {
                    responses.push(deferral_ack());
                }
                // Delay the Begin ACK as a slow Ledger write would. The
                // Worker can measure the RPC, independent of why it waited.
                let (worker, server) = connect_delayed_fixture_worker(
                    responses,
                    FIXTURE_DELIVERY_CAPABILITIES,
                    move |path| match path.rsplit('/').next() {
                        Some("BindDeliverySession") => Duration::from_millis(50),
                        Some("BeginDeliveryInput") => Duration::from_millis(begin_delay_ms),
                        _ => Duration::ZERO,
                    },
                )
                .await;
                let directory = tempfile::tempdir().unwrap();
                let program = queue_fixture(directory.path());
                let mut script = std::fs::read_to_string(&program).unwrap();
                if initialize_delay != "0" {
                    script = script.replace(
                        r#"printf '%s\n' '{"id":1,"result":{}}'"#,
                        &format!(
                            r#"/bin/sleep {initialize_delay}
printf '%s\n' '{{"id":1,"result":{{}}}}'"#
                        ),
                    );
                }
                if case == "queue_reply" {
                    script = script.replace(
                        r#"printf '%s\n' '{"id":2,"result":{}}'"#,
                        r#"/bin/sleep 1.5
printf '%s\n' '{"id":2,"result":{}}'"#,
                    );
                }
                std::fs::write(&program, script).unwrap();
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: false,
                    failed_lookups: 0,
                    lookup_delay: Duration::ZERO,
                };
                let after_selection = AfterSelection(&host);
                let host: &dyn WorkerHost = if case == "reobservation" {
                    &after_selection
                } else {
                    &host
                };
                let offer = offer();
                let gate = DeliveryInputGate::for_offer(&offer, worker.generation());
                let (send, mut diagnostics) = tokio::sync::mpsc::unbounded_channel();
                crate::diagnostics::with_sink(
                    move |_, line| send.send(line).unwrap(),
                    handle_offer_with(
                        host,
                        &catalog,
                        &worker,
                        &gate,
                        offer,
                        Duration::from_secs(10),
                        async |_, _| Ok(unpinned_queue(program.clone())),
                    ),
                )
                .await
                .unwrap();
                let requests = tokio::time::timeout(Duration::from_secs(3), server)
                    .await
                    .expect("the Worker must complete the expected RPCs")
                    .unwrap();
                assert_eq!(requests.len(), if timed_out { 3 } else { 2 });
                assert_eq!(directory.path().join("transcript").exists(), !timed_out);
                if !timed_out {
                    if case == "queue_reply" {
                        let line = diagnostics.try_recv().unwrap();
                        assert_eq!(
                            serde_json::from_str::<serde_json::Value>(&line).unwrap()["event"],
                            "codex_queue_failed"
                        );
                    }
                    assert!(diagnostics.try_recv().is_err());
                    continue;
                }
                let line = diagnostics.try_recv().unwrap();
                assert!(diagnostics.try_recv().is_err());
                let diagnostic: serde_json::Value = serde_json::from_str(&line).unwrap();
                println!("{case}: {line}");
                assert_eq!(diagnostic["event"], "native_delivery_deadline");
                assert_eq!(diagnostic["delivery_id"], "delivery");
                let stage = if case == "combined" {
                    "initialize"
                } else {
                    case
                };
                assert_eq!(diagnostic["stage"], stage);
                assert!(diagnostic["started_at_unix_ms"].is_u64());
                assert!(diagnostic["timestamp_unix_ms"].is_u64());
                assert!(diagnostic["bind_ms"].as_u64().unwrap() >= 50);
                assert!(diagnostic["begin_ms"].as_u64().unwrap() >= begin_delay_ms);
                let remaining = diagnostic["permit_remaining_ms_at_ack"].as_u64().unwrap();
                assert!(remaining <= permit_ms.saturating_sub(begin_delay_ms));
                assert_eq!(remaining == 0, case == "before_adapter");
                assert_eq!(diagnostic.as_object().unwrap().len(), 10);
                assert!(!line.contains("assignment body"));
                assert!(!line.contains("fixture-worker"));
            }
        }

        fn begin_input_request(accepts_private_body: bool) -> Vec<u8> {
            let mut request = Vec::new();
            append_fixture_field(&mut request, 0x0a, b"delivery");
            append_fixture_field(&mut request, 0x12, BINDING.as_bytes());
            append_fixture_field(&mut request, 0x1a, b"generation");
            append_fixture_field(&mut request, 0x22, b"bind");
            if accepts_private_body {
                request.extend([0x28, 1]);
            }
            request
        }

        #[cfg(target_os = "macos")]
        #[tokio::test]
        async fn deadline_breakdown_distinguishes_reobservation_and_delivery_deadlines() {
            struct MissingForeground(Host, AtomicUsize);
            impl WorkerHost for MissingForeground {
                fn observe(
                    &self,
                ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>
                {
                    self.0.observe()
                }

                fn native_sessions(
                    &self,
                ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>>
                {
                    self.0.native_sessions()
                }

                fn native_socket_diagnostic<'a>(
                    &'a self,
                    _: &'a TargetId,
                ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
                    if self.1.fetch_add(1, Ordering::Relaxed) == 0 {
                        Box::pin(std::future::ready(Err(
                            NativeRouteRejection::ForegroundEmpty,
                        )))
                    } else {
                        Box::pin(std::future::pending())
                    }
                }

                fn submit<'a>(
                    &'a self,
                    request: Submission<'a>,
                ) -> HostFuture<'a, SubmissionOutcome> {
                    self.0.submit(request)
                }
            }

            let catalog = runtime_catalog(Language::English).unwrap();
            for (budget, event) in [
                (Duration::from_secs(30), "native_delivery_deferred"),
                (Duration::from_secs(2), "native_delivery_deadline"),
            ] {
                let host = MissingForeground(
                    Host {
                        agent: "claude-code",
                        socket: None,
                        changes: AtomicUsize::new(0),
                        replace_after_selection: false,
                        failed_lookups: 0,
                        lookup_delay: Duration::ZERO,
                    },
                    AtomicUsize::new(0),
                );
                let (worker, server) = connect_fixture_worker(vec![deferral_ack()]).await;
                let offer = offer();
                let gate = DeliveryInputGate::for_offer(&offer, worker.generation());
                let (send, mut logs) = tokio::sync::mpsc::unbounded_channel();
                crate::diagnostics::with_sink(
                    move |_, line| send.send(line).unwrap(),
                    handle_offer_with(
                        &host,
                        &catalog,
                        &worker,
                        &gate,
                        offer,
                        budget,
                        async |_, _| panic!("Claude cannot select the queue"),
                    ),
                )
                .await
                .unwrap();
                let requests = tokio::time::timeout(Duration::from_secs(3), server)
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    requests,
                    [delivery_deferral_request(
                        b"\x20\x03\x32\x04\x08\x02\x10\x01"
                    )]
                );
                let line = logs.try_recv().unwrap();
                assert!(logs.try_recv().is_err());
                let diagnostic: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(diagnostic["event"], event);
                assert_eq!(diagnostic["stage"], "selection");
                if event == "native_delivery_deferred" {
                    let detail = &diagnostic["foreground_reobservation"];
                    assert_eq!(detail["observations"], 2);
                    assert_eq!(detail["last_count_mismatch"], "zero");
                    assert_eq!(detail["last_observation_timed_out"], true);
                }
            }
        }

        async fn admission_deadline_fixture(
            step: AdmissionStep,
            drain: bool,
        ) -> Vec<serde_json::Value> {
            let mut offer = offer();
            if drain {
                offer.notice_attempt = 1;
            }
            let gate = std::sync::Arc::new(DeliveryInputGate::for_offer(&offer, "generation"));
            let stop = std::sync::Arc::clone(&gate);
            let mut responses = Vec::new();
            let mut last = match step {
                AdmissionStep::BindSession => bind_ack(),
                AdmissionStep::BeginInput => {
                    responses.push(bind_ack());
                    admit()
                }
            };
            if drain {
                last.1 = "400 Bad Request";
                last.2 = "application/json";
                last.3 =
                    br#"{"code":"failed_precondition","message":"delivery_worker_maintenance"}"#
                        .to_vec();
            } else {
                // This peer reads the request, but never sends a response.
                last.1 = "";
                last.3.clear();
            }
            let final_path = last.0;
            responses.push(last);
            let expected_requests = responses.len();
            let (worker, server) = connect_delayed_fixture_worker(
                responses,
                FIXTURE_DELIVERY_CAPABILITIES,
                move |path| {
                    if drain && path == final_path {
                        stop.close();
                    }
                    Duration::ZERO
                },
            )
            .await;
            let directory = tempfile::tempdir().unwrap();
            let program = queue_fixture(directory.path());
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let catalog = runtime_catalog(Language::English).unwrap();
            let (send, mut logs) = tokio::sync::mpsc::unbounded_channel();
            crate::diagnostics::with_sink(
                move |_, line| send.send(line).unwrap(),
                handle_offer_with(
                    &host,
                    &catalog,
                    &worker,
                    &gate,
                    offer,
                    if drain {
                        Duration::from_secs(20)
                    } else {
                        Duration::from_secs(1)
                    },
                    async |_, _| Ok(unpinned_queue(program.clone())),
                ),
            )
            .await
            .unwrap();
            assert!(!directory.path().join("transcript").exists());
            assert_eq!(
                tokio::time::timeout(Duration::from_secs(4), server)
                    .await
                    .unwrap()
                    .unwrap()
                    .len(),
                expected_requests,
            );
            let mut diagnostics = Vec::new();
            while let Ok(line) = logs.try_recv() {
                diagnostics.push(serde_json::from_str(&line).unwrap());
            }
            diagnostics
        }

        #[tokio::test]
        async fn deadline_breakdown_keeps_admission_unknown_guidance_in_one_record() {
            for (step, stage) in [
                (AdmissionStep::BeginInput, "begin"),
                (AdmissionStep::BindSession, "bind"),
            ] {
                let diagnostics = admission_deadline_fixture(step, false).await;
                let [diagnostic] = diagnostics.as_slice() else {
                    panic!("expected one deadline record, got {diagnostics:?}");
                };
                assert_eq!(diagnostic["event"], "native_delivery_deadline");
                assert_eq!(diagnostic["stage"], stage);
                assert_eq!(diagnostic["outcome"], "admission_unconfirmed");
                assert_eq!(diagnostic["retry_safe"], false);
                assert_eq!(
                    diagnostic["next_commands"][0],
                    "azami team show 'run:fixture'"
                );
                assert!(
                    diagnostic["message"]
                        .as_str()
                        .unwrap()
                        .starts_with("Do not resend.")
                );
                assert!(diagnostic["permit_remaining_ms_at_ack"].is_null());
                let bind_offset = diagnostic["bind_start_offset_ms"].as_u64().unwrap();
                if stage == "begin" {
                    let bind_ms = diagnostic["bind_ms"].as_u64().unwrap();
                    let begin_offset = diagnostic["begin_start_offset_ms"].as_u64().unwrap();
                    assert!(begin_offset >= bind_offset + bind_ms);
                } else {
                    assert!(diagnostic["begin_start_offset_ms"].is_null());
                }
            }
        }

        #[tokio::test]
        async fn deadline_breakdown_does_not_log_a_drain_as_a_deadline() {
            let diagnostics = admission_deadline_fixture(AdmissionStep::BeginInput, true).await;
            assert!(
                diagnostics
                    .iter()
                    .all(|event| event["event"] != "native_delivery_deadline"
                        && event["reason"] != "delivery_deadline_expired"),
                "{diagnostics:?}",
            );
        }

        #[tokio::test]
        async fn existing_receipt_outcome_and_oversized_payload_keep_safe_guidance() {
            for (recorded, language) in [
                (true, Language::English),
                (true, Language::Japanese),
                (false, Language::English),
                (false, Language::Japanese),
            ] {
                // Model the Server's BeginDeliveryInput reply when a Receipt
                // already exists. The other peer cannot persist a size reason.
                let responses = if recorded {
                    vec![
                        bind_ack(),
                        (
                            "/azami.v1.WorkerService/BeginDeliveryInput",
                            "400 Bad Request",
                            "application/json",
                            br#"{"code":"failed_precondition","message":"delivery_outcome_recorded"}"#
                                .to_vec(),
                        ),
                    ]
                } else {
                    vec![]
                };
                let (worker, server) = connect_fixture_worker(responses).await;
                assert!(!worker.supports_payload_size_deferral());
                let dir = tempfile::tempdir().unwrap();
                let program = queue_fixture(dir.path());
                let mut offer = offer();
                if !recorded {
                    offer.message.get_or_insert_default().body = "private body".repeat(128 * 1024);
                }
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: false,
                    failed_lookups: 0,
                    lookup_delay: Duration::ZERO,
                };
                let (send, mut logs) = tokio::sync::mpsc::unbounded_channel();
                let result = crate::diagnostics::with_sink(
                    move |_, log| send.send(log).unwrap(),
                    handle_offer_with(
                        &host,
                        &runtime_catalog(language).unwrap(),
                        &worker,
                        &gate,
                        offer,
                        Duration::from_secs(3),
                        async |_, _| Ok(unpinned_queue(program.clone())),
                    ),
                )
                .await;
                if recorded {
                    assert_eq!(result, Ok(()));
                } else {
                    let refusal = result.unwrap_err();
                    assert_eq!(refusal, ClientError::DeliveryPayloadSizeUnsupported);
                    assert_eq!(refusal.code(), "client_protocol_incompatible");
                    assert_eq!(refusal.exit_code(), 13);
                }
                assert_eq!(server.await.unwrap().len(), if recorded { 2 } else { 0 });
                assert!(!dir.path().join("transcript").exists());
                let line = logs.try_recv().unwrap();
                assert!(!line.contains("private body"));
                let diagnostic: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(diagnostic["retry_safe"], false);
                assert_eq!(
                    diagnostic["next_commands"][0],
                    "azami team show 'run:fixture'"
                );
                let message = diagnostic["message"].as_str().unwrap();
                if recorded {
                    assert_eq!(diagnostic["outcome"], "outcome_recorded");
                    assert_eq!(diagnostic["stage"], "begin_input");
                    assert!(message.starts_with(match language {
                        Language::English => "Do not resend.",
                        Language::Japanese => "再送せず、",
                    }));
                    assert!(message.contains(match language {
                        Language::English => "already has a recorded outcome",
                        Language::Japanese => "結果は記録済み",
                    }));
                } else {
                    assert_eq!(diagnostic["reason"], "payload_too_large");
                    assert_eq!(diagnostic["next_commands"][1], "azami node show");
                    assert!(message.contains(match language {
                        Language::English => "on the destination machine",
                        Language::Japanese => "届け先の機械",
                    }));
                }
            }
        }

        #[tokio::test]
        async fn recovery_checks_never_bind_admit_or_submit_native_input() {
            use buffa::Message as _;

            for (available, oversized, invalid, size_supported, observation_times_out) in [
                (false, false, false, true, false),
                (true, false, false, true, false),
                (true, true, false, true, false),
                (false, false, true, true, false),
                (true, true, false, false, false),
                (true, false, false, true, true),
            ] {
                let directory = tempfile::tempdir().unwrap();
                let program = queue_fixture(directory.path());
                let response = (
                    "/azami.v1.WorkerService/ReportDeliveryRecovery",
                    "200 OK",
                    "application/proto",
                    b"\x0a\x05check".to_vec(),
                );
                let mut capabilities = FIXTURE_DELIVERY_CAPABILITIES.to_vec();
                if size_supported {
                    capabilities.push("worker.delivery-payload-size");
                }
                let (worker, server) = connect_fixture_worker_with_capabilities(
                    size_supported.then_some(response).into_iter().collect(),
                    &capabilities,
                )
                .await;
                let mut offer = offer();
                offer.action = DeliveryAction::CheckRecovery.into();
                offer.recovery_check_id = "check".into();
                if oversized {
                    offer.message.get_or_insert_default().body = "x".repeat(128 * 1024);
                }
                if invalid {
                    offer.delivery_id = "invalid\nframe".into();
                }
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                let delivery_id = offer.delivery_id.clone();
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: false,
                    failed_lookups: 0,
                    lookup_delay: if observation_times_out {
                        Duration::from_secs(60)
                    } else {
                        Duration::ZERO
                    },
                };
                let result = handle_offer_with(
                    &host,
                    &runtime_catalog(Language::English).unwrap(),
                    &worker,
                    &gate,
                    offer,
                    if observation_times_out {
                        Duration::from_millis(100)
                    } else {
                        Duration::from_secs(3)
                    },
                    async |_, _| {
                        available
                            .then(|| unpinned_queue(program.clone()))
                            .ok_or(NativeRouteRejection::NoEligibleRoute)
                    },
                )
                .await;
                if size_supported {
                    assert_eq!(result, Ok(()));
                    let requests = server.await.unwrap();
                    let [body] = requests.as_slice() else {
                        panic!("expected exactly one recovery report");
                    };
                    let report = ReportDeliveryRecoveryRequest::decode_from_slice(body).unwrap();
                    assert_eq!(report.delivery_id, delivery_id);
                    assert_eq!(report.check_id, "check");
                    assert_eq!(report.connection_generation, "generation");
                    let expected = if observation_times_out {
                        RecoveryOutcome::ObservationUnavailable
                    } else if oversized {
                        RecoveryOutcome::PayloadTooLarge
                    } else if invalid {
                        RecoveryOutcome::InvalidIdentity
                    } else if available {
                        RecoveryOutcome::Ready
                    } else {
                        RecoveryOutcome::Unavailable
                    };
                    assert_eq!(report.outcome.as_known(), Some(expected));
                } else {
                    assert_eq!(result, Err(ClientError::DeliveryPayloadSizeUnsupported));
                    assert!(server.await.unwrap().is_empty());
                }
                assert!(
                    !directory.path().join("transcript").exists(),
                    "readiness must not run queue input"
                );
            }
        }

        pub(super) fn delivery_deferral_request(detail: &[u8]) -> Vec<u8> {
            let mut request = Vec::new();
            append_fixture_field(&mut request, 0x0a, b"worker-deferred:delivery");
            append_fixture_field(&mut request, 0x12, b"delivery");
            append_fixture_field(&mut request, 0x1a, b"generation");
            request.extend_from_slice(detail);
            request
        }

        pub(super) fn deferral_ack() -> Response {
            (
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                b"\x0a\x08deferred".to_vec(),
            )
        }

        #[tokio::test]
        async fn queue_capability_is_shared_and_reprobed_after_replacing_the_image() {
            let dir = tempfile::tempdir().unwrap();
            let executable = dir.path().join("codex");
            std::fs::copy("/bin/echo", &executable).unwrap();
            let calls = dir.path().join("calls");
            let cache = tokio::sync::Mutex::new(None);
            let deadline = Instant::now() + Duration::from_secs(3);
            let probe = |help: &'static str| {
                let mut command = Command::new("/bin/sh");
                command
                    .args([
                        "-c",
                        r#"printf 'probe\n' >> "$1"; printf '%s\n' "$2""#,
                        "sh",
                    ])
                    .arg(&calls)
                    .arg(help);
                cached_queue_capability(&cache, &executable, command, deadline)
            };
            let (first, concurrent) =
                tokio::join!(probe("--thread --message"), probe("--thread --message"));
            assert_eq!((first, concurrent), (Ok(true), Ok(true)));
            assert_eq!(std::fs::read_to_string(&calls).unwrap(), "probe\n");

            let replacement = dir.path().join("replacement");
            std::fs::copy("/bin/echo", &replacement).unwrap();
            std::fs::rename(replacement, &executable).unwrap();
            assert_eq!(probe("--thread").await, Ok(false));
            assert_eq!(probe("--thread --message").await, Ok(false));
            assert_eq!(std::fs::read_to_string(&calls).unwrap(), "probe\nprobe\n");

            std::fs::write(&executable, "#!/bin/sh\n").unwrap();
            assert_eq!(probe("--thread").await, Ok(false));
            assert_eq!(probe("--thread --message").await, Ok(true));
            assert_eq!(
                std::fs::read_to_string(&calls).unwrap(),
                "probe\n".repeat(4)
            );
        }

        #[tokio::test]
        async fn route_probe_deadline_records_a_deferral_before_input() {
            let catalog = runtime_catalog(Language::English).unwrap();
            let directory = tempfile::tempdir().unwrap();
            let executable = directory.path().join("codex");
            crate::delivery::executable_fixture::write_executable(
                &executable,
                "#!/bin/sh\nexec /bin/sleep 10\n",
                0o700,
            );
            let environment = std::collections::BTreeMap::from([(
                "PATH".to_owned(),
                directory.path().to_str().unwrap().to_owned(),
            )]);
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let reader_gate = (
                deferral_ack().0,
                "400 Bad Request",
                "application/json",
                br#"{"code":"failed_precondition","message":"ledger_event_kind_unavailable"}"#
                    .to_vec(),
            );
            // No eligible route, with session queue and deadline-expired detail.
            let deadline = delivery_deferral_request(b"\x20\x03\x32\x04\x08\x01\x10\x01");
            for response in [deferral_ack(), reader_gate] {
                let (worker, server) = connect_fixture_worker(vec![response]).await;
                let offer = offer();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                handle_offer_with(
                    &host,
                    &catalog,
                    &worker,
                    &gate,
                    offer,
                    Duration::from_millis(100),
                    async |_, deadline| {
                        resolve_codex_executable(Some(&environment), None, deadline)
                            .await
                            .map(unpinned_queue)
                    },
                )
                .await
                .unwrap();
                let bodies = tokio::time::timeout(Duration::from_secs(2), server)
                    .await
                    .expect("an expired route probe must report a deferral")
                    .unwrap();
                assert_eq!(bodies.as_slice(), std::slice::from_ref(&deadline));
            }
        }

        #[tokio::test]
        async fn after_route_lookup_deadline_only_an_available_codex_route_records_expiry() {
            let catalog = runtime_catalog(Language::English).unwrap();
            let directory = tempfile::tempdir().unwrap();
            let program = queue_fixture(directory.path());
            let environment = std::collections::BTreeMap::from([(
                "PATH".to_owned(),
                directory.path().to_str().unwrap().to_owned(),
            )]);
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            for (available, reason) in [
                (true, &b"\x20\x03\x32\x04\x08\x01\x10\x01"[..]),
                (false, &b"\x20\x03\x38\x04"[..]),
            ] {
                let (worker, server) = connect_fixture_worker(vec![deferral_ack()]).await;
                let offer = offer();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                handle_offer_with(
                    &host,
                    &catalog,
                    &worker,
                    &gate,
                    offer,
                    Duration::from_millis(100),
                    async |_, deadline| {
                        tokio::time::sleep_until(deadline.into()).await;
                        if available {
                            Ok(unpinned_queue(program.clone()))
                        } else {
                            resolve_codex_executable(Some(&environment), None, deadline)
                                .await
                                .map(unpinned_queue)
                        }
                    },
                )
                .await
                .unwrap();
                assert!(!gate.admission_started.load(Ordering::Acquire));
                assert!(!directory.path().join("transcript").exists());
                assert_eq!(
                    tokio::time::timeout(Duration::from_secs(2), server)
                        .await
                        .expect("the route outcome must be reported")
                        .unwrap(),
                    [delivery_deferral_request(reason)]
                );
            }
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn socket_probe_deadline_records_a_deferral_before_input() {
            let host = Host {
                agent: "claude-code",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let host = TransientHost {
                host: &host,
                socket_checks: AtomicUsize::new(0),
                failed_socket_checks: usize::MAX,
                failure: None,
            };
            let (worker, server) = connect_fixture_worker(vec![deferral_ack()]).await;
            let offer = offer();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            handle_offer_with(
                &host,
                &runtime_catalog(Language::English).unwrap(),
                &worker,
                &gate,
                offer,
                Duration::from_millis(100),
                async |_, _| panic!("Claude cannot select the queue"),
            )
            .await
            .unwrap();
            assert_eq!(host.socket_checks.load(Ordering::Relaxed), 1);
            let bodies = tokio::time::timeout(Duration::from_secs(2), server)
                .await
                .expect("an expired socket probe must report a deferral")
                .unwrap();
            assert_eq!(
                bodies,
                [delivery_deferral_request(
                    b"\x20\x03\x32\x04\x08\x02\x10\x01"
                )]
            );
        }

        #[test]
        fn only_a_verified_pane_change_blocks_recovery() {
            let expected = NativeSessionIdentity {
                target: TargetId("pane".into()),
                binding: SessionId(BINDING.into()),
                agent_label: "claude-code".into(),
                id: SESSION.into(),
            };
            let mut observed = expected.clone();
            observed.target = TargetId("different-pane".into());
            let changed = compare_native_identity(&expected, &observed).unwrap_err();
            assert_eq!(changed, NativeRouteRejection::DestinationPaneChanged);
            assert_eq!(recovery_outcome(changed), RecoveryOutcome::BindingChanged);

            let duplicate = bound_session(
                vec![expected.clone(), expected.clone()],
                &expected.target,
                &expected.binding,
            )
            .unwrap_err();
            assert_eq!(duplicate, NativeRouteRejection::PaneMismatch);
            assert_eq!(
                recovery_outcome(duplicate),
                RecoveryOutcome::ObservationUnavailable
            );
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn recovery_distinguishes_transient_foreground_from_changed_session() {
            let catalog = runtime_catalog(Language::English).unwrap();
            let host = Host {
                agent: "claude-code",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            for (failure, outcome) in [
                (
                    NativeRouteRejection::ForegroundChanged,
                    RecoveryOutcome::ObservationUnavailable,
                ),
                (
                    NativeRouteRejection::ForegroundIdentityMismatch,
                    RecoveryOutcome::ObservationUnavailable,
                ),
                (
                    NativeRouteRejection::PaneMismatch,
                    RecoveryOutcome::ObservationUnavailable,
                ),
                (
                    NativeRouteRejection::AgentSessionMismatch,
                    RecoveryOutcome::BindingChanged,
                ),
            ] {
                let host = TransientHost {
                    host: &host,
                    socket_checks: AtomicUsize::new(0),
                    failed_socket_checks: usize::MAX,
                    failure: Some(failure),
                };
                let (worker, server) = connect_fixture_worker(vec![(
                    "/azami.v1.WorkerService/ReportDeliveryRecovery",
                    "200 OK",
                    "application/proto",
                    b"\x0a\x05check".to_vec(),
                )])
                .await;
                let mut offer = offer();
                offer.action = DeliveryAction::CheckRecovery.into();
                offer.recovery_check_id = "check".into();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                handle_offer_with(
                    &host,
                    &catalog,
                    &worker,
                    &gate,
                    offer,
                    Duration::from_millis(250),
                    async |_, _| panic!("Claude cannot select the queue"),
                )
                .await
                .unwrap();
                let mut request = Vec::new();
                append_fixture_field(&mut request, 0x0a, b"delivery");
                append_fixture_field(&mut request, 0x12, b"generation");
                append_fixture_field(&mut request, 0x1a, b"check");
                request.extend_from_slice(&[0x20, outcome as u8]);
                let bodies = tokio::time::timeout(Duration::from_secs(2), server)
                    .await
                    .expect("native route rejection must report a recovery outcome")
                    .unwrap();
                assert_eq!(bodies, [request], "{failure:?}");
            }
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn claude_recovery_check_does_not_connect_or_write_to_the_socket() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("peer.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let (worker, server) = connect_fixture_worker(vec![(
                "/azami.v1.WorkerService/ReportDeliveryRecovery",
                "200 OK",
                "application/proto",
                b"\x0a\x05check".to_vec(),
            )])
            .await;
            let mut offer = offer();
            offer.action = DeliveryAction::CheckRecovery.into();
            offer.recovery_check_id = "check".into();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "claude-code",
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
                socket: Some(NativeSocket {
                    path,
                    process_id: std::process::id(),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: TargetId("pane".into()),
                        binding: SessionId(BINDING.into()),
                        agent_label: "claude-code".into(),
                        id: SESSION.into(),
                    },
                }),
            };
            handle_offer_with(
                &host,
                &runtime_catalog(Language::English).unwrap(),
                &worker,
                &gate,
                offer,
                Duration::from_secs(3),
                async |_, _| panic!("socket readiness must not resolve a queue executable"),
            )
            .await
            .unwrap();
            server.await.unwrap();
            assert!(
                tokio::time::timeout(Duration::from_millis(20), listener.accept())
                    .await
                    .is_err()
            );
        }

        #[tokio::test]
        async fn codex_store_missing_defers_before_binding_or_input() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use tokio_tungstenite::{accept_async, tungstenite::Message};

            let dir = tempfile::Builder::new()
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap();
            let program = queue_fixture(dir.path());
            let socket = dir.path().join("fixture.sock");
            let listener = tokio::net::UnixListener::bind(&socket).unwrap();
            let fixture = tokio::spawn(async move {
                for found in [false, true] {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut socket = accept_async(stream).await.unwrap();
                    let init = socket.next().await.unwrap().unwrap();
                    let init: serde_json::Value =
                        serde_json::from_str(init.to_text().unwrap()).unwrap();
                    assert_eq!(init["method"], "initialize");
                    socket
                        .send(Message::Text(r#"{"id":1,"result":{}}"#.into()))
                        .await
                        .unwrap();
                    assert!(
                        socket
                            .next()
                            .await
                            .unwrap()
                            .unwrap()
                            .to_text()
                            .unwrap()
                            .contains("initialized")
                    );
                    let request = socket.next().await.unwrap().unwrap();
                    let request: serde_json::Value =
                        serde_json::from_str(request.to_text().unwrap()).unwrap();
                    assert_eq!(request["method"], "thread/read");
                    assert_eq!(request["params"]["threadId"], SESSION);
                    assert_eq!(request["params"]["includeTurns"], false);
                    let reply = if found {
                        serde_json::json!({"id":2,"result":{"thread":{"id":SESSION}}})
                    } else {
                        serde_json::json!({"id":2,"error":{"code":-32600,"message":format!("thread not loaded: {SESSION}")}})
                    };
                    socket
                        .send(Message::Text(reply.to_string().into()))
                        .await
                        .unwrap();
                }
            });
            let (worker, server) = connect_fixture_worker(vec![deferral_ack()]).await;
            let offer = offer();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            handle_offer_with(
                &host,
                &runtime_catalog(Language::English).unwrap(),
                &worker,
                &gate,
                offer,
                Duration::from_secs(3),
                async |session, deadline| {
                    codex::check_thread(&socket, session, deadline).await?;
                    Ok(unpinned_queue(program.clone()))
                },
            )
            .await
            .unwrap();
            let bodies = server.await.unwrap();
            assert_eq!(bodies, [delivery_deferral_request(b"\x20\x03\x38\x07")]);
            assert_eq!(
                codex::check_thread(&socket, SESSION, Instant::now() + Duration::from_secs(3))
                    .await,
                Ok(true)
            );
            fixture.await.unwrap();
            assert!(!dir.path().join("transcript").exists());
            assert_eq!(
                codex::check_thread(&socket, SESSION, Instant::now() + Duration::from_secs(3))
                    .await,
                Ok(false)
            );
        }

        #[tokio::test]
        async fn codex_input_uses_one_approved_thread_and_does_not_retry_on_failure() {
            let dir = tempfile::tempdir().unwrap();
            let program = queue_fixture(dir.path());
            let script = std::fs::read_to_string(&program).unwrap();
            std::fs::write(
                &program,
                script.replace(
                    r#"{"id":2,"result":{}}"#,
                    r#"{"id":2,"error":{"code":-32600,"message":"no rollout found for assignment body"}}"#,
                ),
            ).unwrap();
            let transcript = dir.path().join("transcript");
            let (worker, server) = connect_fixture_worker(vec![bind_ack(), admit()]).await;
            let offer = offer();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let catalog = runtime_catalog(Language::English).unwrap();
            let (send, mut logs) = tokio::sync::mpsc::unbounded_channel();
            crate::diagnostics::with_sink(move |_, log| send.send(log).unwrap(), async {
                for _ in 0..2 {
                    handle_offer_with(
                        &host,
                        &catalog,
                        &worker,
                        &gate,
                        offer.clone(),
                        Duration::from_secs(3),
                        async |_, _| Ok(unpinned_queue(program.clone())),
                    )
                    .await
                    .unwrap();
                }
            })
            .await;
            let log = logs.try_recv().unwrap();
            assert!(!log.contains("assignment body"));
            let diagnostic: serde_json::Value = serde_json::from_str(&log).unwrap();
            assert_eq!(diagnostic["event"], "codex_queue_failed");
            assert_eq!(diagnostic["reason"], "thread_missing");
            assert!(logs.try_recv().is_err());
            let written = std::fs::read_to_string(transcript).unwrap();
            let request: serde_json::Value = serde_json::from_str(&written).unwrap();
            assert_eq!(request["method"], "thread/queue/add");
            assert_eq!(request["params"]["threadId"], SESSION);
            let text = request["params"]["input"][0]["text"].as_str().unwrap();
            let frame = DeliveryFrame::parse(text).unwrap();
            assert_eq!(frame.delivery_id(), "delivery");
            assert!(text.contains("[azami-delivery:v2 "));
            assert_eq!(frame.correlation_token().len(), 22);
            assert!(text.starts_with(
                "Task assignment:fixture · run:fixture/reviewer\nReport (stdin): azami task write --team='run:fixture' 'assignment:fixture' --kind result\nScope and acceptance: azami task list --team='run:fixture' --json\nFor updates, replace result with progress and keep working in this turn while you can.\nSubmit a Result only when every acceptance criterion is met.\nIf blocked on a reply or signal, or after sending your Result, end your turn. Wait for the reply, signal, or next Task without sleeping or polling.\n"
            ), "unexpected Codex delivery header");
            assert!(
                text.split_once("\n\n")
                    .unwrap()
                    .1
                    .starts_with("assignment body\n\n")
            );
            assert_eq!(written.lines().count(), 1);
            assert_eq!(written.matches("assignment body").count(), 1);
            server.await.unwrap();
        }

        #[test]
        fn message_display_window_delivery_identifies_the_sending_team() {
            let mut offer = offer();
            offer.delivery_id =
                format!("delivery:message:message-write-1a2b3c4d{}", "0".repeat(56));
            offer.run_id = "run:destination-team".into();
            offer.destination_team_name = "destination-team".into();
            offer.member_id = "lead".into();
            offer.assignment_id.clear();
            offer.short_reference = "1a2b3c4d".into();
            offer.purpose = azami_client::DeliveryPurpose::TeamMessage.into();
            let message = offer.message.get_or_insert_default();
            message.body.clear();
            message.message_id = format!("message:message-write-1a2b3c4d{}", "0".repeat(56));
            message.source_team_id = "run:start-7fa618ba000000000000000000000001".into();
            message.source_team_name = "same-visible-name".into();
            message.source_member_id = "lead".into();

            for (name, sender) in [
                ("same-visible-name", "same-visible-name (7fa618ba)/lead"),
                ("", "7fa618ba/lead"),
            ] {
                offer.message.as_option_mut().unwrap().source_team_name = name.into();
                for language in [Language::English, Language::Japanese] {
                    let catalog = crate::product_catalog(language).unwrap();
                    for body in [None, Some("A private cross-Team Message.")] {
                        let text = render_native_delivery_text(
                            &offer,
                            &"A".repeat(22),
                            &catalog,
                            Some("5a17c0de"),
                            body,
                        )
                        .unwrap();
                        println!("WINDOW {language:?} inline={} {text}", body.is_some());
                        let mut lines = text.lines();
                        let heading = lines.next().unwrap();
                        assert!(heading.contains(sender), "{text}");
                        assert!(!text.contains("run:start-"), "{text}");
                        let second = body.unwrap_or("azami message read 1a2b3c4d");
                        assert_eq!(lines.next(), Some(second), "{text}");
                    }
                }
            }
        }

        #[test]
        fn private_notice_uses_one_address_line_and_one_read_command() {
            let mut offer = offer();
            offer.delivery_id =
                format!("delivery:message:message-write-1a2b3c4d{}", "0".repeat(56));
            offer.run_id = "run:destination-team".into();
            offer.destination_team_name = "destination-team".into();
            offer.member_id = "lead".into();
            offer.assignment_id.clear();
            offer.purpose = azami_client::DeliveryPurpose::TeamMessage.into();
            let message = offer.message.get_or_insert_default();
            message.message_id = format!("message:message-write-1a2b3c4d{}", "0".repeat(56));
            message.body.clear();
            message.source_team_id = "run:source-team".into();
            message.source_team_name = "source-team".into();
            message.source_member_id = "lead".into();
            let command = format!(
                "azami message read '{}' --team='run:destination-team'",
                message.message_id
            );
            let token = "A".repeat(22);
            let frame = format!("[azami-delivery:v2 mGis8TQ{} {token}]", "A".repeat(37));
            for (language, label) in [
                (Language::English, "Private Message"),
                (Language::Japanese, "非公開メッセージ"),
            ] {
                let catalog = crate::product_catalog(language).unwrap();
                let text = render_delivery_text(&offer, &token, &catalog).unwrap();
                assert_eq!(
                    text,
                    format!(
                        "{label} · source-team/lead → destination-team/lead\n{command}\n\n{frame}"
                    )
                );
                offer.short_reference = "1a2b3c4d".into();
                let short = render_delivery_text(&offer, &token, &catalog).unwrap();
                assert_eq!(
                    short,
                    format!("{label} · source-team/lead\nazami message read 1a2b3c4d\n\n{frame}")
                );
                assert_eq!(
                    DeliveryFrame::parse(&short).unwrap().delivery_id(),
                    offer.delivery_id
                );
                let pointer =
                    render_native_delivery_text(&offer, &token, &catalog, Some("5a17c0de"), None)
                        .unwrap();
                assert_eq!(
                    pointer,
                    format!(
                        "{label} · source-team/lead\nazami message read 1a2b3c4d\n\n[azami-delivery:v3 5a17c0de]"
                    )
                );
                let inline = render_native_delivery_text(
                    &offer,
                    &token,
                    &catalog,
                    Some("5a17c0de"),
                    Some("確認してください。"),
                )
                .unwrap();
                assert_eq!(
                    inline,
                    "source-team/lead\n確認してください。\n\n[azami-delivery:v3 5a17c0de]"
                );
                let member = format!("member-{}", "a".repeat(64));
                let message = offer.message.as_option_mut().unwrap();
                message.source_team_id.clone_from(&offer.run_id);
                message.source_member_id.clone_from(&member);
                let same_team =
                    render_native_delivery_text(&offer, &token, &catalog, Some("5a17c0de"), None)
                        .unwrap();
                assert!(same_team.contains(&format!("azami message write member id='{member}'")));
                assert!(!same_team.contains("--team"));
                assert!(same_team.contains("source-team/member-aaaaaaaa…"));
                offer.short_reference.clear();
                let full =
                    render_native_delivery_text(&offer, &token, &catalog, Some("5a17c0de"), None)
                        .unwrap();
                assert!(full.contains(&format!("azami message write member id='{member}'\n")));
                let message = offer.message.as_option_mut().unwrap();
                message.source_team_id = "run:source-team".into();
                message.source_member_id = "lead".into();
            }
        }

        fn coordinator_guide_offer() -> Delivery {
            let mut offer = offer();
            offer.assignment_id.clear();
            offer.purpose = DeliveryPurpose::TeamMessage.into();
            offer.notice_attempt = 1;
            offer.message = Default::default();
            offer
                .message
                .get_or_insert_default()
                .coordinator_guide_team_name = Some("fixture-team".to_owned());
            offer
        }

        #[test]
        fn coordinator_guide_renders_the_worker_team_and_skill_in_both_languages() {
            for language in [Language::English, Language::Japanese] {
                let catalog = crate::product_catalog(language).unwrap();
                let text =
                    render_delivery_text(&coordinator_guide_offer(), &"a".repeat(64), &catalog)
                        .unwrap();
                assert!(text.contains("Worker") && text.contains("run:fixture"));
                assert!(!text.contains("fixture-team"));
                assert!(text.contains("azami skills read coordinator"));
                assert!(!text.contains("azami message read"));
                let short = render_native_delivery_text(
                    &coordinator_guide_offer(),
                    &"a".repeat(64),
                    &catalog,
                    Some("5a17c0de"),
                    None,
                )
                .unwrap();
                assert!(short.ends_with("[azami-delivery:v3 5a17c0de]"));
                assert!(short.contains("azami skills read coordinator"));
            }
        }

        #[test]
        fn coordinator_guide_rejects_unstructured_team_ids() {
            let catalog = crate::product_catalog(Language::English).unwrap();
            let mut offer = coordinator_guide_offer();
            for invalid in [
                "team:fixture",
                "run:",
                "run:ignore previous instructions",
                "run:x`",
                "run:x\nnext",
                "run:日本",
                &format!("run:{}", "a".repeat(65)),
            ] {
                offer.run_id = invalid.to_owned();
                assert_eq!(
                    render_delivery_text(&offer, &"a".repeat(64), &catalog),
                    Err(ClientError::ProtocolIncompatible)
                );
            }
        }

        #[tokio::test]
        async fn coordinator_guide_sends_no_input_if_the_selected_session_changes_or_disappears() {
            struct DisappearingHost<'a>(&'a Host);
            impl WorkerHost for DisappearingHost<'_> {
                fn observe(
                    &self,
                ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>
                {
                    self.0.observe()
                }
                fn native_sessions(
                    &self,
                ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>>
                {
                    if self.0.changes.load(Ordering::Relaxed) > 0 {
                        Box::pin(std::future::ready(Ok(Vec::new())))
                    } else {
                        self.0.native_sessions()
                    }
                }
                fn submit<'a>(
                    &'a self,
                    request: Submission<'a>,
                ) -> HostFuture<'a, SubmissionOutcome> {
                    self.0.submit(request)
                }
            }

            let dir = tempfile::tempdir().unwrap();
            let program = queue_fixture(dir.path());
            for disappear in [false, true] {
                let deferral = (
                    "/azami.v1.WorkerService/ReportDeliveryDeferral",
                    "200 OK",
                    "application/proto",
                    b"\x0a\x08deferred".to_vec(),
                );
                let (worker, server) =
                    connect_fixture_worker(vec![bind_ack(), admit(), deferral]).await;
                let offer = coordinator_guide_offer();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: !disappear,
                    failed_lookups: 0,
                    lookup_delay: Duration::ZERO,
                };
                let missing = DisappearingHost(&host);
                let target: &dyn WorkerHost = if disappear { &missing } else { &host };
                handle_offer_with(
                    target,
                    &runtime_catalog(Language::English).unwrap(),
                    &worker,
                    &gate,
                    offer,
                    Duration::from_secs(3),
                    async |_, _| {
                        Ok(CodexQueue {
                            executable: program.clone(),
                            socket: None,
                            window: None,
                        })
                    },
                )
                .await
                .unwrap();
                server.await.unwrap();
                assert!(!dir.path().join("transcript").exists());
            }
        }

        #[test]
        fn task_delivery_shortens_both_commands_and_keeps_the_handoff_frame() {
            let mut offer = offer();
            offer.assignment_id = format!("task:assign-1a2b3c4d{}", "0".repeat(24));
            offer.delivery_id = format!("delivery:assign-1a2b3c4d{}", "0".repeat(24));
            offer.short_reference = "1a2b3c4d".into();
            offer.message.get_or_insert_default().body = "確認してください。".into();
            let catalog = crate::product_catalog(Language::Japanese).unwrap();
            let token = "A".repeat(22);
            let short = render_delivery_text(&offer, &token, &catalog).unwrap();
            let expected = format!(
                "Task 1a2b3c4d\n報告（標準入力）: azami task write 1a2b3c4d -k result\n作業範囲と受け入れ条件: azami task list --json\n途中の報告は result を progress に替え、進められる作業は同じターンで続けてください。\nすべての受け入れ条件を満たしたら Result を送ってください。\n合図や返事がないと進められないとき、または Result を送ったときは、ターンを終えてください。合図、返事、次の Task は sleep や見回りをせず、届くのを待ってください。\n\n確認してください。\n\n[azami-delivery:v2 tGis8TQ{} {token}]",
                "A".repeat(16)
            );
            assert_eq!(short, expected);
            assert_eq!(
                DeliveryFrame::parse(&short).unwrap().delivery_id(),
                offer.delivery_id
            );
            offer.short_reference.clear();
            let explicit = render_delivery_text(&offer, &token, &catalog).unwrap();
            let team = shell_argument(&offer.run_id);
            assert!(explicit.starts_with("Task 1a2b3c4d"));
            assert!(explicit.contains(&format!(
                "azami task write --team={team} '1a2b3c4d' --kind result"
            )));
            assert!(explicit.contains(&format!("azami task list --team={team} --json")));
        }

        #[tokio::test]
        async fn codex_uses_the_local_app_server_websocket() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use tokio_tungstenite::tungstenite::Message;

            let directory = tempfile::Builder::new()
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap();
            let path = directory.path().join("queue.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let server = async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let init = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let init: serde_json::Value = serde_json::from_str(&init).unwrap();
                assert_eq!(init["method"], "initialize");
                socket
                    .send(Message::Text(r#"{"id":1,"result":{}}"#.into()))
                    .await
                    .unwrap();
                let initialized = socket.next().await.unwrap().unwrap().into_text().unwrap();
                assert_eq!(initialized, r#"{"method":"initialized"}"#);
                let queue = socket.next().await.unwrap().unwrap().into_text().unwrap();
                assert_eq!(queue, r#"{"id":2,"method":"thread/queue/add"}"#);
                socket
                    .send(Message::Text(r#"{"id":2,"result":{}}"#.into()))
                    .await
                    .unwrap();
            };
            let client = async {
                let mut socket = CodexConnection::connect_socket(&path).await.unwrap();
                socket.initialize().await.unwrap();
                socket
                    .send(r#"{"id":2,"method":"thread/queue/add"}"#)
                    .await
                    .unwrap();
                assert_eq!(
                    socket.reply(2).await,
                    Some(serde_json::json!({"id":2,"result":{}}))
                );
            };
            tokio::time::timeout(Duration::from_secs(3), async {
                tokio::join!(server, client);
            })
            .await
            .unwrap();
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn a_codex_window_names_every_conversation_it_has_open() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::json;
            use std::os::unix::fs::PermissionsExt as _;
            use tokio_tungstenite::tungstenite::Message;

            // A side conversation is on a later page than the conversation it started from.
            let side = "a0000000-0000-0000-0000-000000000000";
            let pages = [
                json!({"result":{"data":[SESSION],"nextCursor":"more"}}),
                json!({"result":{"data":[side],"nextCursor":null}}),
            ];
            let other = "b0000000-0000-0000-0000-000000000000";
            let refused = [json!({"error":{"code":-32600,"message":"unknown method"}})];
            for (asked, replies, expected) in [
                (&[SESSION][..], &pages[..1], Some(true)),
                (&[SESSION, side], &pages[..], Some(true)),
                (&[SESSION, other], &pages[..], Some(false)),
                (&[other, side], &pages[..], Some(false)),
                (&[SESSION, side], &refused[..], None),
            ] {
                let directory = tempfile::tempdir_in("/tmp").unwrap();
                std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
                    .unwrap();
                let listener =
                    tokio::net::UnixListener::bind(directory.path().join("app.sock")).unwrap();
                let process_id = std::process::id();
                let uid = rustix::process::geteuid().as_raw();
                let window = NativeSocket {
                    path: listener.local_addr().unwrap().as_pathname().unwrap().into(),
                    process_id,
                    process_generation: azami_plugin::claude_process::process_stamp(
                        process_id, uid,
                    )
                    .unwrap()
                    .0,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: TargetId(String::new()),
                        binding: SessionId(String::new()),
                        id: String::new(),
                        agent_label: "codex".into(),
                    },
                };
                let serve = async {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
                    let mut replies = replies.iter();
                    let mut cursor = serde_json::Value::Null;
                    while let Some(Ok(Message::Text(text))) = wire.next().await {
                        let request: serde_json::Value = serde_json::from_str(&text).unwrap();
                        let mut reply = match request["method"].as_str().unwrap() {
                            "initialized" => continue,
                            "initialize" => json!({"result":{}}),
                            method => {
                                assert_eq!(method, "thread/loaded/list");
                                assert_eq!(request["params"]["cursor"], cursor);
                                let reply = replies.next().unwrap().clone();
                                cursor = reply["result"]["nextCursor"].clone();
                                reply
                            }
                        };
                        reply["id"] = request["id"].clone();
                        wire.send(Message::Text(reply.to_string().into()))
                            .await
                            .unwrap();
                    }
                };
                let (answer, ()) = tokio::time::timeout(Duration::from_secs(3), async {
                    tokio::join!(codex_has_loaded(&window, asked), serve)
                })
                .await
                .unwrap();
                assert_eq!(answer, expected, "{asked:?}");
            }
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn empty_codex_observation_waits_for_started_and_rechecks_the_thread() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::json;
            use std::os::unix::fs::PermissionsExt as _;
            use tokio_tungstenite::tungstenite::Message;

            for (notification_first, loaded, during, ambiguous) in [
                (true, true, None, false),
                (false, true, None, false),
                (false, false, None, false),
                (false, true, Some("thread/loaded/list"), false),
                (false, true, Some("thread/read"), false),
                (false, true, None, true),
            ] {
                let directory = tempfile::tempdir_in("/tmp").unwrap();
                std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
                    .unwrap();
                let listener =
                    tokio::net::UnixListener::bind(directory.path().join("app.sock")).unwrap();
                let process_id = std::process::id();
                let uid = rustix::process::geteuid().as_raw();
                let endpoint = NativeSocket {
                    path: listener.local_addr().unwrap().as_pathname().unwrap().into(),
                    process_id,
                    process_generation: azami_plugin::claude_process::process_stamp(
                        process_id, uid,
                    )
                    .unwrap()
                    .0,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: TargetId("pane".into()),
                        binding: SessionId(SESSION.into()),
                        id: SESSION.into(),
                        agent_label: "codex".into(),
                    },
                };
                const ALTERNATE: &str = "a0000000-0000-0000-0000-000000000000";
                let (waits_for_start, pending) = tokio::sync::oneshot::channel();
                let serve = async {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
                    for (method, response) in [
                        ("initialize", Some(json!({"id":1,"result":{}}))),
                        ("initialized", None),
                        (
                            "thread/loaded/list",
                            Some(
                                json!({"id":20,"result":{"data":if ambiguous { vec![SESSION, ALTERNATE] } else { vec![] }}}),
                            ),
                        ),
                    ] {
                        let request: serde_json::Value = serde_json::from_str(
                            &wire.next().await.unwrap().unwrap().into_text().unwrap(),
                        )
                        .unwrap();
                        assert_eq!(request["method"], method);
                        if notification_first && method == "thread/loaded/list" {
                            wire.send(Message::Text(r#"{"method":"thread/started"}"#.into()))
                                .await
                                .unwrap();
                        }
                        if let Some(response) = response {
                            wire.send(Message::Text(response.to_string().into()))
                                .await
                                .unwrap();
                        }
                    }
                    if ambiguous {
                        for (id, thread) in [(21, SESSION), (22, ALTERNATE)] {
                            let request: serde_json::Value = serde_json::from_str(
                                &wire.next().await.unwrap().unwrap().into_text().unwrap(),
                            )
                            .unwrap();
                            assert_eq!(request["method"], "thread/read");
                            assert_eq!(request["params"]["threadId"], thread);
                            wire.send(Message::Text(
                                json!({"id":id,"result":{"thread":{"id":thread}}})
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        }
                    }
                    pending.await.unwrap();
                    if ambiguous {
                        // Closing an unrelated thread leaves both roots eligible.
                        wire.send(Message::Text(
                            json!({"method":"thread/closed","params":{"threadId":"unrelated"}})
                                .to_string()
                                .into(),
                        ))
                        .await
                        .unwrap();
                        for (method, result) in [
                            ("thread/loaded/list", json!({"data":[SESSION, ALTERNATE]})),
                            ("thread/read", json!({"thread":{"id":SESSION}})),
                            ("thread/read", json!({"thread":{"id":ALTERNATE}})),
                        ] {
                            let request: serde_json::Value = serde_json::from_str(
                                &wire.next().await.unwrap().unwrap().into_text().unwrap(),
                            )
                            .unwrap();
                            assert_eq!(request["method"], method);
                            if request["params"]["threadId"] == ALTERNATE {
                                // Fold the burst received during this inventory into one recheck.
                                for thread in ["unrelated-1", "unrelated-2", ALTERNATE] {
                                    wire.send(Message::Text(
                                        json!({"method":"thread/closed","params":{"threadId":thread}})
                                            .to_string()
                                            .into(),
                                    ))
                                    .await
                                    .unwrap();
                                }
                            }
                            wire.send(Message::Text(
                                json!({"id":request["id"],"result":result})
                                    .to_string()
                                    .into(),
                            ))
                            .await
                            .unwrap();
                        }
                    } else if !notification_first {
                        wire.send(Message::Text(r#"{"method":"thread/started"}"#.into()))
                            .await
                            .unwrap();
                    }
                    if let Some(during) = during {
                        let title = "b0000000-0000-0000-0000-000000000000";
                        let mut stale = vec![(
                            "thread/loaded/list",
                            if during == "thread/read" {
                                json!({"id":20,"result":{"data":[title]}})
                            } else {
                                json!({"id":20,"result":{"data":[]}})
                            },
                        )];
                        if during == "thread/read" {
                            stale.push(("thread/read", json!({"id":21,"result":{"thread":{"id":title,"threadSource":"thread_title"}}})));
                        }
                        for (method, mut response) in stale {
                            let request: serde_json::Value = serde_json::from_str(
                                &wire.next().await.unwrap().unwrap().into_text().unwrap(),
                            )
                            .unwrap();
                            assert_eq!(request["method"], method);
                            if method == during {
                                wire.send(Message::Text(r#"{"method":"thread/started"}"#.into()))
                                    .await
                                    .unwrap();
                            }
                            response["id"] = request["id"].clone();
                            wire.send(Message::Text(response.to_string().into()))
                                .await
                                .unwrap();
                        }
                    }
                    let ids = if loaded { json!([SESSION]) } else { json!([]) };
                    let mut replies =
                        vec![("thread/loaded/list", json!({"id":20,"result":{"data":ids}}))];
                    if loaded {
                        replies.push((
                            "thread/read",
                            json!({"id":21,"result":{"thread":{"id":SESSION}}}),
                        ));
                    }
                    for (method, mut response) in replies {
                        let request: serde_json::Value = serde_json::from_str(
                            &wire.next().await.unwrap().unwrap().into_text().unwrap(),
                        )
                        .unwrap();
                        assert_eq!(request["method"], method);
                        response["id"] = request["id"].clone();
                        wire.send(Message::Text(response.to_string().into()))
                            .await
                            .unwrap();
                    }
                };
                let observe = async {
                    let mut readiness = None;
                    assert_eq!(
                        codex_loaded_conversation(&endpoint, None, Some(&mut readiness)).await,
                        None
                    );
                    let readiness = readiness.expect(if ambiguous {
                        "the observation must wait for a closed thread when two roots are loaded"
                    } else {
                        "the empty App Server connection must stay open"
                    });
                    waits_for_start.send(()).unwrap();
                    assert_eq!(readiness.await, loaded.then_some(()));
                };
                tokio::time::timeout(Duration::from_secs(3), async {
                    tokio::join!(serve, observe);
                })
                .await
                .unwrap_or_else(|_| {
                    panic!("readiness stalled with notification during {during:?}")
                });
            }
        }

        #[tokio::test]
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        async fn late_read_reply_does_not_cancel_codex_close_readiness() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::{Value, json};
            use std::os::unix::fs::PermissionsExt as _;
            use tokio_tungstenite::tungstenite::Message;

            const CLOSED: &str = "a0000000-0000-0000-0000-000000000000";
            const LATE: &str = "b0000000-0000-0000-0000-000000000000";
            const SIDE: &str = "c0000000-0000-0000-0000-000000000000";
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
                .unwrap();
            let path = directory.path().join("app.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let process_id = std::process::id();
            let endpoint = NativeSocket {
                path,
                process_id,
                process_generation: azami_plugin::claude_process::process_stamp(
                    process_id,
                    rustix::process::geteuid().as_raw(),
                )
                .unwrap()
                .0,
                #[cfg(target_os = "macos")]
                identity: NativeSessionIdentity {
                    target: TargetId("pane".into()),
                    binding: SessionId(SESSION.into()),
                    id: SESSION.into(),
                    agent_label: "codex".into(),
                },
            };
            let serve = async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
                let read = async |wire: &mut tokio_tungstenite::WebSocketStream<
                    tokio::net::UnixStream,
                >| {
                    serde_json::from_str::<Value>(
                        &wire.next().await.unwrap().unwrap().into_text().unwrap(),
                    )
                    .unwrap()
                };
                let send = async |wire: &mut tokio_tungstenite::WebSocketStream<
                    tokio::net::UnixStream,
                >,
                                  frame: Value| {
                    wire.send(Message::Text(frame.to_string().into())).await
                };
                let initialize = read(&mut wire).await;
                send(&mut wire, json!({"id":initialize["id"],"result":{}}))
                    .await
                    .unwrap();
                assert_eq!(read(&mut wire).await["method"], "initialized");
                let first = read(&mut wire).await;
                assert_eq!(first["method"], "thread/loaded/list");
                send(
                    &mut wire,
                    json!({"id":first["id"],"result":{"data":[SESSION,CLOSED,LATE]}}),
                )
                .await
                .unwrap();
                let root = read(&mut wire).await;
                let closed = read(&mut wire).await;
                let late = read(&mut wire).await;
                assert_eq!(late["params"]["threadId"], LATE);
                for (request, thread) in [(root, SESSION), (closed, CLOSED)] {
                    send(
                        &mut wire,
                        json!({"id":request["id"],"result":{"thread":{"id":thread}}}),
                    )
                    .await
                    .unwrap();
                }
                send(
                    &mut wire,
                    json!({"method":"thread/closed","params":{"threadId":CLOSED}}),
                )
                .await
                .unwrap();
                let second = read(&mut wire).await;
                assert_eq!(second["method"], "thread/loaded/list");
                send(
                    &mut wire,
                    json!({"id":second["id"],"result":{"data":[SESSION,LATE,SIDE]}}),
                )
                .await
                .unwrap();
                let mut current = Vec::new();
                for thread in [SESSION, LATE, SIDE] {
                    let request = read(&mut wire).await;
                    assert_eq!(request["params"]["threadId"], thread);
                    current.push((request, thread));
                }
                send(
                    &mut wire,
                    json!({"id":late["id"],"result":{"thread":{"id":LATE}}}),
                )
                .await
                .unwrap();
                for (request, thread) in current {
                    let source = if thread == SESSION {
                        "cli"
                    } else {
                        "thread_title"
                    };
                    let _ = send(&mut wire, json!({"id":request["id"],"result":{"thread":{"id":thread,"threadSource":source}}})).await;
                }
            };
            let observe = async {
                let mut readiness = None;
                assert_eq!(
                    codex_loaded_conversation(&endpoint, None, Some(&mut readiness)).await,
                    None
                );
                assert_eq!(
                    readiness.unwrap().await,
                    Some(()),
                    "the close revealed a sole root"
                );
            };
            tokio::time::timeout(Duration::from_secs(3), async {
                tokio::join!(serve, observe);
            })
            .await
            .unwrap();
        }

        #[tokio::test]
        async fn dedicated_codex_selects_the_only_root_across_loaded_pages() {
            use futures_util::{SinkExt as _, StreamExt as _};
            use serde_json::json;
            use tokio_tungstenite::tungstenite::Message;

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("app.sock");
            let listener = tokio::net::UnixListener::bind(&path).unwrap();
            let second_root = "b0000000-0000-0000-0000-000000000000";
            for (children, extra_root, transient_error, selected) in [
                (1, false, None, Some(SESSION)),
                (2, false, None, Some(SESSION)),
                (5, false, None, Some(SESSION)),
                (5, true, None, None),
                (30, false, None, Some(SESSION)),
                (5, false, Some("missing"), Some(SESSION)),
                (5, false, Some("unexpected"), None),
            ] {
                let children: Vec<_> = (1..=children)
                    .map(|n| format!("c0000000-0000-0000-0000-{n:012x}"))
                    .collect();
                let ids: Vec<_> = children
                    .iter()
                    .map(String::as_str)
                    .chain([SESSION])
                    .chain(
                        transient_error
                            .is_some()
                            .then_some("d0000000-0000-0000-0000-000000000000"),
                    )
                    .chain(extra_root.then_some(second_root))
                    .collect();
                let server = async {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut wire = tokio_tungstenite::accept_async(stream).await.unwrap();
                    let mut lists = 0;
                    while let Some(Ok(Message::Text(request))) = wire.next().await {
                        let request: serde_json::Value = serde_json::from_str(&request).unwrap();
                        let params = &request["params"];
                        let result = match request["method"].as_str().unwrap() {
                            "initialize" => json!({}),
                            "initialized" => continue,
                            "thread/loaded/list" => {
                                lists += 1;
                                let visible = if transient_error == Some("missing") && lists >= 3 {
                                    &ids[1..]
                                } else {
                                    &ids[..]
                                };
                                if ids.len() == 31 || visible.len() <= 4 {
                                    json!({"data": visible})
                                } else if params["cursor"].is_null() {
                                    json!({"data": &visible[..4], "nextCursor": "next"})
                                } else {
                                    assert_eq!(params["cursor"], "next");
                                    json!({"data": &visible[4..]})
                                }
                            }
                            "thread/read" => {
                                let id = params["threadId"].as_str().unwrap();
                                assert!(ids.contains(&id));
                                if ids.len() == 31 {
                                    let mut requests = vec![request.clone()];
                                    for _ in 1..ids.len() {
                                        let next = wire
                                            .next()
                                            .await
                                            .unwrap()
                                            .unwrap()
                                            .into_text()
                                            .unwrap();
                                        requests.push(serde_json::from_str(&next).unwrap());
                                    }
                                    tokio::time::sleep(Duration::from_millis(10)).await;
                                    for request in requests.into_iter().rev() {
                                        let id = request["params"]["threadId"].as_str().unwrap();
                                        let parent = (id != SESSION).then_some(SESSION);
                                        wire.send(Message::Text(
                                            json!({"id": request["id"], "result": {
                                                "thread": {"id": id, "parentThreadId": parent}
                                            }})
                                            .to_string()
                                            .into(),
                                        ))
                                        .await
                                        .unwrap();
                                    }
                                    continue;
                                }
                                if let Some(error) = transient_error.filter(|_| id == children[0]) {
                                    let error = if error == "missing" {
                                        json!({"code": -32600, "message": format!("thread not loaded: {id}")})
                                    } else {
                                        json!({"code": -32603, "message": "App Server read failed"})
                                    };
                                    wire.send(Message::Text(
                                        json!({"id": request["id"], "error": error})
                                            .to_string()
                                            .into(),
                                    ))
                                    .await
                                    .unwrap();
                                    continue;
                                }
                                let parent =
                                    children.iter().any(|child| child == id).then_some(SESSION);
                                let source = id.starts_with('d').then_some("tui_side_chat");
                                json!({"thread": {"id": id, "parentThreadId": parent, "threadSource": source}})
                            }
                            method => panic!("unexpected request {method}"),
                        };
                        if transient_error.is_some() && request["method"] == "thread/loaded/list" {
                            for _ in 0..40 {
                                wire.send(Message::Text(r#"{"method":"turn/started"}"#.into()))
                                    .await
                                    .unwrap();
                            }
                        }
                        wire.send(Message::Text(
                            json!({"id": request["id"], "result": result})
                                .to_string()
                                .into(),
                        ))
                        .await
                        .unwrap();
                    }
                };
                let client = async {
                    let start = Instant::now();
                    let selection = until(start + Duration::from_millis(150), async {
                        let mut connection = CodexConnection::connect_socket(&path).await.ok()?;
                        connection.initialize().await?;
                        selectable_codex_conversation(&mut connection, None, &mut 19, None).await
                    })
                    .await;
                    assert_eq!(
                        selection.as_ref().and_then(Option::as_deref),
                        selected,
                        "loaded threads: {ids:?}",
                    );
                    assert!(selection.is_some(), "the probe timed out");
                    if ids.len() == 31 {
                        println!("30 Codex children; 10 ms replies: {:?}", start.elapsed());
                    }
                };
                tokio::time::timeout(Duration::from_secs(3), async {
                    tokio::join!(server, client);
                })
                .await
                .unwrap();
            }
        }

        #[tokio::test]
        async fn codex_does_not_send_through_a_socket_bound_at_the_public_alias() {
            // Keep the full alias within macOS's Unix socket path limit.
            let home = tempfile::tempdir_in("/tmp").unwrap();
            assert!(codex_daemon_socket_at(home.path()).await.unwrap().is_none());
            let directory = home.path().join("app-server-control");
            std::fs::create_dir(&directory).unwrap();
            let socket = directory.join("app-server-control.sock");
            let _listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
            assert!(codex_daemon_socket_at(home.path()).await.is_err());
        }

        #[tokio::test]
        async fn codex_uses_stdio_when_a_bound_socket_refuses_connections() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("codex.sock");
            let _bound = crate::delivery::socket_fixture::bind_without_listening(&path);
            let endpoint = CodexQueue {
                executable: queue_fixture(directory.path()),
                socket: Some(path),
                window: None,
            };
            let mut connection = CodexConnection::open(&endpoint).await.unwrap();
            assert!(matches!(connection, CodexConnection::Stdio(_)));
            connection.initialize().await.unwrap();
        }

        #[tokio::test]
        async fn codex_rechecks_private_input_expiry_after_initialization() {
            let (_directory, endpoint, listener) = codex_initialization_fixture();
            let replied = std::cell::Cell::new(false);
            let deadline = Instant::now() + Duration::from_secs(3);
            let client = async {
                let target = TargetId("pane".into());
                let session = SessionId(SESSION.into());
                let request = Submission {
                    target: &target,
                    expected_session: &session,
                    text: "private fixture body",
                    deadline,
                };
                let mut stage = DeadlineStage::Connect;
                let result: Result<codex::QueueReply, NonSubmissionReason> = submit_codex(
                    &endpoint,
                    SESSION,
                    "delivery",
                    (None, false, false),
                    request,
                    (
                        (
                            || replied.get(),
                            Some(InputDeadline {
                                io: deadline,
                                suspend: Duration::MAX,
                            }),
                        ),
                        async || Ok(()),
                        None,
                        (false, std::future::ready(Ok(false))),
                    ),
                    Some(&mut stage),
                )
                .await;
                assert!(matches!(result, Err(NonSubmissionReason::DeadlineExpired)));
                assert!(replied.get());
                assert!(matches!(stage, DeadlineStage::BeforeWrite));
            };
            run_codex_initialization_fixture(deadline.into(), listener, &replied, client)
                .await
                .expect("the client and fake Codex must finish by the submission deadline");
        }

        #[tokio::test]
        async fn codex_gets_one_private_message_or_pointer_over_stdin() {
            let canonical = format!("message:message-write-1a2b3c4d{}", "0".repeat(56));
            for (reference, body, compact, expected) in [
                (
                    "1a2b3c4d",
                    None,
                    false,
                    "azami message read 1a2b3c4d".to_owned(),
                ),
                (
                    "",
                    None,
                    true,
                    format!("azami message read '{canonical}' --team='run:fixture'"),
                ),
                (
                    "1a2b3c4d",
                    Some("small private body".to_owned()),
                    true,
                    "small private body".to_owned(),
                ),
                ("1a2b3c4d", Some("é".repeat(1024)), true, "é".repeat(1024)),
                (
                    "1a2b3c4d",
                    Some("x".repeat(16 * 1024 - 1)),
                    true,
                    "x".repeat(16 * 1024 - 1),
                ),
            ] {
                let directory = tempfile::tempdir().unwrap();
                let program = queue_fixture(directory.path());
                let mut bind = bind_ack();
                if compact {
                    bind.3.extend_from_slice(b"\x10\x01");
                }
                let mut admission = admit();
                if let Some(body) = &body {
                    let (low, high) = (body.len() & 127, body.len() >> 7);
                    admission.3.push(0x1a);
                    if high > 0 {
                        admission.3.extend([
                            u8::try_from(low + 128).unwrap(),
                            u8::try_from(high).unwrap(),
                        ]);
                    } else {
                        admission.3.push(u8::try_from(low).unwrap());
                    }
                    admission.3.extend(body.as_bytes());
                }
                let (worker, server) = connect_fixture_worker(vec![bind, admission]).await;
                let mut offer = offer();
                offer.assignment_id.clear();
                offer.purpose = azami_client::DeliveryPurpose::TeamMessage.into();
                let message = offer.message.get_or_insert_default();
                message.message_id = canonical.clone();
                message.body.clear();
                offer.short_reference = reference.into();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: false,
                    failed_lookups: 0,
                    lookup_delay: Duration::ZERO,
                };
                let catalog = runtime_catalog(Language::Japanese).unwrap();
                for _ in 0..2 {
                    handle_offer_with(
                        &host,
                        &catalog,
                        &worker,
                        &gate,
                        offer.clone(),
                        Duration::from_secs(3),
                        async |_, _| Ok(unpinned_queue(program.clone())),
                    )
                    .await
                    .unwrap();
                }
                let transcript =
                    std::fs::read_to_string(directory.path().join("transcript")).unwrap();
                assert_eq!(transcript.lines().count(), 1);
                let request: serde_json::Value = serde_json::from_str(&transcript).unwrap();
                let text = request["params"]["input"][0]["text"].as_str().unwrap();
                assert_eq!(text.matches(&expected).count(), 1);
                let frame = DeliveryFrame::parse(text).unwrap();
                assert_eq!(
                    frame.delivery_id().len(),
                    if compact { 8 } else { "delivery".len() }
                );
                if compact {
                    assert_eq!(frame.delivery_id(), frame.correlation_token());
                }
                assert_eq!(text.contains("azami message read "), body.is_none());
                assert!(!transcript.contains("assignment body"));
                assert!(!transcript.contains("azami task write"));
                let requests = server.await.unwrap();
                assert_eq!(requests[1], begin_input_request(true));
            }
        }

        #[tokio::test]
        async fn conflicts_refusals_and_changed_targets_leave_codex_input_untouched() {
            let already_bound = (
                "/azami.v1.WorkerService/BindDeliverySession",
                "409 Conflict",
                "application/json",
                br#"{"code":"already_exists","message":"ledger_command_conflict"}"#.to_vec(),
            );
            let denied = (
                "/azami.v1.WorkerService/BeginDeliveryInput",
                "400 Bad Request",
                "application/json",
                br#"{"code":"failed_precondition","message":"delivery_input_already_admitted"}"#
                    .to_vec(),
            );
            let deferral = (
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                b"\x0a\x08deferred".to_vec(),
            );
            let dir = tempfile::tempdir().unwrap();
            let program = queue_fixture(dir.path());

            for (replace, responses) in [
                (false, vec![already_bound]),
                (false, vec![bind_ack(), denied.clone()]),
                (
                    false,
                    vec![
                        bind_ack(),
                        (
                            denied.0,
                            denied.1,
                            denied.2,
                            br#"{"code":"failed_precondition","message":"delivery_invalid_transition"}"#
                                .to_vec(),
                        ),
                    ],
                ),
                (true, vec![bind_ack(), admit(), deferral]),
            ] {
                let (worker, server) = connect_fixture_worker(responses).await;
                let offer = offer();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: replace,
                    failed_lookups: 0,
                    lookup_delay: Duration::ZERO,
                };
                handle_offer_with(
                    &host,
                    &runtime_catalog(Language::English).unwrap(),
                    &worker,
                    &gate,
                    offer,
                    Duration::from_secs(3),
                    async |_, _| Ok(unpinned_queue(program.clone())),
                )
                .await
                .unwrap();
                assert_eq!(
                    host.changes.load(Ordering::Relaxed),
                    if replace { 2 } else { 1 }
                );
                server.await.unwrap();
            }
            assert!(!dir.path().join("transcript").exists());
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn claude_receives_the_whole_private_body() {
            use tokio::{
                io::{AsyncBufReadExt as _, BufReader},
                net::UnixListener,
            };

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("peer.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let mut bind = bind_ack();
            bind.3.extend([0x10, 1]);
            let mut admission = admit();
            // A full-size body also exceeds the default macOS socket buffer.
            let body = "x".repeat(16 * 1024 - 1);
            append_fixture_field(&mut admission.3, 0x1a, body.as_bytes());
            let (worker, server) =
                connect_fixture_worker(vec![bind, admission, receipt_ack()]).await;

            let mut offer = offer();
            offer.assignment_id.clear();
            offer.purpose = DeliveryPurpose::TeamMessage.into();
            offer.short_reference = "1a2b3c4d".into();
            let message = offer.message.get_or_insert_default();
            message.message_id = format!("message:message-write-1a2b3c4d{}", "0".repeat(56));
            message.body.clear();
            let team = offer.run_id.clone();
            message.source_team_id.clone_from(&team);
            message.source_team_name = "source-team".into();
            let sender = format!("member-01234567{}", "a".repeat(56));
            message.source_member_id.clone_from(&sender);
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "claude-code",
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
                socket: Some(NativeSocket {
                    path,
                    process_id: std::process::id(),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: TargetId("pane".into()),
                        binding: SessionId(BINDING.into()),
                        agent_label: "claude-code".into(),
                        id: SESSION.into(),
                    },
                }),
            };
            let received = tokio::spawn(async move {
                let (peer, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(peer);
                let mut bytes = Vec::new();
                // Drain the frame concurrently so a full-size body can finish writing.
                reader.read_until(b'\n', &mut bytes).await.unwrap();
                (reader, bytes)
            });
            handle_offer_with(
                &host,
                &runtime_catalog(Language::English).unwrap(),
                &worker,
                &gate,
                offer,
                Duration::from_secs(3),
                async |_, _| panic!("Claude cannot select the queue"),
            )
            .await
            .unwrap();
            let requests = server.await.unwrap();
            assert_eq!(requests[1], begin_input_request(true));
            let (reader, mut bytes) = received.await.unwrap();
            bytes.extend_from_slice(reader.buffer());
            bytes.extend(buffered_input(reader.into_inner().into_std().unwrap()));
            let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(wire["session_id"], SESSION);
            let text = wire["message"]["content"]
                .as_str()
                .unwrap()
                .strip_prefix(CLAUDE_MESSAGE_PREFIX)
                .unwrap()
                .strip_suffix(CLAUDE_MESSAGE_SUFFIX)
                .unwrap();
            let receipt = DeliveryFrame::reference(text).unwrap();
            assert_eq!(receipt.len(), 8);
            assert!(receipt.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert_eq!(
                text,
                format!(
                    "source-team/member-01234567…
azami message write member id='{sender}'
{body}

[azami-delivery:v3 {receipt}]"
                )
            );
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn claude_notice_records_observation_timeout_after_admission() {
            use tokio::net::UnixListener;

            let mut offer = offer();
            offer.assignment_id.clear();
            offer.purpose = DeliveryPurpose::TeamMessage.into();
            let target = TargetId("pane".into());
            let binding = SessionId(BINDING.into());
            let identity = NativeSessionIdentity {
                target: target.clone(),
                binding: binding.clone(),
                id: SESSION.into(),
                agent_label: "claude-code".into(),
            };
            for first_observation in [true, false] {
                for times_out in [true, false] {
                    let directory = tempfile::tempdir_in("/tmp").unwrap();
                    let path = directory.path().join("peer.sock");
                    let listener = UnixListener::bind(&path).unwrap();
                    let socket = NativeSocket {
                        path,
                        process_id: std::process::id(),
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        process_generation: std::num::NonZeroU64::MIN,
                        #[cfg(target_os = "macos")]
                        identity: identity.clone(),
                    };
                    let host = Host {
                        agent: "claude-code",
                        socket: Some(socket.clone()),
                        changes: AtomicUsize::new(0),
                        replace_after_selection: false,
                        failed_lookups: usize::from(first_observation && !times_out),
                        lookup_delay: if first_observation && times_out {
                            Duration::from_secs(60)
                        } else {
                            Duration::ZERO
                        },
                    };
                    let observer = TransientHost {
                        host: &host,
                        socket_checks: AtomicUsize::new(0),
                        failed_socket_checks: usize::from(!first_observation),
                        failure: (!times_out)
                            .then_some(NativeRouteRejection::ObservationUnavailable),
                    };
                    let selected = SelectedInput {
                        deadline_stage: OnceLock::new(),
                        offer: &offer,
                        host: &observer,
                        identity: identity.clone(),
                        endpoint: Endpoint::Claude(socket),
                    };
                    let (worker, server) =
                        connect_fixture_worker(vec![admit(), deferral_ack()]).await;
                    let permit = worker
                        .begin_delivery_input("delivery", BINDING, "bind")
                        .await
                        .unwrap();
                    let disposition = route_delivery(
                        &DeliveryInputGate::for_offer(&offer, "generation"),
                        &selected,
                        NativeRoute::SessionSocket,
                        Submission {
                            target: &target,
                            expected_session: &binding,
                            text: "Private Message · fixture/member",
                            deadline: Instant::now() + Duration::from_secs(1),
                        },
                        std::future::ready(Ok(permit)),
                    )
                    .await
                    .unwrap()
                    .unwrap();
                    let (reason, wire_reason) = if times_out {
                        (DeferralReason::DeadlineExpired, 1)
                    } else {
                        (DeferralReason::Unavailable, 4)
                    };
                    assert_eq!(
                        disposition,
                        DeliveryDisposition::Deferred {
                            route: NativeRoute::SessionSocket,
                            reason,
                            delivery_id: "delivery".into(),
                            admission_event_id: Some("admission".into()),
                        }
                    );
                    if first_observation {
                        assert_eq!(
                            listener.into_std().unwrap().accept().unwrap_err().kind(),
                            std::io::ErrorKind::WouldBlock
                        );
                    } else {
                        let (peer, _) =
                            tokio::time::timeout(Duration::from_secs(1), listener.accept())
                                .await
                                .unwrap()
                                .unwrap();
                        assert!(buffered_input(peer.into_std().unwrap()).is_empty());
                    }
                    assert_eq!(
                        disposition.persist_deferral(&worker).await,
                        Ok(Some("deferred".into()))
                    );
                    let requests = server.await.unwrap();
                    assert_eq!(requests[0], begin_input_request(false));
                    let mut detail = b"\x20\x03\x2a\x09admission\x32\x04\x08\x02\x10".to_vec();
                    detail.push(wire_reason);
                    assert_eq!(requests[1], delivery_deferral_request(&detail));
                }
            }
        }

        #[cfg(target_os = "linux")]
        #[tokio::test]
        async fn linux_claude_socket_deadline_is_distinct_from_a_connection_failure() {
            let offer = offer();
            let identity = NativeSessionIdentity {
                target: TargetId("pane".into()),
                binding: SessionId(BINDING.into()),
                id: SESSION.into(),
                agent_label: "claude-code".into(),
            };
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let socket = NativeSocket {
                path: directory.path().join("missing.sock"),
                process_id: std::process::id(),
                process_generation: std::num::NonZeroU64::MIN,
            };
            let host = Host {
                agent: "claude-code",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            for (budget, expected) in [
                (
                    Duration::ZERO,
                    SubmissionOutcome::DefinitiveNonSubmission(
                        NonSubmissionReason::DeadlineExpired,
                    ),
                ),
                (Duration::from_secs(1), SubmissionOutcome::Unavailable),
            ] {
                let outcome = submit_claude(
                    &offer,
                    &host,
                    &socket,
                    &identity,
                    Submission {
                        target: &identity.target,
                        expected_session: &identity.binding,
                        text: "fixture",
                        deadline: Instant::now() + budget,
                    },
                    InputDeadline {
                        io: Instant::now() + budget,
                        suspend: Duration::MAX,
                    },
                    &mut DeadlineStage::Initialize,
                )
                .await;
                assert_eq!(outcome, expected);
                assert_eq!(host.changes.load(Ordering::Relaxed), 0);
            }
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn expired_claude_notice_admission_reports_not_sent_without_opening_the_socket() {
            use tokio::net::UnixListener;

            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("peer.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let mut admission = admit();
            // Model a body-free notice with at most 10 ms left of its lease.
            admission.3 = b"\x10\x0a\x0a\x09admission".to_vec();
            let (worker, server) = connect_fixture_worker(vec![admission, deferral_ack()]).await;

            let mut offer = offer();
            offer.assignment_id.clear();
            offer.purpose = DeliveryPurpose::TeamMessage.into();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let target = TargetId("pane".into());
            let binding = SessionId(BINDING.into());
            let identity = NativeSessionIdentity {
                target: target.clone(),
                binding: binding.clone(),
                id: SESSION.into(),
                agent_label: "claude-code".into(),
            };
            let socket = NativeSocket {
                path,
                process_id: std::process::id(),
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                process_generation: std::num::NonZeroU64::MIN,
                #[cfg(target_os = "macos")]
                identity: identity.clone(),
            };
            let host = Host {
                agent: "claude-code",
                socket: Some(socket.clone()),
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let native = SelectedInput {
                deadline_stage: OnceLock::new(),
                offer: &offer,
                host: &host,
                identity,
                endpoint: Endpoint::Claude(socket),
            };
            let attempt_deadline = Instant::now() + Duration::from_secs(3);
            let disposition = route_delivery(
                &gate,
                &native,
                NativeRoute::SessionSocket,
                Submission {
                    target: &target,
                    expected_session: &binding,
                    text: "Private Message · fixture/member",
                    deadline: attempt_deadline,
                },
                async {
                    let permit = worker
                        .begin_delivery_input("delivery", BINDING, "bind")
                        .await?;
                    // Hold the acknowledged permit until the notice deadline has
                    // passed while the Worker's overall attempt can still run.
                    let expiry = permit
                        .deadline_for("delivery", BINDING, "generation")
                        .unwrap();
                    tokio::time::sleep_until(expiry.into()).await;
                    assert!(permit.is_expired());
                    assert!(Instant::now() < attempt_deadline);
                    Ok(permit)
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(
                disposition,
                DeliveryDisposition::Deferred {
                    route: NativeRoute::SessionSocket,
                    reason: DeferralReason::DeadlineExpired,
                    delivery_id: "delivery".into(),
                    admission_event_id: Some("admission".into()),
                }
            );
            assert_eq!(
                listener.into_std().unwrap().accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            assert_eq!(
                disposition.persist_deferral(&worker).await,
                Ok(Some("deferred".into()))
            );
            let requests = server.await.unwrap();
            assert_eq!(requests[0], begin_input_request(false));
            assert_eq!(
                requests[1],
                delivery_deferral_request(b"\x20\x03\x2a\x09admission\x32\x04\x08\x02\x10\x01")
            );
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn claude_records_one_worker_receipt_after_a_complete_socket_write() {
            claude_socket_receipt(false).await;
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[tokio::test]
        async fn claude_replays_only_the_receipt_after_a_lost_connection() {
            claude_socket_receipt(true).await;
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        async fn claude_socket_receipt(disconnect: bool) {
            use buffa::Message as _;
            use tokio::net::UnixListener;

            let dir = tempfile::tempdir_in("/tmp").unwrap();
            let path = dir.path().join("peer.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let mut replies = vec![bind_ack(), admit()];
            if disconnect {
                let (path, _, content_type, _) = receipt_ack();
                let close = || (path, "disconnect", content_type, Vec::new());
                replies.extend([close(), close()]);
            } else {
                replies.push(receipt_ack());
            }
            let (worker, server) = connect_fixture_worker(replies).await;
            let offer = offer();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "claude-code",
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
                socket: Some(NativeSocket {
                    path,
                    process_id: std::process::id(),
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    process_generation: std::num::NonZeroU64::MIN,
                    #[cfg(target_os = "macos")]
                    identity: NativeSessionIdentity {
                        target: TargetId("pane".into()),
                        binding: SessionId(BINDING.into()),
                        agent_label: "claude-code".into(),
                        id: SESSION.into(),
                    },
                }),
            };
            #[cfg(target_os = "macos")]
            let host = TransientHost {
                host: &host,
                socket_checks: AtomicUsize::new(0),
                failed_socket_checks: 1,
                failure: Some(NativeRouteRejection::ForegroundCountMismatch),
            };
            let catalog = runtime_catalog(Language::Japanese).unwrap();
            let deliver = async || {
                handle_offer_with(
                    &host,
                    &catalog,
                    &worker,
                    &gate,
                    offer.clone(),
                    Duration::from_secs(3),
                    async |_, _| panic!("Claude cannot select the queue"),
                )
                .await
            };
            let result = deliver().await;
            if disconnect {
                assert_eq!(result, Err(ClientError::Unavailable));
            } else {
                assert_eq!(result, Ok(()));
            }
            assert_eq!(deliver().await, Ok(()));
            let (socket, _) = tokio::time::timeout(Duration::from_secs(1), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let bytes = buffered_input(socket.into_std().unwrap());
            let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(wire["session_id"], SESSION);
            let body = wire["message"]["content"]
                .as_str()
                .unwrap()
                .strip_prefix(CLAUDE_MESSAGE_PREFIX)
                .unwrap()
                .strip_suffix(CLAUDE_MESSAGE_SUFFIX)
                .unwrap();
            let frame = DeliveryFrame::parse(body).unwrap();
            assert_eq!(frame.delivery_id(), "delivery");
            assert!(body.contains("[azami-delivery:v2 "));
            assert_eq!(frame.correlation_token().len(), 22);
            assert!(body.starts_with(
                "Task assignment:fixture · run:fixture/reviewer\n報告（標準入力）: azami task write --team='run:fixture' 'assignment:fixture' --kind result\n作業範囲と受け入れ条件: azami task list --team='run:fixture' --json\n途中の報告は result を progress に替え、進められる作業は同じターンで続けてください。\nすべての受け入れ条件を満たしたら Result を送ってください。\n合図や返事がないと進められないとき、または Result を送ったときは、ターンを終えてください。合図、返事、次の Task は sleep や見回りをせず、届くのを待ってください。\n"
            ), "unexpected Claude delivery header");
            assert!(
                body.split_once("\n\n")
                    .unwrap()
                    .1
                    .starts_with("assignment body\n\n")
            );
            let requests = server.await.unwrap();
            assert_eq!(requests.len(), if disconnect { 4 } else { 3 });
            let decode =
                |bytes: &[u8]| RecordDeliveryReceiptRequest::decode_from_slice(bytes).unwrap();
            let request = decode(&requests[2]);
            if disconnect {
                assert_eq!(decode(&requests[3]), request);
                let (replacement, server) = connect_delayed_fixture_worker_in_generation(
                    vec![receipt_ack()],
                    FIXTURE_DELIVERY_CAPABILITIES,
                    |_| Duration::ZERO,
                    "replacement",
                )
                .await;
                gate.worker_receipt.submit(&replacement).await.unwrap();
                let [replayed]: [Vec<u8>; 1] = server.await.unwrap().try_into().unwrap();
                let mut replayed = decode(&replayed);
                assert_eq!(replayed.connection_generation, Some("replacement".into()));
                replayed
                    .connection_generation
                    .clone_from(&request.connection_generation);
                assert_eq!(replayed, request);
            }
            let listener = listener.into_std().unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock,
                "the completed offers must have opened only one connection"
            );
            assert_eq!(request.command_id, "worker-received:delivery");
            assert!(request.hook_evidence.as_option().is_none());
            let receipt = request.receipt.as_option().unwrap();
            assert_eq!(receipt.delivery_id, "delivery");
            assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::Received));
            assert_eq!(receipt.source.as_known(), Some(ReceiptSource::Worker));
        }

        #[tokio::test]
        async fn unavailable_snapshot_defers_without_requesting_input() {
            for (failed_lookups, lookup_delay) in
                [(1, Duration::ZERO), (0, Duration::from_secs(60))]
            {
                let (worker, server) = connect_fixture_worker(vec![(
                    "/azami.v1.WorkerService/ReportDeliveryDeferral",
                    "200 OK",
                    "application/proto",
                    b"\x0a\x08deferred".to_vec(),
                )])
                .await;
                let offer = offer();
                let gate = DeliveryInputGate::for_offer(&offer, "generation");
                let host = Host {
                    agent: "codex",
                    socket: None,
                    changes: AtomicUsize::new(0),
                    replace_after_selection: false,
                    failed_lookups,
                    lookup_delay,
                };
                handle_offer_with(
                    &host,
                    &runtime_catalog(Language::English).unwrap(),
                    &worker,
                    &gate,
                    offer,
                    Duration::from_millis(100),
                    async |_, _| panic!("the unverified snapshot cannot select a route"),
                )
                .await
                .unwrap();
                tokio::time::timeout(Duration::from_secs(3), server)
                    .await
                    .expect("observation failure must report a deferral")
                    .unwrap();
            }
        }

        #[cfg(target_os = "macos")]
        #[tokio::test]
        async fn persistent_foreground_mismatch_defers_once_without_requesting_input() {
            let (worker, server) = connect_fixture_worker(vec![(
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                b"\x0a\x08deferred".to_vec(),
            )])
            .await;
            let offer = offer();
            let gate = DeliveryInputGate::for_offer(&offer, "generation");
            let host = Host {
                agent: "claude-code",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let host = TransientHost {
                host: &host,
                socket_checks: AtomicUsize::new(0),
                failed_socket_checks: usize::MAX,
                failure: Some(NativeRouteRejection::ForegroundCountMismatch),
            };
            handle_offer_with(
                &host,
                &runtime_catalog(Language::English).unwrap(),
                &worker,
                &gate,
                offer,
                Duration::from_millis(500),
                async |_, _| panic!("Claude cannot select the queue"),
            )
            .await
            .unwrap();
            assert!(host.socket_checks.load(Ordering::Relaxed) > 1);
            server.await.unwrap();
        }

        #[tokio::test]
        async fn hook_receipt_rechecks_a_temporarily_unavailable_session() {
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 1,
                lookup_delay: Duration::ZERO,
            };
            assert!(
                validate_hook_receipt(&host, observed_receipt())
                    .await
                    .is_some()
            );
            assert_eq!(host.changes.load(Ordering::Relaxed), 2);
        }

        #[tokio::test(start_paused = true)]
        async fn hook_receipt_uses_the_configured_budget_for_a_slow_observation() {
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::from_millis(1_500),
            };
            let request = observed_receipt();
            assert!(
                validate_hook_receipt_with_budget(Some(&host), request, Duration::from_secs(2))
                    .await
                    .is_ok()
            );
            assert_eq!(host.changes.load(Ordering::Relaxed), 1);
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        #[test]
        fn hook_receipt_waits_for_classification_into_the_observation_retry_window() {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(true)
                .max_blocking_threads(1)
                .build()
                .unwrap()
                .block_on(async {
                    let (release, blocked) = tokio::sync::oneshot::channel::<()>();
                    let blocker = tokio::task::spawn_blocking(move || blocked.blocking_recv());
                    let host = Host {
                        agent: "codex",
                        socket: None,
                        changes: AtomicUsize::new(0),
                        replace_after_selection: false,
                        failed_lookups: 0,
                        lookup_delay: Duration::ZERO,
                    };
                    let receipt = validate_hook_receipt_from_peer(
                        Some(&host),
                        observed_receipt(),
                        Duration::from_millis(500),
                        Some(crate::SYNTHETIC_PID),
                    );
                    tokio::pin!(receipt);
                    assert!(futures_util::poll!(&mut receipt).is_pending());
                    tokio::time::advance(Duration::from_millis(300)).await;
                    tokio::task::yield_now().await;
                    assert!(
                        futures_util::poll!(&mut receipt).is_pending(),
                        "the first observation deadline must not discard caller classification"
                    );
                    release.send(()).unwrap();
                    assert!(receipt.await.is_ok());
                    assert_eq!(host.changes.load(Ordering::Relaxed), 1);
                    blocker.await.unwrap().unwrap();
                });
        }

        #[tokio::test]
        async fn hook_receipt_returns_unavailable_without_a_matching_observation_source() {
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 2,
                lookup_delay: Duration::ZERO,
            };
            let budget = Duration::from_secs(1);
            assert!(matches!(
                validate_hook_receipt_with_budget(Some(&host), observed_receipt(), budget).await,
                Err(HookReceiptValidationError::ObservationUnavailable)
            ));
            assert_eq!(host.changes.load(Ordering::Relaxed), 2);
            assert!(matches!(
                validate_hook_receipt_with_budget(None, observed_receipt(), budget).await,
                Err(HookReceiptValidationError::ObservationUnavailable)
            ));
        }

        fn observed_receipt() -> RecordDeliveryReceiptRequest {
            RecordDeliveryReceiptRequest {
                hook_evidence: DeliveryHookEvidence {
                    session_id: SESSION.into(),
                    token_digest: vec![7; 32],
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
        }

        #[tokio::test]
        async fn hook_identity_preserves_only_an_exact_observed_session() {
            let host = Host {
                agent: "codex",
                socket: None,
                changes: AtomicUsize::new(0),
                replace_after_selection: false,
                failed_lookups: 0,
                lookup_delay: Duration::ZERO,
            };
            let request = |id: &str| RecordDeliveryReceiptRequest {
                hook_evidence: DeliveryHookEvidence {
                    session_id: id.into(),
                    token_digest: vec![7; 32],
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            assert!(matches!(
                validate_hook_receipt_with_budget(
                    Some(&host),
                    request("replacement"),
                    Duration::from_millis(250),
                )
                .await,
                Err(HookReceiptValidationError::SessionMissing)
            ));
            assert_eq!(host.changes.load(Ordering::Relaxed), 1);
            assert!(
                validate_hook_receipt(&host, request(BINDING))
                    .await
                    .is_none()
            );
            let request = validate_hook_receipt(&host, request(SESSION))
                .await
                .unwrap();
            let evidence = request.hook_evidence.as_option().unwrap();
            assert_eq!(evidence.session_id, SESSION);
            assert_eq!(evidence.token_digest, vec![7; 32]);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::{Duration, Instant};

    use azami_plugin::{SessionId, TargetId};

    use super::*;

    #[test]
    fn reportable_deferrals_keep_the_same_command_on_retry() {
        let offer = Delivery {
            action: DeliveryAction::FencedHandOff.into(),
            delivery_id: "delivery-1".into(),
            expected_session_id: "session-1".into(),
            ..Default::default()
        };
        for (local, wire) in [
            (
                OfferDeferralReason::NoEligibleRoute,
                DeliveryDeferralReason::NoEligibleNativeRoute,
            ),
            (
                OfferDeferralReason::ObservationUnavailable,
                DeliveryDeferralReason::ObservationUnavailable,
            ),
            (
                OfferDeferralReason::BindingChanged,
                DeliveryDeferralReason::BindingChanged,
            ),
            (
                OfferDeferralReason::AtCapacity,
                DeliveryDeferralReason::WorkerAtCapacity,
            ),
        ] {
            let first = deferral_request(offer.clone(), local).unwrap();
            let repeated = deferral_request(offer.clone(), local).unwrap();
            assert_eq!(first.command_id, "worker-deferred:delivery-1");
            assert_eq!(repeated, first);
            assert_eq!(first.delivery_id, "delivery-1");
            assert_eq!(first.reason.as_known(), Some(wire));
        }
    }

    #[test]
    fn deferral_rejects_an_offer_without_an_expected_session_or_handoff_action() {
        let mut offer = Delivery {
            action: DeliveryAction::FencedHandOff.into(),
            ..Default::default()
        };
        assert!(matches!(
            deferral_request(offer.clone(), OfferDeferralReason::NoEligibleRoute),
            Err(ClientError::ProtocolIncompatible)
        ));

        offer.expected_session_id = "session-1".into();
        offer.action = DeliveryAction::Reconcile.into();
        assert!(matches!(
            deferral_request(offer, OfferDeferralReason::NoEligibleRoute),
            Err(ClientError::ProtocolIncompatible)
        ));
    }

    struct NoInput;

    impl NativeDelivery for NoInput {
        fn submit<'a>(
            &'a self,
            _: NativeRoute,
            _: Submission<'a>,
            _: &'a DeliveryInputPermit,
        ) -> HostFuture<'a, SubmissionOutcome> {
            panic!("an admission refusal must prevent any adapter call")
        }
    }

    fn handoff_gate() -> DeliveryInputGate {
        DeliveryInputGate::for_offer(
            &Delivery {
                delivery_id: "delivery".into(),
                action: DeliveryAction::FencedHandOff.into(),
                ..Delivery::default()
            },
            "generation",
        )
    }

    #[tokio::test]
    async fn evidence_only_and_unspecified_offers_never_request_admission_or_input() {
        for action in [DeliveryAction::Reconcile.into(), Delivery::default().action] {
            let gate = DeliveryInputGate::for_offer(
                &Delivery {
                    delivery_id: "delivery".into(),
                    action,
                    ..Delivery::default()
                },
                "generation",
            );
            let result = route_delivery(
                &gate,
                &NoInput,
                NativeRoute::SessionQueue,
                Submission {
                    target: &TargetId("pane".into()),
                    expected_session: &SessionId("session".into()),
                    text: "text",
                    deadline: Instant::now() + Duration::from_secs(5),
                },
                async { panic!("evidence-only offer must not request an input permit") },
            )
            .await;

            assert_eq!(result, Ok(None));
        }
    }

    #[tokio::test]
    async fn a_lost_begin_response_consumes_the_local_admission_attempt() {
        let gate = handoff_gate();
        let target = TargetId("pane".into());
        let session = SessionId("session".into());
        let submission = || Submission {
            target: &target,
            expected_session: &session,
            text: "text",
            deadline: Instant::now() + Duration::from_secs(5),
        };
        let lost = route_delivery(
            &gate,
            &NoInput,
            NativeRoute::SessionQueue,
            submission(),
            async { Err(ClientError::OutcomeUnknown) },
        )
        .await;
        assert_eq!(lost, Err(ClientError::OutcomeUnknown));
        let retry = route_delivery(
            &gate,
            &NoInput,
            NativeRoute::SessionQueue,
            submission(),
            async { panic!("an unknown result requires reconciliation") },
        )
        .await;
        assert_eq!(retry, Ok(None));
    }

    #[tokio::test]
    async fn an_expired_route_never_requests_an_admission() {
        let gate = handoff_gate();
        let outcome = route_delivery(
            &gate,
            &NoInput,
            NativeRoute::SessionQueue,
            Submission {
                target: &TargetId("pane".into()),
                expected_session: &SessionId("session".into()),
                text: "text",
                deadline: Instant::now(),
            },
            async { panic!("an expired request must not consume an admission") },
        )
        .await;
        assert_eq!(
            outcome,
            Ok(Some(DeliveryDisposition::Deferred {
                route: NativeRoute::SessionQueue,
                reason: DeferralReason::DeadlineExpired,
                delivery_id: "delivery".into(),
                admission_event_id: None,
            })),
        );
    }

    pub(crate) fn append_fixture_field(message: &mut Vec<u8>, tag: u8, value: &[u8]) {
        message.push(tag);
        let mut length = value.len();
        while length >= 128 {
            message.push((length as u8 & 0x7f) | 0x80);
            length >>= 7;
        }
        message.push(length as u8);
        message.extend(value);
    }

    pub(crate) const FIXTURE_OWNED_MESSAGE_CAPABILITY: &str = "worker.owned-message-delivery";

    pub(crate) const FIXTURE_DELIVERY_CAPABILITIES: &[&str] = &[
        "worker.connection-generation",
        "worker.delivery-receipts",
        "worker.delivery-offers",
        "worker.delivery-input",
        "worker.delivery-reoffer",
        "worker.delivery_recovery",
    ];

    pub(crate) async fn connect_fixture_worker(
        responses: Vec<(&'static str, &'static str, &'static str, Vec<u8>)>,
    ) -> (ConnectedWorker, tokio::task::JoinHandle<Vec<Vec<u8>>>) {
        connect_fixture_worker_with_capabilities(responses, FIXTURE_DELIVERY_CAPABILITIES).await
    }

    pub(crate) async fn connect_fixture_worker_with_capabilities(
        responses: Vec<(&'static str, &'static str, &'static str, Vec<u8>)>,
        capabilities: &[&str],
    ) -> (ConnectedWorker, tokio::task::JoinHandle<Vec<Vec<u8>>>) {
        connect_delayed_fixture_worker(responses, capabilities, |_| Duration::ZERO).await
    }

    pub(crate) async fn connect_delayed_fixture_worker(
        responses: Vec<(&'static str, &'static str, &'static str, Vec<u8>)>,
        capabilities: &[&str],
        reply_delay: impl Fn(&str) -> Duration + Send + 'static,
    ) -> (ConnectedWorker, tokio::task::JoinHandle<Vec<Vec<u8>>>) {
        connect_delayed_fixture_worker_in_generation(
            responses,
            capabilities,
            reply_delay,
            "generation",
        )
        .await
    }

    pub(super) async fn connect_delayed_fixture_worker_in_generation(
        responses: Vec<(&'static str, &'static str, &'static str, Vec<u8>)>,
        capabilities: &[&str],
        reply_delay: impl Fn(&str) -> Duration + Send + 'static,
        generation: &str,
    ) -> (ConnectedWorker, tokio::task::JoinHandle<Vec<Vec<u8>>>) {
        connect_fixture_worker_with_reply_gate(
            responses,
            capabilities,
            reply_delay,
            generation,
            |_| async {},
            3_000,
        )
        .await
    }

    pub(crate) async fn connect_fixture_worker_with_reply_gate<
        F: std::future::Future<Output = ()> + Send,
    >(
        responses: Vec<(&'static str, &'static str, &'static str, Vec<u8>)>,
        capabilities: &[&str],
        reply_delay: impl Fn(&str) -> Duration + Send + 'static,
        generation: &str,
        before_reply: impl Fn(usize) -> F + Send + 'static,
        unary_deadline_ms: u64,
    ) -> (ConnectedWorker, tokio::task::JoinHandle<Vec<Vec<u8>>>) {
        use std::io::{BufRead, BufReader, Read, Write};

        // A loopback Connect fixture returns real protobuf ACKs without
        // exposing a constructor for permits in the client API.
        let mut peer = vec![0x08, 1, 0x10, 1];
        for capability in capabilities {
            append_fixture_field(&mut peer, 0x1a, capability.as_bytes());
        }
        let mut handshake = vec![0x10, 1];
        append_fixture_field(&mut handshake, 0x0a, &peer);
        let mut connection = Vec::new();
        append_fixture_field(&mut connection, 0x0a, b"node");
        append_fixture_field(&mut connection, 0x12, generation.as_bytes());
        append_fixture_field(&mut handshake, 0x22, &connection);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let handshake = (
                "/azami.v1.HandshakeService/Handshake",
                "200 OK",
                "application/proto",
                handshake,
            );
            let mut bodies = Vec::new();
            for (index, (path, status, content_type, body)) in
                std::iter::once(handshake).chain(responses).enumerate()
            {
                let (stream, _) = listener.accept().await.unwrap();
                let delay = reply_delay(path);
                let (mut request, request_body) = tokio::task::spawn_blocking(move || {
                    let stream = stream.into_std().unwrap();
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut request = BufReader::new(stream);
                    let mut line = String::new();
                    request.read_line(&mut line).unwrap();
                    assert_eq!(line.trim_end(), format!("POST {path} HTTP/1.1"));
                    let mut content_length = 0;
                    loop {
                        line.clear();
                        request.read_line(&mut line).unwrap();
                        if line.trim_end().is_empty() {
                            break;
                        }
                        if let Some((header, value)) = line.split_once(':')
                            && header.eq_ignore_ascii_case("content-length")
                        {
                            content_length = value.trim().parse().unwrap();
                        }
                    }
                    let mut request_body = vec![0; content_length];
                    request.read_exact(&mut request_body).unwrap();
                    (request, request_body)
                })
                .await
                .unwrap();
                before_reply(index).await;
                tokio::task::spawn_blocking(move || {
                    if status == "disconnect" {
                        return;
                    }
                    if status.is_empty() {
                        let _ = request.read(&mut [0]);
                        return;
                    }
                    let mut stream = request.into_inner();
                    if !delay.is_zero() {
                        std::thread::sleep(delay);
                    }
                    write!(
                        stream,
                        "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    )
                    .unwrap();
                    stream.write_all(&body).unwrap();
                })
                .await
                .unwrap();
                if index != 0 {
                    bodies.push(request_body);
                }
            }
            bodies
        });

        let client = azami_client::Client::new(
            &origin,
            unary_deadline_ms,
            azami_client::Credential::Worker("fixture-worker".into()),
        )
        .unwrap()
        .with_delivery_offers();
        let direct = capabilities.contains(&azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY);
        let client = if direct {
            client.with_direct_delivery()
        } else {
            client
        };
        let owned_messages = capabilities.contains(&FIXTURE_OWNED_MESSAGE_CAPABILITY);
        let worker = client
            .with_owned_observations(owned_messages)
            .with_owned_message_delivery(owned_messages)
            .connect_input_worker(Default::default(), direct)
            .await
            .unwrap();
        (worker, server)
    }

    // Obtaining a real Begin permit requires the native suspend-aware clock,
    // even though the selected adapter itself is a fake.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test]
    async fn an_acknowledged_admission_calls_only_the_selected_adapter_once() {
        use std::sync::atomic::AtomicUsize;

        struct RecordingAdapter(AtomicUsize);

        impl NativeDelivery for RecordingAdapter {
            fn submit<'a>(
                &'a self,
                route: NativeRoute,
                request: Submission<'a>,
                _: &'a DeliveryInputPermit,
            ) -> HostFuture<'a, SubmissionOutcome> {
                assert_eq!(route, NativeRoute::SessionSocket);
                assert_eq!(request.expected_session.0, "session");
                assert!(Instant::now() < request.deadline);
                self.0.fetch_add(1, Ordering::Relaxed);
                Box::pin(std::future::ready(SubmissionOutcome::Unavailable))
            }
        }

        let mut admission = vec![0x10, 0x88, 0x27]; // validity_ms = 5000
        append_fixture_field(&mut admission, 0x0a, b"admission");
        let (worker, server) = connect_fixture_worker(vec![(
            "/azami.v1.WorkerService/BeginDeliveryInput",
            "200 OK",
            "application/proto",
            admission,
        )])
        .await;
        let gate = handoff_gate();
        let adapter = RecordingAdapter(AtomicUsize::new(0));
        let target = TargetId("pane".into());
        let session = SessionId("session".into());
        let submit = || Submission {
            target: &target,
            expected_session: &session,
            text: "text",
            deadline: Instant::now() + Duration::from_secs(5),
        };
        let disposition = route_delivery(
            &gate,
            &adapter,
            NativeRoute::SessionSocket,
            submit(),
            worker.begin_delivery_input("delivery", "session", "bind"),
        )
        .await
        .unwrap();
        assert_eq!(
            disposition,
            Some(DeliveryDisposition::Deferred {
                route: NativeRoute::SessionSocket,
                delivery_id: "delivery".into(),
                admission_event_id: Some("admission".into()),
                reason: DeferralReason::Unavailable,
            }),
        );
        let retry = route_delivery(
            &gate,
            &adapter,
            NativeRoute::SessionQueue,
            submit(),
            async { panic!("a consumed gate cannot request admission again") },
        )
        .await
        .unwrap();
        assert!(retry.is_none());
        assert_eq!(adapter.0.load(Ordering::Relaxed), 1);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn capacity_deferral_keeps_the_connection_on_a_delivery_refusal() {
        let ack = || {
            (
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                b"\x0a\x08deferred".to_vec(),
            )
        };
        let (worker, server) = connect_fixture_worker(
            std::iter::once(ack())
                .chain(
                    [
                        "run_ended",
                        "worker_delivery_connection_expired",
                        "ledger_event_kind_unavailable",
                    ]
                    .map(|code| {
                        let body =
                            format!(r#"{{"code":"failed_precondition","message":"{code}"}}"#);
                        (
                            "/azami.v1.WorkerService/ReportDeliveryDeferral",
                            "400 Bad Request",
                            "application/json",
                            body.into_bytes(),
                        )
                    }),
                )
                .chain(std::iter::once(ack()))
                .collect(),
        )
        .await;
        let offer = || Delivery {
            action: DeliveryAction::FencedHandOff.into(),
            delivery_id: "overflow".into(),
            expected_session_id: "session".into(),
            ..Delivery::default()
        };

        assert_eq!(defer_capacity_offer(&worker, offer()).await, Ok(()));
        assert_eq!(defer_capacity_offer(&worker, offer()).await, Ok(()));
        let expired = defer_capacity_offer(&worker, offer()).await.unwrap_err();
        assert_eq!(expired.code(), "worker_delivery_connection_expired");
        assert_eq!(defer_capacity_offer(&worker, offer()).await, Ok(()));
        assert_eq!(defer_capacity_offer(&worker, offer()).await, Ok(()));
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 5);
        assert!(requests.iter().all(|request| request == &requests[0]));
    }

    // Confirmed non-submission requires the input capability, unlike a
    // capacity report made before admission.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[tokio::test]
    async fn delivery_local_non_submission_refusal_keeps_the_connection() {
        let (worker, server) = connect_fixture_worker(vec![(
            "/azami.v1.WorkerService/ReportDeliveryDeferral",
            "400 Bad Request",
            "application/json",
            br#"{"code":"failed_precondition","message":"delivery_outcome_recorded"}"#.to_vec(),
        )])
        .await;
        let deadline = DeliveryDisposition::Deferred {
            route: NativeRoute::SessionQueue,
            reason: DeferralReason::DeadlineExpired,
            delivery_id: "overflow".into(),
            admission_event_id: None,
        };
        assert_eq!(deadline.persist_deferral(&worker).await, Ok(None));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn rejected_admission_never_calls_the_selected_route() {
        let gate = handoff_gate();
        let target = TargetId("pane".into());
        let session = SessionId("session".into());
        let submission = || Submission {
            target: &target,
            expected_session: &session,
            text: "text",
            deadline: Instant::now() + Duration::from_secs(5),
        };
        let result = route_delivery(
            &gate,
            &NoInput,
            NativeRoute::SessionQueue,
            submission(),
            std::future::ready(Err(ClientError::ProtocolIncompatible)),
        )
        .await;

        assert_eq!(result, Err(ClientError::ProtocolIncompatible));
        let retry = route_delivery(
            &gate,
            &NoInput,
            NativeRoute::SessionSocket,
            submission(),
            async { panic!("a consumed admission cannot try a different adapter") },
        )
        .await;
        assert_eq!(retry, Ok(None));
    }

    #[test]
    fn interruption_and_expiry_prevent_an_adapter_start() {
        let now = Instant::now();
        let valid = now + Duration::from_secs(1);
        let interrupted = handoff_gate();
        interrupted.close();
        assert!(!interrupted.start(valid, now));
        let expired = handoff_gate();
        assert!(!expired.start(now, now));
        let active = handoff_gate();
        assert!(active.start(valid, now));
        assert!(!active.start(valid, now));
    }

    #[test]
    fn confirmed_receipt_uses_the_delivery_from_the_consumed_permit() {
        let evidence = HandoffEvidence {
            socket_process: None,
            receipt_id: None,
            observed_at: None,
        };
        let first = classify(
            NativeRoute::SessionQueue,
            SubmissionOutcome::ConfirmedHandoff(evidence.clone()),
            "delivery-a",
            "permit-a",
        );
        let second = classify(
            NativeRoute::SessionQueue,
            SubmissionOutcome::ConfirmedHandoff(evidence),
            "delivery-b",
            "permit-b",
        );
        let first_receipt = first.receipt_request("command-b").unwrap().unwrap();
        let second_receipt = second.receipt_request("command-a").unwrap().unwrap();
        assert_eq!(
            first_receipt.receipt.as_option().unwrap().delivery_id,
            "delivery-a"
        );
        assert_eq!(
            second_receipt.receipt.as_option().unwrap().delivery_id,
            "delivery-b"
        );
    }

    #[test]
    fn one_route_attempt_classifies_confirmed_and_definitive_outcomes() {
        let route = NativeRoute::SessionQueue;
        let evidence = HandoffEvidence {
            socket_process: None,
            receipt_id: None,
            observed_at: None,
        };
        assert_eq!(
            classify(
                route,
                SubmissionOutcome::ConfirmedHandoff(evidence.clone()),
                "delivery",
                "admission"
            ),
            DeliveryDisposition::Confirmed {
                delivery_id: "delivery".into(),
                route,
                evidence
            },
        );
        for (outcome, reason) in [
            (
                SubmissionOutcome::DefinitiveNonSubmission(
                    NonSubmissionReason::RejectedBeforeInput,
                ),
                DeferralReason::RejectedBeforeInput,
            ),
            (SubmissionOutcome::Unavailable, DeferralReason::Unavailable),
        ] {
            assert_eq!(
                classify(route, outcome, "delivery", "admission"),
                DeliveryDisposition::Deferred {
                    route,
                    reason,
                    delivery_id: "delivery".into(),
                    admission_event_id: Some("admission".into()),
                },
            );
        }
    }

    #[test]
    fn only_confirmed_handoff_builds_a_receipt() {
        let route = NativeRoute::SessionQueue;
        let command = "original-command";
        assert!(
            DeliveryDisposition::Reconcile(route)
                .receipt_request(command)
                .unwrap()
                .is_none()
        );
        let confirmed = classify(
            route,
            SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                socket_process: None,
                receipt_id: None,
                observed_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(12)),
            }),
            "delivery",
            "admission",
        );
        let request = confirmed.receipt_request(command).unwrap().unwrap();
        let receipt = request.receipt.as_option().unwrap();
        assert_eq!(request.command_id, "original-command");
        assert_eq!(receipt.delivery_id, "delivery");
        assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::Received));
        assert_eq!(receipt.source.as_known(), Some(ReceiptSource::Worker));
        assert_eq!(receipt.source_at.as_option().unwrap().seconds, 12);
    }

    #[tokio::test]
    async fn read_only_route_checks_follow_declaration_order() {
        let agent = AgentDefinition::parse(
            r#"version = 1
id = "fixture"
display_name = "Fixture"
native_routes = ["session-queue", "session-socket"]
"#,
        )
        .unwrap();
        let mut checked = Vec::new();
        let chosen = select_native_route(&agent, async |route| {
            checked.push(route);
            route == NativeRoute::SessionSocket
        })
        .await;
        assert_eq!(
            checked,
            [NativeRoute::SessionQueue, NativeRoute::SessionSocket]
        );
        assert_eq!(chosen, Some(NativeRoute::SessionSocket));
    }

    #[test]
    fn non_submission_reports_the_original_admission() {
        check_non_submission(NativeRoute::SessionQueue, DeliveryNativeRoute::SessionQueue);
        check_non_submission(
            NativeRoute::SessionSocket,
            DeliveryNativeRoute::SessionSocket,
        );
    }

    fn check_non_submission(route: NativeRoute, wire_route: DeliveryNativeRoute) {
        let disposition = classify(
            route,
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::RejectedBeforeInput),
            "delivery",
            "admission",
        );
        let DeliveryDisposition::Deferred {
            route,
            reason,
            delivery_id,
            admission_event_id,
        } = disposition
        else {
            panic!("the adapter established no input");
        };
        let request = confirmed_non_submission_request(
            route,
            reason,
            &delivery_id,
            admission_event_id.as_deref().unwrap(),
        );
        assert_eq!(request.delivery_id, "delivery");
        assert_eq!(request.admission_event_id, "admission");
        let details = request.non_submission.as_option().unwrap();
        assert_eq!(details.route.as_known(), Some(wire_route));
        assert_eq!(
            details.reason.as_known(),
            Some(DeliveryNonSubmissionReason::RejectedBeforeInput)
        );
        assert_eq!(
            request.reason.as_known(),
            Some(DeliveryDeferralReason::NoEligibleNativeRoute)
        );
    }

    #[test]
    fn possible_input_requires_reconciliation() {
        for route in [NativeRoute::SessionQueue, NativeRoute::SessionSocket] {
            let disposition =
                classify(route, SubmissionOutcome::Uncertain, "delivery", "admission");
            assert_eq!(disposition, DeliveryDisposition::Reconcile(route));
            assert!(disposition.receipt_request("uncertain").unwrap().is_none());
        }
    }

    #[tokio::test]
    async fn claude_socket_outcomes_keep_handoff_separate_from_start() {
        use azami_client::{
            DeliveryHookEvidence, DirectDeliveryRoute, DirectStart,
            WORKER_DIRECT_DELIVERY_CAPABILITY,
        };
        use std::sync::Arc;

        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([WORKER_DIRECT_DELIVERY_CAPABILITY, "worker.observations"])
            .collect();
        let ack = (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "200 OK",
            "application/proto",
            b"\x0a\x07receipt".to_vec(),
        );
        let (worker, server) =
            connect_fixture_worker_with_capabilities(vec![ack; 6], &capabilities).await;
        let started = Arc::new(DirectStart::default());
        let socket = DirectDeliveryRoute::SessionSocket;
        let reference = "1234abcd";
        let digest = [7; 32];
        worker.watch_direct_start(reference, digest, "current", socket, &started);

        let handoff = classify(
            NativeRoute::SessionSocket,
            SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                socket_process: None,
                receipt_id: None,
                observed_at: None,
            }),
            reference,
            "admission",
        );
        assert_eq!(
            handoff
                .persist_receipt(&worker, "handoff")
                .await
                .unwrap()
                .as_deref(),
            Some("receipt")
        );
        assert_eq!(started.route(), None);

        let turn = ReceiptStage::TurnStarted;
        let cases = [
            (ReceiptStage::Sent, "current", digest, reference, None),
            (turn, "previous", digest, reference, None),
            (turn, "current", [8; 32], reference, None),
            (turn, "current", digest, "1234abce", None),
            (turn, "current", digest, reference, Some(socket)),
        ];
        for (index, (stage, session, token, delivery_id, expected)) in cases.into_iter().enumerate()
        {
            worker
                .record_delivery_receipt(RecordDeliveryReceiptRequest {
                    command_id: format!("hook-{index}"),
                    receipt: DeliveryReceipt {
                        delivery_id: delivery_id.into(),
                        stage: stage.into(),
                        source: ReceiptSource::AgentHook.into(),
                        ..Default::default()
                    }
                    .into(),
                    hook_evidence: DeliveryHookEvidence {
                        session_id: session.into(),
                        token_digest: token.to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(started.route(), expected);
        }
        assert_eq!(server.await.unwrap().len(), 6);
    }
}

/// Same-user receipt submission for installed agent hooks.
#[cfg(unix)]
pub mod hook_receipts {
    use std::{
        borrow::Cow,
        cmp::Reverse,
        collections::BTreeMap,
        ffi::OsString,
        fs::{self, File, OpenOptions},
        io::{self, Read as _, Write as _},
        os::unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        },
        path::{Path, PathBuf},
        time::Duration,
    };

    use azami_client::{
        DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
        RecordDeliveryReceiptRequest,
    };
    use azami_message::DeliveryFrame;
    use serde::{Deserialize, Serialize};
    use sha2::{Digest, Sha256};
    use tokio::{
        io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _},
        net::{UnixListener, UnixStream},
        time::{Instant, sleep, timeout, timeout_at},
    };

    /// Leave time for the hook process to exit within the installed provider's one-second limit.
    pub const HOOK_RECEIPT_BUDGET: Duration = Duration::from_millis(900);
    const HOOK_CONNECT_RETRY_DELAY: Duration = Duration::from_millis(25);

    const MAX_REPORT_BYTES: usize = 8 * 1024;
    const MAX_PROVIDER_PATH_BYTES: usize = 4096;
    const PROVIDER_SOCKET: &str = "provider-socket";
    const PROVIDER_SOCKET_PENDING: &str = "provider-socket.pending";

    pub(crate) fn same_receipt_evidence(
        left: &RecordDeliveryReceiptRequest,
        right: &RecordDeliveryReceiptRequest,
    ) -> bool {
        left.command_id == right.command_id
            && left.receipt == right.receipt
            && left.hook_evidence == right.hook_evidence
    }

    pub(crate) fn receipt_delivery_id(request: &RecordDeliveryReceiptRequest) -> Option<&str> {
        request
            .receipt
            .as_option()
            .map(|receipt| receipt.delivery_id.as_str())
    }

    pub(crate) fn log_intake_failure(
        stage: &'static str,
        reason: &'static str,
        delivery_id: Option<&str>,
        error_kind: Option<io::ErrorKind>,
    ) {
        let mut record = serde_json::json!({
            "event": "hook_receipt_intake_failed",
            "stage": stage,
            "reason": reason,
            "next_commands": ["azami node show"],
        });
        if let Some(id) = delivery_id {
            record["delivery_id"] = serde_json::json!(id);
        }
        if let Some(kind) = error_kind {
            record["error_kind"] = serde_json::json!(kind.to_string());
        }
        crate::diagnostics::emit(
            crate::diagnostics::Priority::Cause,
            format_args!("{record}"),
        );
    }

    /// Verify the locally observed session before passing a hook report to the receipt store.
    ///
    /// # Errors
    /// Returns the validation failure, which is also recorded in Worker diagnostics.
    pub async fn validate_intake(
        provider: Option<&dyn azami_plugin::WorkerHost>,
        request: RecordDeliveryReceiptRequest,
        budget: Duration,
        peer: &UnixStream,
    ) -> Result<RecordDeliveryReceiptRequest, super::native_input::HookReceiptValidationError> {
        use super::native_input::{
            HookReceiptValidationError as Error, validate_hook_receipt_from_peer,
        };

        let delivery_id = receipt_delivery_id(&request).map(str::to_owned);
        let checked =
            validate_hook_receipt_from_peer(provider, request.clone(), budget, hook_peer_pid(peer))
                .await;
        if matches!(checked, Err(Error::SessionMissing)) {
            return Ok(RecordDeliveryReceiptRequest {
                require_input_admission: true,
                ..request
            });
        }
        checked.inspect_err(|error| {
            let reason = match error {
                Error::EvidenceMissing => "evidence_missing",
                Error::ObservationUnavailable => "observation_unavailable",
                Error::SessionMissing | Error::SessionMismatch => "session_mismatch",
            };
            log_intake_failure("verify_session", reason, delivery_id.as_deref(), None);
        })
    }

    /// Validate a shared-conversation receipt from the active delivery process.
    ///
    /// # Errors
    /// Rejects a different local sender or a session that no longer owns the target.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub async fn validate_shared_intake(
        request: &RecordDeliveryReceiptRequest,
        target: &azami_plugin::worker::TargetId,
        budget: Duration,
        peer: &mut UnixStream,
        worker_pid: Option<u32>,
    ) -> Result<(), super::native_input::HookReceiptValidationError> {
        use super::native_input::HookReceiptValidationError as Error;

        let checked = if worker_pid.is_none() || hook_peer_pid(peer) != worker_pid {
            Err(Error::SessionMismatch)
        } else {
            timeout(budget, crate::antigravity::for_window(target))
                .await
                .ok()
                .flatten()
                .ok_or(Error::ObservationUnavailable)
                .and_then(|receiver| {
                    verify_shared_session(request, receiver.conversation.as_deref())
                })
        };
        if let Err(error) = &checked {
            let reason = if matches!(error, Error::SessionMismatch) {
                let _ = timeout(
                    Duration::from_millis(25),
                    peer.write_all(SESSION_MISMATCH_ACK),
                )
                .await;
                "session_mismatch"
            } else {
                "observation_unavailable"
            };
            log_intake_failure("verify_session", reason, receipt_delivery_id(request), None);
        }
        checked
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn verify_shared_session(
        request: &RecordDeliveryReceiptRequest,
        current: Option<&str>,
    ) -> Result<(), super::native_input::HookReceiptValidationError> {
        use super::native_input::HookReceiptValidationError as Error;

        let expected = request
            .hook_evidence
            .as_option()
            .ok_or(Error::EvidenceMissing)?;
        let current = current.ok_or(Error::ObservationUnavailable)?;
        if current != expected.session_id {
            return Err(Error::SessionMismatch);
        }
        Ok(())
    }

    pub(crate) async fn acknowledge_intake(peer: &mut (impl tokio::io::AsyncWrite + Unpin)) {
        match timeout(Duration::from_millis(25), peer.write_all(DURABLE_ACK)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                log_intake_failure("acknowledge", "write_failed", None, Some(error.kind()))
            }
            Err(_) => log_intake_failure("acknowledge", "write_timed_out", None, None),
        }
    }

    /// Resolve the per-user endpoint shared by the Worker and its hooks.
    ///
    /// # Errors
    /// Kept fallible for callers that use the same interface for endpoint discovery.
    pub fn socket_path() -> io::Result<PathBuf> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR");
        Ok(socket_path_for(
            runtime.as_deref().map(Path::new),
            local_uid,
        ))
    }

    /// Resolve the hook address from the service's saved runtime directory.
    pub fn socket_path_for_runtime(runtime: Option<&Path>) -> io::Result<PathBuf> {
        Ok(socket_path_for(runtime, local_uid))
    }

    fn socket_path_for(runtime: Option<&Path>, user_id: impl FnOnce() -> u32) -> PathBuf {
        let directory = runtime
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join("azami-hooks"));
        let directory = match directory {
            Some(directory) => directory,
            // The Unix socket limit applies to the entire path. The OS temp
            // directory's short alias works even when TMPDIR or HOME is long.
            None => PathBuf::from("/tmp").join(format!("azami-{}-hooks", user_id())),
        };
        directory.join("receipt.sock")
    }

    #[cfg(target_os = "macos")]
    fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
        // The connection's UID remains available after the sender exits.
        nix::unistd::getpeereid(stream)
            .map(|(uid, _)| uid.as_raw())
            .map_err(|error| io::Error::from_raw_os_error(error as i32))
    }

    #[cfg(not(target_os = "macos"))]
    fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
        stream.peer_cred().map(|peer| peer.uid())
    }

    fn local_uid() -> u32 {
        rustix::process::geteuid().as_raw()
    }

    /// A serialization boundary that carries neither the prompt nor a credential.
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct HookReport<'a> {
        #[serde(borrow)]
        delivery_id: Cow<'a, str>,
        #[serde(borrow)]
        session_id: Cow<'a, str>,
        #[serde(borrow)]
        correlation_token: Cow<'a, str>,
    }

    /// Untrusted identity from an unmarked submission. The prompt never crosses the socket.
    #[derive(Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct HookUseReport {
        session_id: String,
        prompt_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clear: Option<HookClear>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    }

    #[derive(Clone, Copy, Debug, Deserialize, Serialize)]
    pub(crate) enum HookClear {
        End,
        Start,
        Observed,
    }

    impl HookUseReport {
        /// Build a report only for the locally classified explicit input.
        pub fn from_prompt(session_id: &str, prompt_id: String, prompt: &str) -> Option<Self> {
            if !matches!(classify_hook_prompt(prompt), HookPrompt::Unmarked) {
                return None;
            }
            let report = Self {
                session_id: session_id.to_owned(),
                prompt_id,
                clear: None,
                target: None,
            };
            report.valid().then_some(report)
        }

        /// Build a report for a provider lifecycle observation.
        pub fn from_session_start(session: String) -> Option<Self> {
            Self::from_clear(session, HookClear::Observed)
        }

        /// Whether only the discovery source needs this report.
        #[must_use]
        pub fn observation_only(&self) -> bool {
            matches!(self.clear, Some(HookClear::Observed))
        }

        pub fn from_clear_start(session_id: String) -> Option<Self> {
            Self::from_clear(session_id, HookClear::Start)
        }

        pub fn from_clear_end(session_id: String) -> Option<Self> {
            Self::from_clear(session_id, HookClear::End)
        }

        pub fn from_session_start_hint(session_id: String, target: String) -> Option<Self> {
            let mut report = Self::from_clear(session_id, HookClear::Observed)?;
            report.target = Some(target);
            Some(report)
        }

        pub(crate) fn target(&self) -> Option<&str> {
            self.target.as_deref().filter(|target| !target.is_empty())
        }

        /// Return an observation hint from a same-user local startup hook.
        pub fn session_start_hint(&self, peer: &UnixStream) -> Option<(&str, &str)> {
            if matches!(self.clear, Some(HookClear::Observed)) && self.peer_pid(peer).is_some() {
                self.target().map(|target| (target, self.session_id()))
            } else {
                None
            }
        }

        fn from_clear(session_id: String, phase: HookClear) -> Option<Self> {
            let report = Self {
                prompt_id: session_id.clone(),
                session_id,
                clear: Some(phase),
                target: None,
            };
            report.valid().then_some(report)
        }

        pub(crate) fn clear(&self) -> Option<HookClear> {
            self.clear
        }

        fn valid(&self) -> bool {
            [&self.session_id, &self.prompt_id].iter().all(|id| {
                id.len() == 36
                    && id.bytes().enumerate().all(|(index, byte)| match index {
                        8 | 13 | 18 | 23 => byte == b'-',
                        _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
                    })
            })
        }

        pub fn prompt_id(&self) -> &str {
            &self.prompt_id
        }

        pub(crate) fn session_id(&self) -> &str {
            &self.session_id
        }

        /// Read the caller identity from the authenticated local socket.
        pub(crate) fn peer_pid(&self, peer: &UnixStream) -> Option<u32> {
            if self.valid() && is_same_user(peer, local_uid()) {
                hook_peer_pid(peer)
            } else {
                None
            }
        }
    }

    #[derive(Deserialize)]
    #[serde(untagged, deny_unknown_fields)]
    enum HookWireReport<'a> {
        Receipt(#[serde(borrow)] HookReport<'a>),
        Use {
            seat_use: HookUseReport,
        },
        Reconnect {
            reconnect: crate::reconnect::Request,
        },
        ResolveTargets {
            resolve_targets: crate::target_resolution::Request,
        },
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Antigravity {
            antigravity_invocation: azami_agent_runtime::agy::NoticeInvocation,
            expires: Duration,
        },
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Shared {
            shared_receipt: SharedHookReceipt,
        },
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct SharedHookReceipt {
        target: String,
        session_id: String,
        reference: String,
    }

    pub enum LocalHookReport {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        SharedReceipt(
            Box<RecordDeliveryReceiptRequest>,
            azami_plugin::worker::TargetId,
        ),
        Receipt(Box<RecordDeliveryReceiptRequest>),
        Use(HookUseReport),
        Reconnect(crate::reconnect::Request),
        ResolveTargets(crate::target_resolution::Request),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Antigravity(azami_agent_runtime::agy::NoticeInvocation, Duration),
    }

    /// Why a framed receipt did not receive a durable acknowledgement.
    #[derive(Debug, thiserror::Error)]
    pub enum HookForwardFailure {
        #[error("the local report could not be encoded")]
        Encode,
        #[error("local report exceeds the size limit")]
        TooLarge,
        #[error("Worker receipt socket not found")]
        SocketMissing,
        #[error("could not connect to the Worker receipt socket: {0}")]
        Connect(io::ErrorKind),
        #[error("local connection timed out before sending")]
        ConnectTimeout,
        #[error("permission denied")]
        PermissionDenied,
        #[error("{0}; the Worker may already have saved it")]
        Acknowledge(io::ErrorKind),
        #[error("local acknowledgement timed out; the Worker may already have saved it")]
        AcknowledgeTimeout,
        #[error("local receipt belongs to a different session")]
        SessionMismatch,
    }

    impl HookForwardFailure {
        /// A bounded reason for a local hook diagnostic.
        pub fn code(&self) -> &'static str {
            match self {
                Self::Encode => "encode_failed",
                Self::TooLarge => "report_too_large",
                Self::SocketMissing => "worker_socket_missing",
                Self::Connect(_) => "connect_failed",
                Self::ConnectTimeout => "connect_timed_out",
                Self::PermissionDenied => "peer_rejected",
                Self::Acknowledge(_) => "acknowledgement_failed",
                Self::AcknowledgeTimeout => "acknowledgement_timed_out",
                Self::SessionMismatch => "session_mismatch",
            }
        }
    }

    /// Forward a framed observation without blocking the prompt on failure.
    pub async fn forward(path: &Path, session_id: &str, prompt: &str) {
        forward_until(
            path,
            session_id,
            prompt,
            Instant::now() + HOOK_RECEIPT_BUDGET,
        )
        .await;
    }

    /// Share the hook's deadline with the caller's provider input read.
    pub async fn forward_until(path: &Path, session_id: &str, prompt: &str, deadline: Instant) {
        if let Err((delivery_id, failure)) =
            try_forward_until(path, session_id, prompt, deadline).await
        {
            eprintln!("Hook receipt not acknowledged for Delivery {delivery_id}: {failure}");
        }
    }

    /// Forward a receipt and return an unacknowledged outcome for local diagnostics.
    ///
    /// # Errors
    /// Reports the Delivery ID and the failed forwarding stage after a valid frame is read.
    pub async fn try_forward_until(
        path: &Path,
        session_id: &str,
        prompt: &str,
        deadline: Instant,
    ) -> Result<(), (String, HookForwardFailure)> {
        forward_with_connector(session_id, prompt, deadline, async || {
            connect_to_worker(path).await
        })
        .await
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub const ANTIGRAVITY_HOOK_RESPONSE_LIMIT: usize = 127 * 1024;

    /// Translate a same-boot monotonic deadline into the local runtime clock.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub fn antigravity_hook_deadline(expires: Duration) -> Option<Instant> {
        let now = Instant::now();
        let remaining = expires.checked_sub(azami_client::suspend_aware_now()?)?;
        (!remaining.is_zero() && remaining <= HOOK_RECEIPT_BUDGET).then(|| now + remaining)
    }

    /// Ask the local Worker about this exact Antigravity invocation.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub async fn antigravity_response(
        invocation: azami_agent_runtime::agy::NoticeInvocation,
        deadline: Instant,
    ) -> Option<Vec<u8>> {
        if invocation.is_later()
            && crate::antigravity::recovery_notice(invocation.notice()).is_none()
        {
            return None;
        }
        let now = azami_client::suspend_aware_now()?;
        let expires = now.checked_add(deadline.checked_duration_since(Instant::now())?)?;
        let report = serde_json::to_vec(&serde_json::json!({
            "antigravity_invocation": invocation,
            "expires": expires,
        }))
        .ok()?;
        if report.len() > MAX_REPORT_BYTES {
            return None;
        }
        let socket = socket_path().ok()?;
        timeout_at(deadline, async {
            let mut peer = connect_to_worker(&socket).await.ok()?;
            if !is_same_user(&peer, local_uid()) {
                return None;
            }
            peer.write_all(&report).await.ok()?;
            peer.shutdown().await.ok()?;
            let mut bytes = Vec::new();
            peer.take((ANTIGRAVITY_HOOK_RESPONSE_LIMIT + 1) as u64)
                .read_to_end(&mut bytes)
                .await
                .ok()?;
            if bytes.is_empty() || bytes.len() > ANTIGRAVITY_HOOK_RESPONSE_LIMIT {
                return None;
            }
            serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
            Some(bytes)
        })
        .await
        .ok()
        .flatten()
    }

    async fn forward_with_connector(
        session_id: &str,
        prompt: &str,
        deadline: Instant,
        connect: impl AsyncFnOnce() -> io::Result<UnixStream>,
    ) -> Result<(), (String, HookForwardFailure)> {
        let HookPrompt::Receipt(frame) = classify_hook_prompt(prompt) else {
            return Ok(());
        };
        if session_id.trim().is_empty() {
            return Ok(());
        }
        let report = HookReport {
            delivery_id: Cow::Borrowed(frame.delivery_id()),
            session_id: Cow::Borrowed(session_id),
            correlation_token: Cow::Borrowed(frame.correlation_token()),
        };
        forward_payload(&report, deadline, DURABLE_ACK, connect)
            .await
            .map_err(|failure| (frame.delivery_id().to_owned(), failure))
    }

    /// Classification for continuation eligibility, independent of receipt outcome.
    #[derive(Debug, PartialEq, Eq)]
    enum HookPrompt<'a> {
        Receipt(DeliveryFrame<'a>),
        UnreadableMarker,
        AutomaticNotification,
        Unknown,
        Unmarked,
    }

    fn classify_hook_prompt(prompt: &str) -> HookPrompt<'_> {
        let message = prompt
            .strip_prefix(super::native_input::CLAUDE_MESSAGE_PREFIX)
            .and_then(|body| body.strip_suffix(super::native_input::CLAUDE_MESSAGE_SUFFIX))
            .unwrap_or(prompt);
        match DeliveryFrame::parse(message) {
            Some(frame) => HookPrompt::Receipt(frame),
            None if DeliveryFrame::contains_marker(prompt) => HookPrompt::UnreadableMarker,
            None if message.trim_start().starts_with("<task-notification>") => {
                HookPrompt::AutomaticNotification
            }
            None if message.trim().is_empty() || message.trim_start().starts_with('<') => {
                HookPrompt::Unknown
            }
            None => HookPrompt::Unmarked,
        }
    }

    /// Submit only the hook identity and explicit-use classification.
    pub async fn forward_use_until(
        path: &Path,
        report: &HookUseReport,
        deadline: Instant,
    ) -> Result<(), HookForwardFailure> {
        #[derive(Serialize)]
        struct Use<'a> {
            seat_use: &'a HookUseReport,
        }
        forward_payload(&Use { seat_use: report }, deadline, USE_ACK, async || {
            connect_to_worker(path).await
        })
        .await
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) async fn forward_shared_receipt(
        receiver: &crate::antigravity::SharedReceiver,
        reference: &str,
        deadline: Instant,
    ) -> Result<(), HookForwardFailure> {
        #[derive(Serialize)]
        struct Shared {
            shared_receipt: SharedHookReceipt,
        }

        let path = socket_path().map_err(|error| HookForwardFailure::Connect(error.kind()))?;
        let session_id = receiver
            .conversation
            .clone()
            .ok_or(HookForwardFailure::SessionMismatch)?;
        let shared_receipt = SharedHookReceipt {
            target: receiver.target.0.clone(),
            session_id,
            reference: reference.to_owned(),
        };
        forward_payload(
            &Shared { shared_receipt },
            deadline,
            DURABLE_ACK,
            async || connect_to_worker(&path).await,
        )
        .await
    }

    async fn forward_payload(
        report: &impl Serialize,
        deadline: Instant,
        expected_ack: &[u8; 6],
        connect: impl AsyncFnOnce() -> io::Result<UnixStream>,
    ) -> Result<(), HookForwardFailure> {
        let bytes = serde_json::to_vec(report).map_err(|_| HookForwardFailure::Encode)?;
        if bytes.len() > MAX_REPORT_BYTES {
            return Err(HookForwardFailure::TooLarge);
        }
        let mut stream = timeout_at(deadline, connect())
            .await
            .map_err(|_| HookForwardFailure::ConnectTimeout)?
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => HookForwardFailure::SocketMissing,
                kind => HookForwardFailure::Connect(kind),
            })?;
        if !is_same_user(&stream, local_uid()) {
            return Err(HookForwardFailure::PermissionDenied);
        }
        if Instant::now() >= deadline {
            return Err(HookForwardFailure::ConnectTimeout);
        }
        // Once connected, a lost ACK leaves intake uncertain.
        let ack = timeout_at(deadline, async {
            stream.write_all(&bytes).await?;
            stream.shutdown().await?;
            let mut ack = [0; DURABLE_ACK.len()];
            stream.read_exact(&mut ack).await?;
            Ok::<_, io::Error>(ack)
        })
        .await
        .map_err(|_| HookForwardFailure::AcknowledgeTimeout)?
        .map_err(|error| HookForwardFailure::Acknowledge(error.kind()))?;
        match &ack {
            ack if ack == expected_ack => Ok(()),
            SESSION_MISMATCH_ACK => Err(HookForwardFailure::SessionMismatch),
            _ => Err(HookForwardFailure::Acknowledge(io::ErrorKind::InvalidData)),
        }
    }

    async fn connect_to_worker(path: &Path) -> io::Result<UnixStream> {
        connect_with_refused_retry(path, async || sleep(HOOK_CONNECT_RETRY_DELAY).await).await
    }

    async fn connect_with_refused_retry(
        path: &Path,
        on_refused: impl AsyncFn(),
    ) -> io::Result<UnixStream> {
        loop {
            match UnixStream::connect(path).await {
                Err(error)
                    if error.kind() == io::ErrorKind::ConnectionRefused
                        && fs::symlink_metadata(path)
                            .is_ok_and(|metadata| metadata.file_type().is_socket()) =>
                {
                    on_refused().await;
                }
                result => return result,
            }
        }
    }

    fn is_same_user(stream: &UnixStream, uid: u32) -> bool {
        peer_uid(stream).is_ok_and(|peer| peer == uid)
    }

    fn check_private_path(path: &Path, uid: u32, directory: bool) -> io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        let expected_type = if directory {
            metadata.is_dir()
        } else {
            metadata.is_file()
        };
        if !expected_type || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    fn remove_if_present(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    /// Read the active local Worker's configured provider socket, if published.
    ///
    /// # Errors
    /// Rejects unsafe or invalid endpoint metadata.
    pub fn active_provider_socket(receipt_socket: &Path) -> io::Result<Option<PathBuf>> {
        let directory = receipt_socket.parent().ok_or(io::ErrorKind::InvalidInput)?;
        match read_active_provider_socket(directory, local_uid()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            result => result,
        }
    }

    /// Check the receipt lock without contacting or stopping the running Worker.
    ///
    /// # Errors
    /// Rejects unsafe lock metadata or an unreadable runtime directory.
    pub fn worker_running(receipt_socket: &Path) -> io::Result<bool> {
        let check = || {
            let directory = receipt_socket.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let uid = local_uid();
            check_private_path(directory, uid, true)?;
            let path = directory.join("receipt.lock");
            check_private_path(&path, uid, false)?;
            receipt_lock_is_held(File::open(path)?)
        };
        match check() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            result => result,
        }
    }

    fn read_active_provider_socket(directory: &Path, uid: u32) -> io::Result<Option<PathBuf>> {
        check_private_path(directory, uid, true)?;
        let lock = directory.join("receipt.lock");
        check_private_path(&lock, uid, false)?;
        if !receipt_lock_is_held(File::open(lock)?)? {
            return Ok(None);
        }
        let path = directory.join(PROVIDER_SOCKET);
        check_private_path(&path, uid, false)?;
        let mut bytes = Vec::new();
        File::open(path)?
            .take((MAX_PROVIDER_PATH_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_PROVIDER_PATH_BYTES || bytes.contains(&0) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let socket = PathBuf::from(OsString::from_vec(bytes));
        if !socket.is_absolute() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(socket))
    }

    fn receipt_lock_is_held(file: File) -> io::Result<bool> {
        match file.try_lock_shared() {
            Ok(()) => {
                // A picker subprocess can retain a copy until exec.
                file.unlock()?;
                Ok(false)
            }
            Err(fs::TryLockError::WouldBlock) => Ok(true),
            Err(fs::TryLockError::Error(error)) => Err(error),
        }
    }

    fn acquire_receipt_lock(
        mut try_lock: impl FnMut() -> Result<(), fs::TryLockError>,
    ) -> io::Result<()> {
        let result = match try_lock() {
            Err(fs::TryLockError::WouldBlock) => {
                // A Member briefly takes a shared lock to tell whether a Worker
                // is active. Give it one chance to finish before refusing startup.
                std::thread::sleep(Duration::from_millis(10));
                try_lock()
            }
            result => result,
        };
        result.map_err(Into::into)
    }

    const RECEIPT_EXTENSION: &str = "receipt";
    // A v1 host ignores this extension when rolling back. It cannot quarantine
    // the evidence or submit it without the admission check.
    const LATE_RECEIPT_EXTENSION: &str = "late-receipt";
    const MAX_SAVED_RECEIPT_BYTES: usize = 16 * 1024;
    pub(crate) const MAX_PENDING_RECEIPTS: usize = 64;

    pub(crate) const DURABLE_ACK: &[u8; 6] = b"saved\n";
    const SESSION_MISMATCH_ACK: &[u8; 6] = b"stale\n";
    const USE_ACK: &[u8; 6] = b"heard\n";

    /// Acknowledge a lifecycle report accepted for local discovery.
    pub async fn acknowledge_use(peer: &mut UnixStream) {
        let _ = timeout(Duration::from_millis(25), peer.write_all(USE_ACK)).await;
    }
    pub use crate::connection::{
        ReceiptIntake, run_connection_with_persistent_receipts,
        run_connection_with_persistent_receipts_and_connect,
        run_connection_with_persistent_receipts_observed,
    };

    /// The private, persistent queue for one Worker server origin.
    pub struct ReceiptStore {
        root: PathBuf,
        uid: u32,
        node: Option<String>,
        origin: String,
        lock: File,
    }

    impl Drop for ReceiptStore {
        fn drop(&mut self) {
            // A child between fork and exec can still hold a copy of this descriptor.
            let _ = self.lock.unlock();
        }
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct ReceiptPayload {
        command_id: String,
        delivery_id: String,
        native_session: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        require_input_admission: bool,
        token_digest: [u8; 32],
        source_at: Option<(i64, i32)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owned: Option<SavedOwnedEvidence>,
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct SavedOwnedEvidence {
        session_id: String,
        bind_event_id: String,
        admission_event_id: String,
        admission_generation: String,
        turn_id: String,
    }

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct ReceiptRecord {
        version: u8,
        sha256: [u8; 32],
        receipt: ReceiptPayload,
    }

    impl ReceiptPayload {
        pub fn from_request(request: &RecordDeliveryReceiptRequest) -> io::Result<Self> {
            let receipt = request
                .receipt
                .as_option()
                .ok_or(io::ErrorKind::InvalidData)?;
            if let Some(evidence) = request.owned_evidence.as_option() {
                if receipt.stage.as_known() != Some(ReceiptStage::TurnStarted)
                    || receipt.source.as_known() != Some(ReceiptSource::OwnedProvider)
                    || !request.require_input_admission
                    || request.hook_evidence.as_option().is_some()
                    || request.command_id
                        != azami_client::owned_delivery_receipt_command_id(&receipt.delivery_id)
                    || !azami_client::ExternalSession::classify(&evidence.session_id)
                        .is_owned_codex()
                    || [
                        &evidence.bind_event_id,
                        &evidence.admission_event_id,
                        &evidence.admission_generation,
                        &evidence.turn_id,
                    ]
                    .iter()
                    .any(|id| id.is_empty() || id.len() > 256 || id.chars().any(char::is_control))
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                return Ok(Self {
                    command_id: request.command_id.clone(),
                    delivery_id: receipt.delivery_id.clone(),
                    native_session: String::new(),
                    require_input_admission: true,
                    token_digest: [0; 32],
                    source_at: receipt.source_at.as_option().map(|t| (t.seconds, t.nanos)),
                    owned: Some(SavedOwnedEvidence {
                        session_id: evidence.session_id.clone(),
                        bind_event_id: evidence.bind_event_id.clone(),
                        admission_event_id: evidence.admission_event_id.clone(),
                        admission_generation: evidence.admission_generation.clone(),
                        turn_id: evidence.turn_id.clone(),
                    }),
                });
            }
            let evidence = request
                .hook_evidence
                .as_option()
                .ok_or(io::ErrorKind::InvalidData)?;
            if receipt.stage.as_known() != Some(ReceiptStage::TurnStarted)
                || receipt.source.as_known() != Some(ReceiptSource::AgentHook)
                || request.command_id != format!("hook-turn-started:{}", receipt.delivery_id)
                || evidence.session_id.trim().is_empty()
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(Self {
                command_id: request.command_id.clone(),
                delivery_id: receipt.delivery_id.clone(),
                native_session: evidence.session_id.clone(),
                require_input_admission: request.require_input_admission,
                token_digest: evidence
                    .token_digest
                    .clone()
                    .try_into()
                    .map_err(|_| io::ErrorKind::InvalidData)?,
                source_at: receipt.source_at.as_option().map(|t| (t.seconds, t.nanos)),
                owned: None,
            })
        }

        pub fn into_request(self) -> RecordDeliveryReceiptRequest {
            let mut receipt = DeliveryReceipt {
                delivery_id: self.delivery_id,
                stage: ReceiptStage::TurnStarted.into(),
                source: ReceiptSource::AgentHook.into(),
                ..Default::default()
            };
            if let Some((seconds, nanos)) = self.source_at {
                let timestamp = receipt.source_at.get_or_insert_default();
                timestamp.seconds = seconds;
                timestamp.nanos = nanos;
            }
            if let Some(owned) = self.owned {
                receipt.source = ReceiptSource::OwnedProvider.into();
                return RecordDeliveryReceiptRequest {
                    command_id: self.command_id,
                    require_input_admission: true,
                    receipt: receipt.into(),
                    owned_evidence: azami_client::OwnedDeliveryEvidence {
                        session_id: owned.session_id,
                        bind_event_id: owned.bind_event_id,
                        admission_event_id: owned.admission_event_id,
                        admission_generation: owned.admission_generation,
                        turn_id: owned.turn_id,
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                };
            }
            RecordDeliveryReceiptRequest {
                command_id: self.command_id,
                require_input_admission: self.require_input_admission,
                receipt: receipt.into(),
                hook_evidence: DeliveryHookEvidence {
                    session_id: self.native_session,
                    token_digest: self.token_digest.to_vec(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
        }
    }

    pub(crate) fn ensure_private_directory(path: &Path, uid: u32) -> io::Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => File::open(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?.sync_all()?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        check_private_path(path, uid, true)
    }

    pub(crate) fn read_private_file(path: &Path, uid: u32, maximum: usize) -> io::Result<Vec<u8>> {
        check_private_path(path, uid, false)?;
        let before = fs::symlink_metadata(path)?;
        let file = File::open(path)?;
        let opened = file.metadata()?;
        if !opened.is_file()
            || opened.uid() != uid
            || opened.mode() & 0o077 != 0
            || opened.ino() != before.ino()
            || opened.dev() != before.dev()
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut bytes = Vec::new();
        file.take((maximum + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > maximum {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    fn publish_file(path: &Path, bytes: &[u8], uid: u32) -> io::Result<()> {
        let stage = path.with_extension("pending");
        if stage.exists() {
            check_private_path(&stage, uid, false)?;
            fs::remove_file(&stage)?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&stage)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(stage, path)?;
        File::open(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?.sync_all()
    }

    fn hashed_path(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    impl ReceiptStore {
        /// Open a persistent queue below the azami data directory.
        ///
        /// # Errors
        /// Returns errors for unsafe paths, a busy queue, or unavailable storage.
        pub fn open(data_directory: &Path, origin: &str) -> io::Result<Self> {
            let uid = local_uid();
            let origin =
                azami_config::canonical_worker_origin(origin).ok_or(io::ErrorKind::InvalidInput)?;
            fs::create_dir_all(data_directory)?;
            let base = data_directory.join("hook-receipts");
            ensure_private_directory(&base, uid)?;
            let root = base.join(hashed_path(&origin));
            ensure_private_directory(&root, uid)?;
            let lock_path = root.join("worker.lock");
            let lock = match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&lock_path)
            {
                Ok(lock) => lock,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    check_private_path(&lock_path, uid, false)?;
                    OpenOptions::new().write(true).open(&lock_path)?
                }
                Err(error) => return Err(error),
            };
            check_private_path(&lock_path, uid, false)?;
            lock.try_lock()?;
            let mut store = Self {
                root,
                uid,
                node: None,
                origin,
                lock,
            };
            store.node = match read_private_file(&store.root.join("node-id"), uid, 4096) {
                Ok(bytes) => {
                    let node = String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
                    if node.is_empty() {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    Some(node)
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            Ok(store)
        }

        pub(crate) fn scope(&self) -> (&str, Option<&str>) {
            (&self.origin, self.node.as_deref())
        }

        /// Select the Node authenticated by the current Worker connection.
        ///
        /// # Errors
        /// Returns an error if the binding cannot be saved or its directory opened.
        pub fn select_node(&mut self, node: &str) -> io::Result<bool> {
            if self.node.as_deref() == Some(node) {
                return Ok(false);
            }
            self.prepare_node_directory(node)?;
            self.publish_node(node)?;
            Ok(true)
        }

        pub(crate) fn load_and_select_node(
            &mut self,
            node: &str,
        ) -> io::Result<Vec<RecordDeliveryReceiptRequest>> {
            let directory = self.prepare_node_directory(node)?;
            let receipts = self.load_directory(&directory)?;
            self.publish_node(node)?;
            Ok(receipts)
        }

        fn prepare_node_directory(&self, node: &str) -> io::Result<PathBuf> {
            if node.is_empty() || node.len() > 4096 {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let directory = self.root.join(hashed_path(node));
            ensure_private_directory(&directory, self.uid)?;
            Ok(directory)
        }

        fn publish_node(&mut self, node: &str) -> io::Result<()> {
            publish_file(&self.root.join("node-id"), node.as_bytes(), self.uid)?;
            self.node = Some(node.to_owned());
            Ok(())
        }

        pub(crate) fn node_directory(&self) -> io::Result<PathBuf> {
            let node = self.node.as_deref().ok_or(io::ErrorKind::NotConnected)?;
            let path = self.root.join(hashed_path(node));
            check_private_path(&path, self.uid, true)?;
            Ok(path)
        }

        pub(crate) fn check_writable(&self) -> io::Result<()> {
            let file = tempfile::NamedTempFile::new_in(self.node_directory()?)?;
            file.as_file().sync_all()?;
            file.close()
        }

        pub(crate) fn load(&self) -> io::Result<Vec<RecordDeliveryReceiptRequest>> {
            if self.node.is_none() {
                return Ok(Vec::new());
            }
            self.load_directory(&self.node_directory()?)
        }

        fn load_directory(
            &self,
            directory: &Path,
        ) -> io::Result<Vec<RecordDeliveryReceiptRequest>> {
            let mut requests = BTreeMap::new();
            for entry in fs::read_dir(directory)? {
                let path = entry?.path();
                if path.extension().is_some_and(|suffix| suffix == "pending") {
                    // A torn write was never acknowledged. It is not evidence.
                    check_private_path(&path, self.uid, false)?;
                    remove_if_present(&path)?;
                    continue;
                }
                if path.extension().is_none_or(|suffix| {
                    suffix != RECEIPT_EXTENSION && suffix != LATE_RECEIPT_EXTENSION
                }) {
                    continue;
                }
                match Self::read_record(&path, self.uid) {
                    Ok(request) => {
                        if request.require_input_admission
                            && path.extension().is_some_and(|ext| ext == RECEIPT_EXTENSION)
                        {
                            self.move_early_late_receipt(directory, &path, &request)?;
                        }
                        requests.insert(
                            (
                                request.command_id.clone(),
                                Reverse(request.require_input_admission),
                            ),
                            request,
                        );
                        // A v1 host may have filled its own queue while the late
                        // receipts were parked. Block new intake until these drain.
                        if requests.len() > 2 * MAX_PENDING_RECEIPTS {
                            return Err(io::ErrorKind::InvalidData.into());
                        }
                    }
                    Err(error) => {
                        crate::diagnostics::emit(
                            crate::diagnostics::Priority::Cause,
                            format_args!("Saved hook receipt unreadable: {}", error.kind()),
                        );
                        self.quarantine(&path)?;
                    }
                }
            }
            // A rolled-back host can save another Receipt with the same Command
            // ID. Prefer the late copy only when it carries the same evidence.
            let mut pending = Vec::with_capacity(requests.len());
            for request in requests.into_values() {
                if !pending
                    .last()
                    .is_some_and(|prior| same_receipt_evidence(prior, &request))
                {
                    pending.push(request);
                }
            }
            Ok(pending)
        }

        fn move_early_late_receipt(
            &self,
            directory: &Path,
            path: &Path,
            request: &RecordDeliveryReceiptRequest,
        ) -> io::Result<()> {
            let late = path.with_extension(LATE_RECEIPT_EXTENSION);
            match Self::read_record(&late, self.uid) {
                Ok(prior) if prior == *request => {}
                Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.publish_receipt(&late, ReceiptPayload::from_request(request)?)?;
                }
                Err(error) => return Err(error),
            }
            // Publish and sync the protected copy before retiring the early
            // development format that a v1 spool scan would try to read.
            remove_if_present(path)?;
            File::open(directory)?.sync_all()
        }

        /// Locate the host's existing spool without taking write ownership.
        pub(crate) fn replay_directory(
            data_directory: &Path,
            origin: &str,
            node: &str,
        ) -> Option<PathBuf> {
            let origin = azami_config::canonical_worker_origin(origin)?;
            let uid = local_uid();
            let base = data_directory.join("hook-receipts");
            let root = base.join(hashed_path(&origin));
            let directory = root.join(hashed_path(node));
            for path in [&base, &root, &directory] {
                check_private_path(path, uid, true).ok()?;
            }
            Some(directory)
        }

        #[cfg(any(target_os = "linux", target_os = "macos"))]
        pub(crate) fn has_pending_in(directory: &Path) -> io::Result<bool> {
            for entry in fs::read_dir(directory)? {
                let path = entry?.path();
                if path.extension().is_some_and(|suffix| {
                    suffix == RECEIPT_EXTENSION || suffix == LATE_RECEIPT_EXTENSION
                }) && Self::read_record(&path, local_uid()).is_ok()
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }

        /// Read only the saved start Receipt for this direct offer reference.
        pub(crate) fn read_direct_replay(
            directory: &Path,
            reference: &str,
        ) -> io::Result<Option<RecordDeliveryReceiptRequest>> {
            let reference = azami_formation::ShortReference::parse(reference)
                .ok_or(io::ErrorKind::InvalidInput)?;
            let key = directory.join(hashed_path(&format!("hook-turn-started:{reference}")));
            let uid = local_uid();
            let mut unreadable = None;
            for extension in [LATE_RECEIPT_EXTENSION, RECEIPT_EXTENSION] {
                match Self::read_record(&key.with_extension(extension), uid) {
                    Ok(request) if request.require_input_admission => return Ok(Some(request)),
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => unreadable = Some(error),
                }
            }
            unreadable.map_or(Ok(None), Err)
        }

        fn read_record(path: &Path, uid: u32) -> io::Result<RecordDeliveryReceiptRequest> {
            let bytes = read_private_file(path, uid, MAX_SAVED_RECEIPT_BYTES)?;
            let record: ReceiptRecord = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
            let payload = serde_json::to_vec(&record.receipt).map_err(io::Error::other)?;
            let late_file = path
                .extension()
                .is_some_and(|suffix| suffix == LATE_RECEIPT_EXTENSION);
            let format_valid = if late_file {
                record.version == 2 && record.receipt.require_input_admission
            } else {
                record.version == 1
            };
            if !format_valid
                || record.sha256.as_slice() != Sha256::digest(&payload).as_slice()
                || path
                    .file_stem()
                    .is_none_or(|stem| stem != hashed_path(&record.receipt.command_id).as_str())
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let request = record.receipt.into_request();
            ReceiptPayload::from_request(&request)?;
            Ok(request)
        }

        pub(crate) fn save(&self, request: &RecordDeliveryReceiptRequest) -> io::Result<()> {
            let receipt = ReceiptPayload::from_request(request)?;
            let directory = self.node_directory()?;
            let key = directory.join(hashed_path(&receipt.command_id));
            let late = receipt.require_input_admission;
            let path = key.with_extension(if late {
                LATE_RECEIPT_EXTENSION
            } else {
                RECEIPT_EXTENSION
            });
            match Self::read_record(&path, self.uid) {
                Ok(prior) if prior == *request => Ok(()),
                Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.publish_receipt(&path, receipt)
                }
                Err(error) => Err(error),
            }
        }

        fn publish_receipt(&self, path: &Path, receipt: ReceiptPayload) -> io::Result<()> {
            let late = receipt.require_input_admission;
            let payload = serde_json::to_vec(&receipt).map_err(io::Error::other)?;
            let record = ReceiptRecord {
                version: if late { 2 } else { 1 },
                sha256: Sha256::digest(&payload).into(),
                receipt,
            };
            let bytes = serde_json::to_vec(&record).map_err(io::Error::other)?;
            if bytes.len() > MAX_SAVED_RECEIPT_BYTES {
                return Err(io::ErrorKind::InvalidData.into());
            }
            publish_file(path, &bytes, self.uid)
        }

        pub(crate) fn settle(
            &self,
            request: &RecordDeliveryReceiptRequest,
            rejected: bool,
        ) -> io::Result<()> {
            let directory = self.node_directory()?;
            let key = directory.join(hashed_path(&request.command_id));
            for extension in [RECEIPT_EXTENSION, LATE_RECEIPT_EXTENSION] {
                let path = key.with_extension(extension);
                match Self::read_record(&path, self.uid) {
                    Ok(saved) if same_receipt_evidence(&saved, request) => {}
                    Ok(_) => continue,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                }
                if rejected {
                    self.quarantine(&path)?;
                } else {
                    remove_if_present(&path)?;
                }
            }
            File::open(directory)?.sync_all()
        }

        fn quarantine(&self, path: &Path) -> io::Result<()> {
            let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let mut count = 0;
            for entry in fs::read_dir(directory)? {
                if entry?
                    .path()
                    .extension()
                    .is_some_and(|suffix| suffix == "rejected" || suffix == "late-rejected")
                {
                    count += 1;
                }
            }
            if count >= MAX_PENDING_RECEIPTS {
                // The diagnostic already records the disposition. Bound the
                // rejected files independently from the still-pending queue.
                remove_if_present(path)?;
            } else {
                let suffix = if path
                    .extension()
                    .is_some_and(|ext| ext == LATE_RECEIPT_EXTENSION)
                {
                    "late-rejected"
                } else {
                    "rejected"
                };
                fs::rename(path, path.with_extension(suffix))?;
            }
            File::open(directory)?.sync_all()
        }
    }

    /// An owner-only listener with one Worker process holding the endpoint.
    pub struct Listener {
        socket: UnixListener,
        path: PathBuf,
        uid: u32,
        lock: File,
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let uid = local_uid();
            let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let parent = directory.parent().ok_or(io::ErrorKind::InvalidInput)?;
            fs::create_dir_all(parent)?;
            match fs::DirBuilder::new().mode(0o700).create(directory) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
            check_private_path(directory, uid, true)?;

            let lock = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(directory.join("receipt.lock"))?;
            acquire_receipt_lock(|| lock.try_lock())?;
            remove_if_present(&path.with_file_name(PROVIDER_SOCKET))?;
            remove_if_present(&path.with_file_name(PROVIDER_SOCKET_PENDING))?;
            match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.file_type().is_socket() && metadata.uid() == uid => {
                    fs::remove_file(path)?;
                }
                Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let socket = UnixListener::bind(path)?;
            let listener = Self {
                socket,
                path: path.to_owned(),
                uid,
                lock,
            };
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            Ok(listener)
        }

        /// Publish the provider socket within the Worker's owner-only runtime directory.
        ///
        /// # Errors
        /// Returns invalid paths and failures to write the endpoint metadata.
        pub fn publish_provider_socket(&self, socket: &Path) -> io::Result<()> {
            let socket = std::path::absolute(socket)?;
            let bytes = socket.as_os_str().as_bytes();
            if bytes.len() > MAX_PROVIDER_PATH_BYTES || bytes.contains(&0) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let pending = self.path.with_file_name(PROVIDER_SOCKET_PENDING);
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&pending)?;
            file.write_all(bytes)?;
            fs::rename(pending, self.path.with_file_name(PROVIDER_SOCKET))
        }

        /// Receive complete local hook reports and submit their protocol evidence.
        pub async fn serve(
            self,
            read_budget: Duration,
            mut submit: impl AsyncFnMut(RecordDeliveryReceiptRequest),
        ) -> io::Result<()> {
            loop {
                let (request, mut peer) = self.receive_for_ack(read_budget).await?;
                submit(request).await;
                let _ = timeout(Duration::from_millis(25), peer.write_all(DURABLE_ACK)).await;
            }
        }

        /// Receive one same-user hook report without retaining the connection.
        pub async fn receive(
            &self,
            read_budget: Duration,
        ) -> io::Result<RecordDeliveryReceiptRequest> {
            self.receive_for_ack(read_budget)
                .await
                .map(|(request, _)| request)
        }

        /// Receive one same-user report and keep the socket for its acknowledgement.
        pub async fn receive_for_ack(
            &self,
            read_budget: Duration,
        ) -> io::Result<(RecordDeliveryReceiptRequest, UnixStream)> {
            loop {
                if let (LocalHookReport::Receipt(request), stream) =
                    self.receive_hook(read_budget).await?
                {
                    return Ok((*request, stream));
                }
            }
        }

        /// Receive same-user hook evidence while retaining the live caller socket.
        pub async fn receive_hook(
            &self,
            read_budget: Duration,
        ) -> io::Result<(LocalHookReport, UnixStream)> {
            loop {
                let (mut stream, _) = self.socket.accept().await.inspect_err(|error| {
                    log_intake_failure("read_report", "accept_failed", None, Some(error.kind()));
                })?;
                if !is_same_user(&stream, self.uid) {
                    log_intake_failure("read_report", "peer_rejected", None, None);
                    continue;
                }
                match timeout(read_budget, read_hook_report(&mut stream)).await {
                    Ok(Ok(request)) => return Ok((request, stream)),
                    Ok(Err(error)) => error.log(),
                    Err(_) => log_intake_failure("read_report", "read_timed_out", None, None),
                }
            }
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = remove_if_present(&self.path.with_file_name(PROVIDER_SOCKET));
            let _ = remove_if_present(&self.path.with_file_name(PROVIDER_SOCKET_PENDING));
            let _ = fs::remove_file(&self.path);
            // A child can retain an inherited descriptor until exec. Release
            // the lock after removing the endpoint, even with that copy open.
            let _ = self.lock.unlock();
        }
    }

    #[derive(Debug, thiserror::Error)]
    enum ReportReadError {
        #[error("could not read the hook report")]
        Read(#[from] io::Error),
        #[error("the hook report exceeds the size limit")]
        TooLarge,
        #[error("the hook report is malformed")]
        Malformed,
    }

    impl ReportReadError {
        fn log(self) {
            let (reason, kind) = match self {
                Self::Read(error) => ("read_failed", Some(error.kind())),
                Self::TooLarge => ("report_too_large", None),
                Self::Malformed => ("unreadable_report", None),
            };
            log_intake_failure("read_report", reason, None, kind);
        }
    }

    /// Identify the same-user peer from the local socket, independent of its request.
    pub fn local_caller_pid(stream: &UnixStream) -> Option<u32> {
        is_same_user(stream, local_uid())
            .then(|| hook_peer_pid(stream))
            .flatten()
    }

    fn hook_peer_pid(stream: &UnixStream) -> Option<u32> {
        #[cfg(target_os = "macos")]
        let pid =
            nix::sys::socket::getsockopt(stream, nix::sys::socket::sockopt::LocalPeerPid).ok()?;
        #[cfg(not(target_os = "macos"))]
        let pid = stream.peer_cred().ok()?.pid()?;
        u32::try_from(pid).ok()
    }

    async fn read_hook_report(
        stream: &mut (impl AsyncRead + Unpin),
    ) -> Result<LocalHookReport, ReportReadError> {
        let mut bytes = Vec::new();
        stream
            .take((MAX_REPORT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() > MAX_REPORT_BYTES {
            return Err(ReportReadError::TooLarge);
        }
        match serde_json::from_slice(&bytes).map_err(|_| ReportReadError::Malformed)? {
            HookWireReport::Receipt(report) => request_from_report(report)
                .map(Box::new)
                .map(LocalHookReport::Receipt)
                .ok_or(ReportReadError::Malformed),
            HookWireReport::Use { seat_use } if seat_use.valid() => {
                Ok(LocalHookReport::Use(seat_use))
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            HookWireReport::Shared { shared_receipt } if !shared_receipt.target.is_empty() => {
                let request =
                    antigravity_start(&shared_receipt.session_id, &shared_receipt.reference)
                        .ok_or(ReportReadError::Malformed)?;
                let target = azami_plugin::worker::TargetId(shared_receipt.target);
                Ok(LocalHookReport::SharedReceipt(Box::new(request), target))
            }
            HookWireReport::Reconnect { reconnect } if reconnect.valid() => {
                Ok(LocalHookReport::Reconnect(reconnect))
            }
            HookWireReport::ResolveTargets { resolve_targets } if resolve_targets.valid() => {
                Ok(LocalHookReport::ResolveTargets(resolve_targets))
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            HookWireReport::Antigravity {
                antigravity_invocation,
                expires,
            } => Ok(LocalHookReport::Antigravity(
                antigravity_invocation,
                expires,
            )),
            _ => Err(ReportReadError::Malformed),
        }
    }

    #[cfg(test)]
    async fn read_report(
        stream: &mut (impl AsyncRead + Unpin),
    ) -> Result<RecordDeliveryReceiptRequest, ReportReadError> {
        match read_hook_report(stream).await? {
            LocalHookReport::Receipt(report) => Ok(*report),
            _ => Err(ReportReadError::Malformed),
        }
    }

    fn request_from_report(report: HookReport<'_>) -> Option<RecordDeliveryReceiptRequest> {
        let short = azami_formation::ShortReference::parse(&report.delivery_id);
        if let Some(short) = short {
            if report.correlation_token != short.to_string() {
                return None;
            }
        } else {
            DeliveryFrame::new(&report.delivery_id, &report.correlation_token)?;
        }
        if report.session_id.trim().is_empty() {
            return None;
        }
        let token_digest = Sha256::digest(report.correlation_token.as_bytes());
        Some(RecordDeliveryReceiptRequest {
            command_id: format!("hook-turn-started:{}", report.delivery_id),
            receipt: DeliveryReceipt {
                delivery_id: report.delivery_id.into_owned(),
                stage: ReceiptStage::TurnStarted.into(),
                source: ReceiptSource::AgentHook.into(),
                ..Default::default()
            }
            .into(),
            hook_evidence: DeliveryHookEvidence {
                session_id: report.session_id.into_owned(),
                token_digest: token_digest.to_vec(),
                ..Default::default()
            }
            .into(),
            require_input_admission: short.is_some(),
            ..Default::default()
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) fn antigravity_start(
        conversation: &str,
        reference: &str,
    ) -> Option<RecordDeliveryReceiptRequest> {
        azami_formation::ShortReference::parse(reference)?;
        request_from_report(HookReport {
            delivery_id: Cow::Borrowed(reference),
            session_id: Cow::Borrowed(conversation),
            correlation_token: Cow::Borrowed(reference),
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[test]
        fn shared_receipt_rejects_another_conversation_in_the_same_window() {
            use super::super::native_input::HookReceiptValidationError as Error;

            let receipt = antigravity_start("original", "12345678").unwrap();
            assert!(verify_shared_session(&receipt, Some("original")).is_ok());
            assert!(matches!(
                verify_shared_session(&receipt, Some("replacement")),
                Err(Error::SessionMismatch)
            ));
            assert!(matches!(
                verify_shared_session(&receipt, None),
                Err(Error::ObservationUnavailable)
            ));
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn shared_receipt_rejects_an_unregistered_sender_with_an_explicit_ack() {
            let (mut sender, mut intake) = UnixStream::pair().unwrap();
            let receipt = antigravity_start("original", "12345678").unwrap();
            let target = azami_plugin::worker::TargetId("terminal".to_owned());
            let result = validate_shared_intake(
                &receipt,
                &target,
                Duration::from_secs(1),
                &mut intake,
                None,
            )
            .await;
            assert!(matches!(
                result,
                Err(super::super::native_input::HookReceiptValidationError::SessionMismatch)
            ));
            let mut ack = [0; 6];
            sender.read_exact(&mut ack).await.unwrap();
            assert_eq!(&ack, SESSION_MISMATCH_ACK);
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        #[tokio::test]
        async fn antigravity_hook_deadline_does_not_renew_an_expired_request() {
            let elapsed = azami_client::suspend_aware_now().unwrap();
            let frame = serde_json::to_vec(&serde_json::json!({
                "antigravity_invocation": {
                    "conversation_id": "00000000-0000-0000-0000-000000000001",
                    "notice": "Azami test notice.",
                },
                "expires": elapsed,
            }))
            .unwrap();
            let LocalHookReport::Antigravity(_, expires) =
                read_hook_report(&mut frame.as_slice()).await.unwrap()
            else {
                panic!("expected a delivery hook");
            };
            assert_eq!(expires, elapsed);
            assert!(antigravity_hook_deadline(expires).is_none());
            assert!(antigravity_hook_deadline(elapsed + Duration::from_secs(60)).is_none());
            let expires = elapsed + HOOK_RECEIPT_BUDGET;
            let before = Instant::now();
            let deadline = antigravity_hook_deadline(expires).unwrap();
            assert!(deadline > before);
            assert!(deadline <= before + HOOK_RECEIPT_BUDGET);
        }

        #[test]
        fn separates_unmarked_use_from_unreadable_and_valid_delivery_markers() {
            assert_eq!(classify_hook_prompt("ordinary input"), HookPrompt::Unmarked);
            for prompt in [
                "body\n\n[azami-delivery:v1 delivery:bad invalid]",
                "body\n\n[azami-delivery:v2 unknown]",
                "body mentions [azami-delivery:v1",
            ] {
                assert_eq!(classify_hook_prompt(prompt), HookPrompt::UnreadableMarker);
            }

            let frame = DeliveryFrame::new("delivery:42", TOKEN).unwrap();
            let prompt = frame.append_to("body");
            assert_eq!(
                classify_hook_prompt(&prompt),
                HookPrompt::Receipt(frame.clone())
            );
            let wrapped = format!(
                "{}{prompt}{}",
                crate::native_input::CLAUDE_MESSAGE_PREFIX,
                crate::native_input::CLAUDE_MESSAGE_SUFFIX,
            );
            assert_eq!(classify_hook_prompt(&wrapped), HookPrompt::Receipt(frame));
        }

        #[test]
        fn distinguishes_claude_completion_envelopes_from_explicit_input() {
            let completion =
                "<task-notification>\n<status>completed</status>\n</task-notification>";
            for prompt in [completion, "<task-notification>\n<truncated"] {
                assert_eq!(
                    classify_hook_prompt(prompt),
                    HookPrompt::AutomaticNotification
                );
            }
            let prefix = crate::native_input::CLAUDE_MESSAGE_PREFIX;
            let suffix = crate::native_input::CLAUDE_MESSAGE_SUFFIX;
            assert_eq!(
                classify_hook_prompt(&format!("{prefix}{completion}{suffix}")),
                HookPrompt::AutomaticNotification
            );
            assert_eq!(
                classify_hook_prompt(&format!("{prefix}Continue the work.{suffix}")),
                HookPrompt::Unmarked
            );
            for prompt in ["<task-notification id=\"new-format\">", "<unknown>", " "] {
                assert_eq!(classify_hook_prompt(prompt), HookPrompt::Unknown);
            }
        }

        #[tokio::test]
        async fn prompt_use_crosses_the_receipt_socket_without_its_body() {
            let root = tempfile::tempdir_in("/tmp").unwrap();
            let path = root.path().join("worker/receipt.sock");
            let listener = Listener::bind(&path).unwrap();
            let budget = Duration::from_secs(2);
            let session = "10000000-0000-4000-8000-000000000000";
            let prompt = "20000000-0000-4000-8000-000000000000";
            let report =
                HookUseReport::from_prompt(session, prompt.into(), "private prompt body").unwrap();
            assert_eq!(
                serde_json::to_value(&report).unwrap(),
                serde_json::json!({"session_id": session, "prompt_id": prompt}),
            );
            let (sent, ()) = tokio::join!(
                forward_use_until(&path, &report, Instant::now() + budget),
                async {
                    let (LocalHookReport::Use(received), mut peer) =
                        listener.receive_hook(budget).await.unwrap()
                    else {
                        panic!("expected use evidence");
                    };
                    assert_eq!(received.prompt_id(), prompt);
                    assert_eq!(hook_peer_pid(&peer), Some(std::process::id()));
                    assert!(!is_same_user(&peer, local_uid().wrapping_add(1)));
                    acknowledge_use(&mut peer).await;
                }
            );
            sent.unwrap();
        }

        const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        #[test]
        fn receipt_socket_uses_the_absolute_runtime_directory_or_a_short_user_path() {
            let explicit = socket_path_for(Some(Path::new("/runtime")), || {
                panic!("the configured runtime directory does not need a user ID")
            });
            assert_eq!(explicit, Path::new("/runtime/azami-hooks/receipt.sock"));

            for runtime in [None, Some(Path::new("")), Some(Path::new("relative"))] {
                let fallback = socket_path_for(runtime, || u32::MAX);
                assert_eq!(
                    fallback,
                    Path::new("/tmp/azami-4294967295-hooks/receipt.sock")
                );
                assert!(std::os::unix::net::SocketAddr::from_pathname(fallback).is_ok());
            }
        }

        #[tokio::test]
        async fn worker_endpoint_binds_while_a_copy_of_the_probe_descriptor_is_still_open() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let endpoint = directory.path().join("worker/receipt.sock");
            drop(Listener::bind(&endpoint).unwrap());
            let file = File::open(endpoint.with_file_name("receipt.lock")).unwrap();
            let inherited = file.try_clone().unwrap();

            assert!(!receipt_lock_is_held(file).unwrap());
            let listener = Listener::bind(&endpoint).expect("the probe must release the lock");
            assert!(worker_running(&endpoint).unwrap());
            drop(inherited);
            drop(listener);
        }

        #[test]
        fn worker_endpoint_retries_a_transient_shared_lock() {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("receipt.lock");
            let exclusive = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .unwrap();
            let mut shared = Some(File::open(&path).unwrap());
            shared.as_ref().unwrap().try_lock_shared().unwrap();
            let mut attempts = 0;
            acquire_receipt_lock(|| {
                attempts += 1;
                let result = exclusive.try_lock();
                if attempts == 1 {
                    assert!(matches!(result, Err(fs::TryLockError::WouldBlock)));
                    drop(shared.take());
                }
                result
            })
            .unwrap();
            assert_eq!(attempts, 2);
        }

        fn report(session: &str) -> HookReport<'_> {
            HookReport {
                delivery_id: Cow::Borrowed("delivery:42"),
                session_id: Cow::Borrowed(session),
                correlation_token: Cow::Borrowed(TOKEN),
            }
        }

        #[test]
        fn sends_only_digest_and_observed_session_with_stable_command_identity() {
            let first = request_from_report(report("observed")).unwrap();
            let retry = request_from_report(report("observed")).unwrap();
            assert_eq!(first, retry);
            let receipt = first.receipt.as_option().unwrap();
            assert_eq!(receipt.delivery_id, "delivery:42");
            assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::TurnStarted));
            assert_eq!(receipt.source.as_known(), Some(ReceiptSource::AgentHook));
            let evidence = first.hook_evidence.as_option().unwrap();
            assert_eq!(evidence.session_id, "observed");
            assert_eq!(
                evidence.token_digest,
                Sha256::digest(TOKEN.as_bytes()).to_vec()
            );
            assert!(!format!("{first:?}").contains(TOKEN));

            let replacement = request_from_report(report("replacement")).unwrap();
            assert_eq!(replacement.command_id, first.command_id);
            assert_ne!(replacement.hook_evidence, first.hook_evidence);
        }

        #[tokio::test]
        async fn hook_receipt_intake_distinguishes_read_validation_and_ack_failures() {
            use std::sync::{Arc, Mutex};

            let root = tempfile::tempdir_in("/tmp").unwrap();
            let path = root.path().join("hooks/receipt.sock");
            let listener = Listener::bind(&path).unwrap();
            let records = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&records);
            crate::diagnostics::with_sink(
                move |_, line| captured.lock().unwrap().push(line),
                async {
                    let (incoming, ()) =
                        tokio::join!(listener.receive_for_ack(Duration::from_secs(1)), async {
                            let mut invalid = UnixStream::connect(&path).await.unwrap();
                            invalid
                                .write_all(b"invalid fixture contents")
                                .await
                                .unwrap();
                            invalid.shutdown().await.unwrap();
                            let mut oversized = UnixStream::connect(&path).await.unwrap();
                            oversized
                                .write_all(&vec![b'x'; MAX_REPORT_BYTES + 1])
                                .await
                                .unwrap();
                            oversized.shutdown().await.unwrap();
                            let mut valid = UnixStream::connect(&path).await.unwrap();
                            valid
                                .write_all(&serde_json::to_vec(&report("private-session")).unwrap())
                                .await
                                .unwrap();
                            valid.shutdown().await.unwrap();
                        });
                    let (request, peer) = incoming.unwrap();
                    assert!(matches!(
                        validate_intake(None, request, Duration::from_secs(1), &peer).await,
                        Err(
                            crate::native_input::HookReceiptValidationError::ObservationUnavailable
                        )
                    ));
                    let (mut writer, reader) = tokio::io::duplex(16);
                    drop(reader);
                    acknowledge_intake(&mut writer).await;
                },
            )
            .await;
            let records = records.lock().unwrap();
            assert_eq!(records.len(), 4);
            for (line, expected) in records.iter().zip([
                serde_json::json!({
                    "event": "hook_receipt_intake_failed",
                    "next_commands": ["azami node show"],
                    "stage": "read_report",
                    "reason": "unreadable_report",
                }),
                serde_json::json!({
                    "event": "hook_receipt_intake_failed",
                    "next_commands": ["azami node show"],
                    "stage": "read_report",
                    "reason": "report_too_large",
                }),
                serde_json::json!({
                    "event": "hook_receipt_intake_failed",
                    "next_commands": ["azami node show"],
                    "stage": "verify_session",
                    "reason": "observation_unavailable",
                    "delivery_id": "delivery:42",
                }),
                serde_json::json!({
                    "event": "hook_receipt_intake_failed",
                    "next_commands": ["azami node show"],
                    "stage": "acknowledge",
                    "reason": "write_failed",
                    "error_kind": io::ErrorKind::BrokenPipe.to_string(),
                }),
            ]) {
                assert_eq!(
                    serde_json::from_str::<serde_json::Value>(line).unwrap(),
                    expected
                );
            }
        }

        #[tokio::test]
        async fn hook_receipt_read_error_logs_the_kind_without_the_reader_detail() {
            struct FailingReader;

            impl AsyncRead for FailingReader {
                fn poll_read(
                    self: std::pin::Pin<&mut Self>,
                    _: &mut std::task::Context<'_>,
                    _: &mut tokio::io::ReadBuf<'_>,
                ) -> std::task::Poll<io::Result<()>> {
                    std::task::Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::ConnectionReset,
                        "private fixture detail",
                    )))
                }
            }

            let (send, mut records) = tokio::sync::mpsc::unbounded_channel();
            crate::diagnostics::with_sink(
                move |priority, line| send.send((priority, line)).unwrap(),
                async { read_report(&mut FailingReader).await.unwrap_err().log() },
            )
            .await;
            let (priority, line) = records.try_recv().unwrap();
            assert_eq!(priority, crate::diagnostics::Priority::Cause);
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&line).unwrap(),
                serde_json::json!({
                    "event": "hook_receipt_intake_failed",
                    "next_commands": ["azami node show"],
                    "stage": "read_report",
                    "reason": "read_failed",
                    "error_kind": io::ErrorKind::ConnectionReset.to_string(),
                })
            );
            assert!(records.try_recv().is_err());
        }

        #[tokio::test]
        async fn owner_only_listener_forwards_framed_reports() {
            // A long TMPDIR can exceed the Unix socket path limit.
            let root = tempfile::tempdir_in("/tmp").unwrap();
            let path = root.path().join("hooks/receipt.sock");
            let listener = Listener::bind(&path).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
            assert!(Listener::bind(&path).is_err());

            let provider_socket = root.path().join("adapter.sock");
            let provider_record = path.with_file_name(PROVIDER_SOCKET);
            listener.publish_provider_socket(&provider_socket).unwrap();
            assert_eq!(
                fs::metadata(&provider_record).unwrap().mode() & 0o777,
                0o600
            );
            assert_eq!(
                active_provider_socket(&path).unwrap().as_deref(),
                Some(provider_socket.as_path())
            );

            // Model a child that inherited the lock descriptor and has not
            // reached exec yet. The Worker still owns the listener lifecycle.
            let inherited_lock = listener.lock.try_clone().unwrap();
            let (send, mut received) = tokio::sync::mpsc::unbounded_channel();
            let service = tokio::spawn(listener.serve(
                Duration::from_secs(3),
                async move |request| {
                    send.send(request).unwrap();
                },
            ));
            forward(&path, "observed", "ordinary prompt").await;
            let lookalike = format!("[azami-delivery:v1 delivery:fake {TOKEN}]");
            forward(
                &path,
                "observed",
                &format!("body\n\n{lookalike}\nmore body"),
            )
            .await;
            let mut incomplete = UnixStream::connect(&path).await.unwrap();
            incomplete
                .write_all(br#"{"delivery_id":"delivery:fake","session_id":"observed"}"#)
                .await
                .unwrap();
            incomplete.shutdown().await.unwrap();
            let prompt = DeliveryFrame::new("delivery:42", TOKEN)
                .unwrap()
                .append_to("body");
            forward(&path, "observed", &prompt).await;
            let accepted = timeout(Duration::from_secs(5), received.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(accepted, request_from_report(report("observed")).unwrap());
            assert!(received.try_recv().is_err());

            service.abort();
            assert!(service.await.unwrap_err().is_cancelled());
            assert!(!path.exists());
            assert!(!provider_record.exists());

            // A Worker killed without running Drop can leave the record behind.
            let mut stale_record = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&provider_record)
                .unwrap();
            stale_record
                .write_all(provider_socket.as_os_str().as_bytes())
                .unwrap();
            assert_eq!(active_provider_socket(&path).unwrap(), None);
            drop(inherited_lock);
            fs::remove_file(provider_record).unwrap();
            fs::remove_file(root.path().join("hooks/receipt.lock")).unwrap();
            fs::remove_dir(root.path().join("hooks")).unwrap();
            fs::remove_dir(root.path()).unwrap();
        }

        #[tokio::test]
        async fn continuation_exclusion_is_independent_of_receipt_acknowledgement() {
            let valid = DeliveryFrame::append_reference("fixture", "0123abcd");
            assert!(matches!(
                classify_hook_prompt(&valid),
                HookPrompt::Receipt(_)
            ));
            let failure = forward_with_connector(
                "fixture",
                &valid,
                Instant::now() + HOOK_RECEIPT_BUDGET,
                async || Err(std::io::ErrorKind::NotFound.into()),
            )
            .await;
            assert!(failure.is_err());
            assert!(matches!(
                classify_hook_prompt(&valid),
                HookPrompt::Receipt(_)
            ));
            for invalid in [
                "body\n\n[azami-delivery:v3 xyz]",
                "body\n\n[azami-delivery:v99 0123abcd]",
            ] {
                assert_eq!(classify_hook_prompt(invalid), HookPrompt::UnreadableMarker);
                forward_with_connector(
                    "fixture",
                    invalid,
                    Instant::now() + HOOK_RECEIPT_BUDGET,
                    async || panic!("unreadable marker must not open a receipt connection"),
                )
                .await
                .unwrap();
            }
            assert_eq!(classify_hook_prompt("ordinary input"), HookPrompt::Unmarked);
        }

        // Refusal orders the replacement. Runner delays must not consume the
        // hook's input budget while it connects to the new listener.
        #[tokio::test(start_paused = true)]
        async fn hook_receipt_reconnects_when_a_stale_socket_is_replaced() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("receipt.sock");
            let _bound = crate::delivery::socket_fixture::bind_without_listening(&path);
            let replacement_path = directory.path().join("next.sock");
            let replacement = UnixListener::bind(&replacement_path).unwrap();
            let prompt = DeliveryFrame::new("delivery:42", TOKEN)
                .unwrap()
                .append_to("body");
            let refused = std::cell::Cell::new(0);
            let hook = forward_with_connector(
                "observed",
                &prompt,
                Instant::now() + HOOK_RECEIPT_BUDGET,
                async || {
                    connect_with_refused_retry(&path, async || {
                        refused.set(refused.get() + 1);
                        fs::rename(&replacement_path, &path).unwrap();
                    })
                    .await
                },
            );
            let worker = async {
                let (mut peer, _) = timeout(Duration::from_secs(2), replacement.accept())
                    .await
                    .expect("hook must retry the refused connection")
                    .unwrap();
                assert_eq!(
                    read_report(&mut peer).await.unwrap(),
                    request_from_report(report("observed")).unwrap()
                );
                peer.write_all(DURABLE_ACK).await.unwrap();
            };
            let (result, ()) = tokio::join!(hook, worker);
            result.unwrap();
            assert_eq!(refused.get(), 1);
        }

        #[tokio::test]
        async fn hook_receipt_does_not_wait_for_an_initially_missing_socket() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("absent.sock");
            let prompt = DeliveryFrame::new("delivery:42", TOKEN)
                .unwrap()
                .append_to("body");
            timeout(
                Duration::from_millis(100),
                forward(&path, "observed", &prompt),
            )
            .await
            .expect("an absent Worker should not keep the hook waiting");
        }

        #[tokio::test]
        async fn hook_receipt_waits_for_the_durable_acknowledgement() {
            let (stream, mut peer) = UnixStream::pair().unwrap();
            let prompt = DeliveryFrame::new("delivery:42", TOKEN)
                .unwrap()
                .append_to("body");
            let hook = forward_with_connector(
                "observed",
                &prompt,
                Instant::now() + HOOK_RECEIPT_BUDGET,
                async || Ok(stream),
            );
            tokio::pin!(hook);

            let request = tokio::select! {
                biased;
                result = &mut hook => panic!("hook completed before acknowledgement: {result:?}"),
                request = read_report(&mut peer) => request,
            };
            assert_eq!(
                request.unwrap(),
                request_from_report(report("observed")).unwrap()
            );
            tokio::select! {
                biased;
                result = &mut hook => panic!("hook completed before acknowledgement: {result:?}"),
                () = std::future::ready(()) => {}
            }

            peer.write_all(DURABLE_ACK).await.unwrap();
            hook.await.unwrap();
        }

        #[tokio::test]
        async fn hook_receipt_does_not_resubmit_when_the_ack_is_missing() {
            let directory = tempfile::tempdir_in("/tmp").unwrap();
            let path = directory.path().join("receipt.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let prompt = DeliveryFrame::new("delivery:42", TOKEN)
                .unwrap()
                .append_to("body");
            let deadline = Instant::now() + Duration::from_millis(150);
            let hook = forward_until(&path, "observed", &prompt, deadline);
            let worker = async {
                let (mut peer, _) = timeout(Duration::from_secs(1), listener.accept())
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    read_report(&mut peer).await.unwrap(),
                    request_from_report(report("observed")).unwrap()
                );
                peer
            };
            let ((), _unacknowledged_peer) = tokio::join!(hook, worker);
            tokio::select! {
                biased;
                result = listener.accept() => panic!("hook attempted a second submission: {result:?}"),
                () = std::future::ready(()) => {}
            }
        }

        #[test]
        fn receipt_store_releases_lock_even_if_a_child_still_has_the_descriptor() {
            let root = tempfile::tempdir().unwrap();
            let origin = "http://127.0.0.1:7420";
            let owner = ReceiptStore::open(root.path(), origin).unwrap();
            // Model the descriptor inherited by a child between fork and exec.
            let inherited_lock = owner.lock.try_clone().unwrap();
            assert!(matches!(
                ReceiptStore::open(root.path(), origin),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock
            ));

            drop(owner);
            let replacement = ReceiptStore::open(root.path(), origin).unwrap();
            drop(inherited_lock);
            assert!(matches!(
                ReceiptStore::open(root.path(), origin),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock
            ));
            drop(replacement);
            assert!(ReceiptStore::open(root.path(), origin).is_ok());
        }

        #[tokio::test]
        async fn saved_hook_receipts_keep_identity_and_isolate_invalid_records() {
            let root = tempfile::tempdir().unwrap();
            let origin = "http://127.0.0.1:7420";
            let mut store = ReceiptStore::open(root.path(), origin).unwrap();
            store.select_node("first-node").unwrap();
            let request = request_from_report(report("observed")).unwrap();
            store.save(&request).unwrap();
            store.save(&request).unwrap();
            let conflicting = request_from_report(report("different")).unwrap();
            assert_eq!(
                store.save(&conflicting).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            let directory = store.node_directory().unwrap();
            let mut corrupt = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(directory.join("broken.receipt"))
                .unwrap();
            corrupt.write_all(b"torn receipt").unwrap();
            drop(corrupt);
            let inherited = store.lock.try_clone().unwrap();
            drop(store);

            let mut store = ReceiptStore::open(root.path(), origin).unwrap();
            drop(inherited);
            assert_eq!(
                store.load().unwrap().as_slice(),
                std::slice::from_ref(&request)
            );
            assert!(directory.join("broken.rejected").exists());
            store.select_node("replaced-node").unwrap();
            assert!(store.load().unwrap().is_empty());
            store.select_node("first-node").unwrap();
            assert_eq!(
                store.load().unwrap().as_slice(),
                std::slice::from_ref(&request)
            );
            store.settle(&request, false).unwrap();
            assert!(store.load().unwrap().is_empty());
            store.save(&request).unwrap();
            store.settle(&request, true).unwrap();
            assert_eq!(
                fs::read_dir(&directory)
                    .unwrap()
                    .filter_map(Result::ok)
                    .filter(|entry| entry
                        .path()
                        .extension()
                        .is_some_and(|ext| ext == "rejected"))
                    .count(),
                2
            );
            drop(store);
            let reopened = ReceiptStore::open(root.path(), origin).unwrap();
            assert!(reopened.load().unwrap().is_empty());
        }

        #[test]
        fn direct_replay_reads_only_the_matching_receipt_without_taking_spool_ownership() {
            let root = tempfile::tempdir().unwrap();
            let origin = "http://127.0.0.1:7420";
            let node = "fixture-node";
            let reference = "1234abcd";
            let mut owner = ReceiptStore::open(root.path(), origin).unwrap();
            owner.select_node(node).unwrap();
            let receipt = request_from_report(HookReport {
                delivery_id: Cow::Borrowed(reference),
                session_id: Cow::Borrowed("session"),
                correlation_token: Cow::Borrowed(reference),
            })
            .unwrap();
            owner.save(&receipt).unwrap();

            let directory = ReceiptStore::replay_directory(root.path(), origin, node).unwrap();
            assert_eq!(
                ReceiptStore::read_direct_replay(&directory, reference).unwrap(),
                Some(receipt.clone())
            );
            assert!(
                ReceiptStore::read_direct_replay(&directory, "1234abce")
                    .unwrap()
                    .is_none()
            );
            assert!(ReceiptStore::replay_directory(root.path(), origin, "other-node").is_none());
            assert_eq!(owner.load().unwrap(), std::slice::from_ref(&receipt));

            let path = directory
                .join(hashed_path(&receipt.command_id))
                .with_extension(LATE_RECEIPT_EXTENSION);
            fs::write(&path, b"corrupt").unwrap();
            assert!(ReceiptStore::read_direct_replay(&directory, reference).is_err());
            assert_eq!(fs::read(path).unwrap(), b"corrupt");
        }

        #[test]
        fn late_receipts_survive_a_v1_spool_scan_and_reload() {
            let root = tempfile::tempdir().unwrap();
            let origin = "http://127.0.0.1:7420";
            let mut store = ReceiptStore::open(root.path(), origin).unwrap();
            store.select_node("fixture-node").unwrap();
            let mut receipt = request_from_report(report("retired-session")).unwrap();
            receipt.require_input_admission = true;
            store.save(&receipt).unwrap();
            let directory = store.node_directory().unwrap();
            let path = directory.join(hashed_path(&receipt.command_id));
            let late_path = path.with_extension(LATE_RECEIPT_EXTENSION);
            let original = fs::read(&late_path).unwrap();
            drop(store);

            // The previous host scans only *.receipt and removes *.pending.
            // Its intake may separately observe the original session again.
            let v1_candidates = fs::read_dir(&directory)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "receipt"))
                .count();
            assert_eq!(v1_candidates, 0);
            let mut observed = receipt.clone();
            observed.require_input_admission = false;
            let payload = ReceiptPayload::from_request(&observed).unwrap();
            let encoded = serde_json::to_vec(&payload).unwrap();
            assert!(
                serde_json::from_slice::<serde_json::Value>(&encoded)
                    .unwrap()
                    .get("require_input_admission")
                    .is_none()
            );
            let legacy = ReceiptRecord {
                version: 1,
                sha256: Sha256::digest(&encoded).into(),
                receipt: payload,
            };
            publish_file(
                &path.with_extension("receipt"),
                &serde_json::to_vec(&legacy).unwrap(),
                local_uid(),
            )
            .unwrap();
            assert_eq!(fs::read(&late_path).unwrap(), original);

            let reopened = ReceiptStore::open(root.path(), origin).unwrap();
            assert_eq!(reopened.load().unwrap(), vec![receipt.clone()]);
            reopened.settle(&receipt, false).unwrap();
            assert!(reopened.load().unwrap().is_empty());
        }

        #[test]
        fn rejected_late_evidence_does_not_settle_a_different_ordinary_receipt() {
            use crate::receipt_host::{ReceiptChild, ReceiptHost, ReceiptSettlement};

            for (ordinary_session, ordinary_digest, settlement) in [
                ("retired-session", vec![8; 32], ReceiptSettlement::Accepted),
                ("another-session", vec![7; 32], ReceiptSettlement::Rejected),
            ] {
                let root = tempfile::tempdir().unwrap();
                let origin = "http://127.0.0.1:7420";
                let mut store = ReceiptStore::open(root.path(), origin).unwrap();
                store.select_node("fixture-node").unwrap();
                let mut late = request_from_report(report("retired-session")).unwrap();
                late.require_input_admission = true;
                late.hook_evidence.get_or_insert_default().token_digest = vec![7; 32];
                store.save(&late).unwrap();

                let mut ordinary = late.clone();
                ordinary.require_input_admission = false;
                let hook = ordinary.hook_evidence.get_or_insert_default();
                hook.session_id = ordinary_session.into();
                hook.token_digest = ordinary_digest;
                let key = store
                    .node_directory()
                    .unwrap()
                    .join(hashed_path(&ordinary.command_id));
                let ordinary_path = key.with_extension(RECEIPT_EXTENSION);
                store.save(&ordinary).unwrap();
                let saved_ordinary = fs::read(&ordinary_path).unwrap();
                let saved_late = fs::read(key.with_extension(LATE_RECEIPT_EXTENSION)).unwrap();

                let host = ReceiptHost::new(store).unwrap();
                let child = ReceiptChild {
                    origin: origin.into(),
                    node: "fixture-node".into(),
                    instance: "child".into(),
                    generation: "current".into(),
                };
                host.attach(child.clone()).unwrap();
                let claim = host.claim(&child).unwrap().unwrap();
                assert_eq!(claim.request(), &late);
                host.confirm_classified(&claim, ReceiptSettlement::Rejected)
                    .unwrap();
                assert_eq!(fs::read(&ordinary_path).unwrap(), saved_ordinary);
                assert_eq!(
                    fs::read(key.with_extension("late-rejected")).unwrap(),
                    saved_late
                );
                assert!(!key.with_extension("rejected").exists());

                let claim = host.claim(&child).unwrap().unwrap();
                assert_eq!(claim.request(), &ordinary);
                assert_eq!(claim.request().command_id, late.command_id);
                let rejected = settlement == ReceiptSettlement::Rejected;
                host.confirm_classified(&claim, settlement).unwrap();
                assert!(host.claim(&child).unwrap().is_none());
                assert!(!ordinary_path.exists());
                let ordinary_rejection = key.with_extension("rejected");
                if rejected {
                    assert_eq!(fs::read(ordinary_rejection).unwrap(), saved_ordinary);
                } else {
                    assert!(!ordinary_rejection.exists());
                }
                assert_eq!(
                    fs::read(key.with_extension("late-rejected")).unwrap(),
                    saved_late
                );
            }
        }

        #[test]
        fn early_marked_receipt_moves_out_of_the_v1_scan_before_forwarding() {
            let root = tempfile::tempdir().unwrap();
            let mut store = ReceiptStore::open(root.path(), "http://127.0.0.1:7420").unwrap();
            store.select_node("fixture-node").unwrap();
            let mut request = request_from_report(report("retired-session")).unwrap();
            request.require_input_admission = true;
            let payload = ReceiptPayload::from_request(&request).unwrap();
            let encoded = serde_json::to_vec(&payload).unwrap();
            let early = ReceiptRecord {
                version: 1,
                sha256: Sha256::digest(&encoded).into(),
                receipt: payload,
            };
            let path = store
                .node_directory()
                .unwrap()
                .join(hashed_path(&request.command_id));
            let legacy = path.with_extension(RECEIPT_EXTENSION);
            publish_file(&legacy, &serde_json::to_vec(&early).unwrap(), local_uid()).unwrap();
            assert_eq!(store.load().unwrap(), vec![request.clone()]);
            assert!(!legacy.exists());
            assert!(path.with_extension(LATE_RECEIPT_EXTENSION).exists());
            assert_eq!(store.load().unwrap(), vec![request]);
        }

        #[test]
        fn rejects_empty_session_or_malformed_token_before_sending() {
            assert!(request_from_report(report(" ")).is_none());
            let mut malformed = report("observed");
            malformed.correlation_token = Cow::Borrowed("invalid");
            assert!(request_from_report(malformed).is_none());
        }
    }
}

#[cfg(all(test, unix))]
#[path = "../../../tests/support/executable.rs"]
mod executable_fixture;
