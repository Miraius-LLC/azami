//! Schedule whole-body delivery in arrival order for each target.

use std::{
    collections::{HashMap, HashSet, VecDeque, hash_map::Entry},
    future::{Future, pending},
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use azami_agent_runtime::AgentCatalog;
use azami_client::{
    ClientError, ConnectedWorker, Delivery, DeliveryAction, DirectDeliveryOutcome,
    DirectDeliveryRoute, DirectStart, ReportDirectDeliveryOutcomeRequest,
};
#[cfg(unix)]
use azami_plugin::{SessionId, Submission};
use azami_plugin::{SubmissionOutcome, TargetId, WorkerHost};
use tokio::{task::JoinSet, time::sleep};

use crate::{
    delivery::DirectInput,
    diagnostics::{Priority, emit},
    host::ObservationPayload,
};

#[cfg(unix)]
use crate::delivery::DirectWindowError;

const FIRST_RETRY: Duration = Duration::from_millis(250);
const REPLY_LOST_RETRY: Duration = Duration::from_secs(3);
const SAVED_RECEIPT_READ_BUDGET: Duration = Duration::from_secs(5);
#[cfg(unix)]
const INPUT_RECEIPT_CHECK_BUDGET: Duration = Duration::from_millis(100);
const MAX_RETRY: Duration = Duration::from_secs(30);
#[cfg(unix)]
const CODEX_THREAD_MISSING: &str = "The recipient's Codex conversation could not be verified.";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AttemptOutcome {
    Complete,
    Retry,
    RetryReceiptCheck,
    RetryUnconfirmed,
    CodexRetryUnconfirmed,
    #[cfg(unix)]
    CodexQueueAccepted,
    #[cfg(any(unix, test))]
    Uncertain,
    #[cfg(any(unix, test))]
    RecheckOnReconnect,
    #[cfg(unix)]
    AwaitCodexEndpoint,
    #[cfg(unix)]
    AwaitCodexTurn,
}

impl AttemptOutcome {
    fn is_unconfirmed(&self) -> bool {
        match self {
            Self::RetryUnconfirmed | Self::CodexRetryUnconfirmed => true,
            #[cfg(any(unix, test))]
            Self::Uncertain | Self::RecheckOnReconnect => true,
            _ => false,
        }
    }

    fn ends_attempt(&self) -> bool {
        match self {
            Self::Complete => true,
            #[cfg(any(unix, test))]
            Self::Uncertain | Self::RecheckOnReconnect => true,
            _ => false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum DirectFailure {
    #[error("Could not confirm input at the verified owned conversation.")]
    OwnedUnconfirmed,
    #[error("The delivery did not include a body.")]
    MissingBody,
    #[cfg(unix)]
    #[error(transparent)]
    Window(DirectWindowError),
    #[cfg(unix)]
    #[error("Could not submit the delivery to the recipient's window.")]
    WindowUnavailable,
    #[error("{}", azami_formation::message::DIRECT_AGENT_UNAVAILABLE)]
    AgentUnavailable,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[error("{}", azami_formation::message::DIRECT_RECEIVER_BUSY)]
    SharedReceiverBusy,
    #[cfg(unix)]
    #[error("The agent could not accept input through its native route.")]
    NativeUnavailable,
    #[cfg(unix)]
    #[error("Input timed out on the agent's native route.")]
    NativeDeadline,
    #[cfg(unix)]
    #[error("The agent refused input on its native route.")]
    NativeRefused,
    #[cfg(unix)]
    #[error("The recipient's conversation changed before input.")]
    NativeSessionChanged,
    #[cfg(unix)]
    #[error("The agent's native route did not confirm input.")]
    NativeUnconfirmed,
    #[cfg(unix)]
    #[error("Codex did not confirm input.")]
    CodexUnconfirmed,
    #[cfg(unix)]
    #[error("Codex queued the delivery but its start is unconfirmed.")]
    CodexAwaitingPickup,
    #[cfg(unix)]
    #[error("Could not confirm input in the original conversation.")]
    CodexTurnPending,
    #[cfg(unix)]
    #[error("{CODEX_THREAD_MISSING}")]
    CodexThreadMissing,
    #[cfg(unix)]
    #[error("Could not confirm delivery. The body may already be in the recipient's window.")]
    Uncertain,
    #[cfg(unix)]
    #[error("Could not confirm input in the original conversation.")]
    CodexRecheckOnReconnect,
    #[cfg(unix)]
    #[error("Could not confirm input while the Codex endpoint was unavailable.")]
    CodexEndpointUnavailable,
    #[cfg(unix)]
    #[error("{}", azami_formation::message::CODEX_ENDPOINT_CONFIRMATION_EXPIRED)]
    CodexEndpointWaitExpired,
}

fn disposition(outcome: &Result<(), DirectFailure>) -> AttemptOutcome {
    match outcome {
        #[cfg(unix)]
        Err(DirectFailure::Window(
            DirectWindowError::Unavailable | DirectWindowError::CodexUnavailable,
        )) => AttemptOutcome::Retry,
        #[cfg(unix)]
        Err(DirectFailure::Window(DirectWindowError::SavedStartReceipt)) => {
            AttemptOutcome::RecheckOnReconnect
        }
        #[cfg(unix)]
        Err(DirectFailure::Window(DirectWindowError::ReceiptCheckUnavailable)) => {
            AttemptOutcome::RetryReceiptCheck
        }
        Err(DirectFailure::OwnedUnconfirmed) => AttemptOutcome::RetryUnconfirmed,
        Err(DirectFailure::AgentUnavailable) => AttemptOutcome::Retry,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        // The server already waits for this receiver's next idle observation.
        Err(DirectFailure::SharedReceiverBusy) => AttemptOutcome::Complete,
        #[cfg(unix)]
        Err(
            DirectFailure::WindowUnavailable
            | DirectFailure::NativeUnavailable
            | DirectFailure::NativeDeadline
            | DirectFailure::NativeRefused,
        ) => AttemptOutcome::Retry,
        #[cfg(unix)]
        Err(DirectFailure::NativeUnconfirmed) => AttemptOutcome::RetryUnconfirmed,
        #[cfg(unix)]
        Err(DirectFailure::CodexUnconfirmed | DirectFailure::CodexAwaitingPickup) => {
            AttemptOutcome::CodexRetryUnconfirmed
        }
        #[cfg(unix)]
        Err(DirectFailure::Uncertain) => AttemptOutcome::Uncertain,
        #[cfg(unix)]
        Err(DirectFailure::CodexRecheckOnReconnect | DirectFailure::CodexEndpointWaitExpired) => {
            AttemptOutcome::RecheckOnReconnect
        }
        #[cfg(unix)]
        Err(DirectFailure::CodexEndpointUnavailable) => AttemptOutcome::AwaitCodexEndpoint,
        #[cfg(unix)]
        Err(DirectFailure::CodexTurnPending) => AttemptOutcome::AwaitCodexTurn,
        _ => AttemptOutcome::Complete,
    }
}

pub(super) async fn submit(
    worker: &ConnectedWorker,
    input: Option<(&dyn WorkerHost, &AgentCatalog)>,
    offer: Delivery,
    retrying: bool,
    tracking: DirectTracking,
    budget: Duration,
) -> Result<AttemptOutcome, ClientError> {
    if *tracking.cancelled.borrow() {
        return Ok(AttemptOutcome::Complete);
    }
    if crate::delivery::is_codex_delivery_check(&offer) {
        #[cfg(unix)]
        if let Some((host, agents)) = input.filter(|_| worker.supports_codex_delivery_checks()) {
            let window = offer.window_id.as_deref().unwrap_or_default();
            if let Some(loaded) = crate::delivery::native_input::check_codex_delivery(
                host,
                agents,
                (&offer.pane_id, window, &offer.expected_session_id),
            )
            .await
                && !*tracking.cancelled.borrow()
            {
                use azami_client::{CodexDeliveryCheck, codex_delivery_check::State};
                worker
                    .report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
                        delivery_id: offer.delivery_id,
                        route: DirectDeliveryRoute::SessionQueue.into(),
                        window_id: offer.window_id,
                        codex_check: CodexDeliveryCheck {
                            state: (if loaded {
                                State::Loaded
                            } else {
                                State::StillUnloaded
                            })
                            .into(),
                            session_id: offer.expected_session_id,
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    })
                    .await?;
            }
        }
        return Ok(AttemptOutcome::Complete);
    }
    if offer.action.as_known() == Some(DeliveryAction::FirstInput) {
        return report_first_input(
            worker,
            input.map(|(host, _)| host),
            offer,
            &tracking,
            budget,
        )
        .await;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(process) = offer.socket_process {
        if let Ok(Some(process)) = tokio::task::spawn_blocking(move || {
            (socket_process_ended(&process) == Some(true)).then_some(process)
        })
        .await
        {
            sleep(super::READER_GATE_MAX_DELAY).await;
            if let Some(receipt) = &tracking.receipt {
                let _ = tokio::time::timeout(Duration::from_secs(60), async {
                    while receipt.found().await != Some(false) {
                        sleep(super::READER_GATE_MAX_DELAY).await;
                    }
                })
                .await;
            }
            worker
                .report_direct_delivery_outcome(ReportDirectDeliveryOutcomeRequest {
                    delivery_id: offer.delivery_id,
                    socket_process: Some(process),
                    socket_process_ended: true,
                    ..Default::default()
                })
                .await?;
        }
        return Ok(AttemptOutcome::Complete);
    }
    let started = &tracking.started;
    let (route, outcome) = if let Some(route) = started.route() {
        (route, Ok(()))
    } else if let Some(placement) = offer.owned_message_placement.as_deref() {
        let mut cancelled = tracking.cancelled.subscribe();
        let outcome = if let Some(((host, _), message, window)) = input
            .zip(offer.message.as_option())
            .zip(offer.window_id.as_deref())
            .map(|((input, message), window)| (input, message, window))
            && worker.supports_owned_message_delivery()
            && azami_client::ExternalSession::classify(&offer.expected_session_id).is_owned_codex()
            && offer.owned_binding_revision.is_some()
            && !offer.short_reference.is_empty()
        {
            let read_only = tracking.retransmission || offer.retransmission;
            let expires = if read_only {
                offer.body_expires_at_unix_ms
            } else {
                None
            };
            let Some(deadline) =
                bounded_body_deadline(expires, (SystemTime::now(), Instant::now()), budget)
            else {
                return Ok(AttemptOutcome::Complete);
            };
            let target = TargetId(offer.pane_id.clone());
            let body = if read_only {
                String::new()
            } else {
                emit(
                    Priority::Routine,
                    format_args!("Submitting owned Message {}", offer.delivery_id),
                );
                rendered_body(&offer, &message.body, false)
            };
            tokio::select! {
                    biased;
                    _ = cancelled.wait_for(|cancelled| *cancelled) => return Ok(AttemptOutcome::Complete),
                    result = host.submit_owned_message(azami_plugin::worker::OwnedMessageSubmission {
                        target: &target,
                        window,
                        session: &offer.expected_session_id,
                        generation: worker.generation(),
                        team: &offer.run_id,
                        member: &offer.member_id,
                        placement,
                        reference: &offer.short_reference,
                        body: &body,
                        read_only,
                        deadline,
                    }) => match result {
                        SubmissionOutcome::ConfirmedHandoff(_) => Ok(()),
                        _ if read_only => Err(DirectFailure::OwnedUnconfirmed),
                        SubmissionOutcome::Uncertain => Err(DirectFailure::OwnedUnconfirmed),
                        _ => Err(DirectFailure::AgentUnavailable),
                    },
            }
        } else {
            Err(DirectFailure::AgentUnavailable)
        };
        (DirectDeliveryRoute::SessionSocket, outcome)
    } else {
        match input {
            #[cfg(unix)]
            Some((host, agents)) => {
                submit_body(worker, host, agents, &offer, budget, &tracking).await
            }
            #[cfg(not(unix))]
            Some(_) if offer.message.as_option().is_none() => (
                DirectDeliveryRoute::Unspecified,
                Err(DirectFailure::MissingBody),
            ),
            #[cfg(not(unix))]
            Some(_) => submit_current(std::future::ready(DirectInput::Unobserved)).await,
            None => (
                DirectDeliveryRoute::Unspecified,
                Err(DirectFailure::AgentUnavailable),
            ),
        }
    };
    report_attempt(worker, offer, retrying, &tracking, (route, outcome)).await
}

async fn report_attempt(
    worker: &ConnectedWorker,
    offer: Delivery,
    retrying: bool,
    tracking: &DirectTracking,
    (route, outcome): (DirectDeliveryRoute, Result<(), DirectFailure>),
) -> Result<AttemptOutcome, ClientError> {
    let started = &tracking.started;
    let (route, outcome) = started
        .route()
        .map_or((route, outcome), |route| (route, Ok(())));
    if *tracking.cancelled.borrow() {
        return Ok(AttemptOutcome::Complete);
    }
    #[cfg(unix)]
    if let Some(deadline) = tracking.socket_recheck_deadline
        && match &outcome {
            Err(DirectFailure::Uncertain) if route == DirectDeliveryRoute::SessionSocket => {
                tokio::time::Instant::now() < deadline
            }
            Err(DirectFailure::Window(DirectWindowError::SavedStartReceipt)) => true,
            _ => false,
        }
    {
        return Ok(AttemptOutcome::RetryUnconfirmed);
    }
    let message = offer
        .message
        .as_option()
        .is_some_and(|message| message.message_id.starts_with("message:"));
    #[cfg(unix)]
    let outcome = if matches!(
        outcome,
        Err(DirectFailure::NativeSessionChanged
            | DirectFailure::Window(DirectWindowError::ClaudeConversationAdvanced))
    ) && (offer.retransmission || tracking.retransmission)
    {
        Err(DirectFailure::NativeUnconfirmed)
    } else if !message
        && matches!(
            outcome,
            Err(DirectFailure::Window(
                DirectWindowError::ClaudeConversationAdvanced
            ))
        )
    {
        Err(DirectFailure::NativeSessionChanged)
    } else {
        outcome
    };
    // The read can still confirm delivery when its heartbeat arrives after the wait.
    #[cfg(unix)]
    let (route, outcome) = match outcome {
        Err(error)
            if !matches!(
                error,
                DirectFailure::CodexAwaitingPickup
                    | DirectFailure::CodexUnconfirmed
                    | DirectFailure::CodexTurnPending
                    | DirectFailure::Window(DirectWindowError::SavedStartReceipt)
            ) && tracking
                .endpoint_wait_deadline
                .is_some_and(|deadline| tokio::time::Instant::now() >= deadline) =>
        {
            (
                DirectDeliveryRoute::SessionQueue,
                Err(DirectFailure::CodexEndpointWaitExpired),
            )
        }
        outcome => (route, outcome),
    };
    let rechecking = message && (offer.retransmission || tracking.retransmission);
    let disposition =
        if message && !rechecking && matches!(outcome, Err(DirectFailure::AgentUnavailable)) {
            AttemptOutcome::Complete
        } else {
            disposition(&outcome)
        };
    if disposition == AttemptOutcome::RetryReceiptCheck {
        // This attempt wrote nothing. An earlier attempt can still have a
        // saved Receipt, so keep the same offer and retry the check locally.
        return Ok(disposition);
    }
    let awaiting_endpoint = match disposition {
        #[cfg(unix)]
        AttemptOutcome::AwaitCodexEndpoint | AttemptOutcome::AwaitCodexTurn => {
            if retrying && !message {
                return Ok(disposition);
            }
            true
        }
        _ => false,
    };
    #[cfg(any(unix, test))]
    if disposition == AttemptOutcome::Uncertain {
        tracking.window.remember_uncertain(&offer);
    }
    emit(
        Priority::Routine,
        format_args!(
            "{}",
            serde_json::json!({
                "event": "direct_delivery_attempt",
                "delivery_id": offer.delivery_id,
                "route": format!("{route:?}"),
                "outcome": if outcome.is_ok() { "handed_off" } else if awaiting_endpoint || disposition.is_unconfirmed() {
                    "unconfirmed"
                } else { "not_handed_off" },
            })
        ),
    );
    #[cfg(unix)]
    if message && matches!(outcome, Err(DirectFailure::CodexAwaitingPickup)) {
        if let Some(report) = &tracking.end_report {
            report.lock().unwrap().route = route.into();
        }
        if route == DirectDeliveryRoute::CodexQueued
            && worker.supports_codex_awaiting_pickup()
            && !tracking
                .queue_reported
                .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return Ok(AttemptOutcome::CodexQueueAccepted);
        }
        // Keep the offer open for read-only reconciliation or the original Receipt.
        return Ok(AttemptOutcome::CodexRetryUnconfirmed);
    }
    let mut disposition = disposition;
    if matches!(disposition, AttemptOutcome::Retry)
        && message
        && !offer.retransmission
        && !tracking.retransmission
    {
        if !retrying {
            // Keep the Server's offer unresolved while the local retry can submit.
            if let (Some(report), Err(reason)) = (&tracking.end_report, &outcome) {
                let mut report = report.lock().unwrap();
                report.outcome = DirectDeliveryOutcome::NotHandedOff.into();
                report.route = route.into();
                report.reason = reason.to_string();
            }
            return Ok(disposition);
        }
        disposition = AttemptOutcome::Complete;
    } else if retrying
        && (matches!(disposition, AttemptOutcome::Retry)
            || (disposition == AttemptOutcome::RetryUnconfirmed && tracking.retransmission))
    {
        return Ok(disposition);
    }
    #[cfg(unix)]
    let codex_held = message
        && !rechecking
        && matches!(outcome, Err(DirectFailure::CodexThreadMissing))
        && worker.supports_codex_delivery_checks();
    #[cfg(not(unix))]
    let codex_held = false;
    if codex_held {
        // End this input attempt before the Server can issue the next offer.
        tracking.cancelled.send_replace(true);
    }
    let (outcome, reason) = match outcome {
        Ok(()) if offer.owned_message_placement.is_some() => {
            (DirectDeliveryOutcome::OwnedMessageReceived, String::new())
        }
        Ok(()) => (DirectDeliveryOutcome::HandedOff, String::new()),
        Err(reason) if awaiting_endpoint || disposition.is_unconfirmed() || rechecking => {
            (DirectDeliveryOutcome::InputUnknown, reason.to_string())
        }
        Err(reason) => (DirectDeliveryOutcome::NotHandedOff, reason.to_string()),
    };
    let reconciliation_pending = (outcome == DirectDeliveryOutcome::InputUnknown
        && matches!(
            route,
            DirectDeliveryRoute::SessionQueue | DirectDeliveryRoute::CodexQueued
        ))
    .then_some(awaiting_endpoint || disposition == AttemptOutcome::CodexRetryUnconfirmed);
    let mut report = ReportDirectDeliveryOutcomeRequest {
        delivery_id: offer.delivery_id,
        outcome: outcome.into(),
        route: route.into(),
        reason,
        window_id: offer.window_id,
        codex_check: codex_held
            .then(|| azami_client::CodexDeliveryCheck {
                state: azami_client::codex_delivery_check::State::HeldBeforeInput.into(),
                ..Default::default()
            })
            .into(),
        direct_offer_reference: offer.direct_offer_reference,
        reconciliation_pending,
        socket_process: tracking.socket_process.get().cloned(),
        ..Default::default()
    };
    if disposition.ends_attempt()
        && let Some(end_report) = &tracking.end_report
    {
        report.reconciliation_pending = Some(false);
        *end_report.lock().unwrap() = report;
    } else if reconciliation_pending == Some(true) {
        if let Some(end) = &tracking.end_report {
            end.lock().unwrap().route = route.into();
        }
        return report_continuing_offer(worker, report, disposition).await;
    } else {
        worker.report_direct_delivery_outcome(report).await?;
    }
    Ok(disposition)
}

async fn report_continuing_offer(
    worker: &ConnectedWorker,
    report: ReportDirectDeliveryOutcomeRequest,
    disposition: AttemptOutcome,
) -> Result<AttemptOutcome, ClientError> {
    match worker.report_direct_delivery_outcome(report).await {
        // The Server no longer tracks this offer. Keep the subscription open.
        Err(error) if error.code() == "direct_delivery_offer_unavailable" => {
            Ok(AttemptOutcome::Complete)
        }
        // The same offer can keep reconciling with its original reference.
        // A missing outcome acknowledgement must not interrupt other input.
        Err(ClientError::DeadlineExceeded) => Ok(disposition),
        result => result.map(|()| disposition),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn socket_process_ended(proof: &str) -> Option<bool> {
    use azami_plugin::unix_process::{LaunchState, launch_state, worker_effective_uid};
    let (pid, proof) = proof.split_once(':')?;
    let (start, launch) = proof.split_once(':')?;
    let process = (pid.parse().ok()?, start.parse().ok()?);
    let current = crate::host::foreground_launch(process)?;
    Some(
        launch.len() == 64
            && launch.bytes().all(|byte| byte.is_ascii_hexdigit())
            && (current != launch
                || launch_state(process, worker_effective_uid()?) == LaunchState::Ended),
    )
}

fn unconfirmed_end(offer: &Delivery) -> ReportDirectDeliveryOutcomeRequest {
    ReportDirectDeliveryOutcomeRequest {
        delivery_id: offer.delivery_id.clone(),
        window_id: offer.window_id.clone(),
        direct_offer_reference: offer.direct_offer_reference.clone(),
        route: if offer.action.as_known() == Some(DeliveryAction::FirstInput) {
            DirectDeliveryRoute::FirstInput.into()
        } else {
            Default::default()
        },
        outcome: DirectDeliveryOutcome::InputUnknown.into(),
        reason: "Could not confirm input before the Worker stopped handling the offer.".into(),
        reconciliation_pending: Some(false),
        ..Default::default()
    }
}

async fn report_first_input(
    worker: &ConnectedWorker,
    host: Option<&dyn WorkerHost>,
    offer: Delivery,
    tracking: &DirectTracking,
    budget: Duration,
) -> Result<AttemptOutcome, ClientError> {
    let outcome = if offer.retransmission || tracking.retransmission {
        SubmissionOutcome::Uncertain
    } else if let Some((((host, window), message), deadline)) = host
        .zip(offer.window_id.as_deref())
        .zip(offer.message.as_option())
        .zip(bounded_body_deadline(
            offer.body_expires_at_unix_ms,
            (SystemTime::now(), Instant::now()),
            budget,
        ))
    {
        let mut cancelled = tracking.cancelled.subscribe();
        if let Some(report) = &tracking.end_report {
            *report.lock().unwrap() = unconfirmed_end(&offer);
        }
        let target = TargetId(offer.pane_id.clone());
        #[cfg(unix)]
        let text = if offer.assignment_id.is_empty() {
            rendered_body(&offer, &message.body, false)
        } else {
            crate::delivery::native_input::render_first_task(&offer)?
        };
        #[cfg(not(unix))]
        let text = rendered_body(&offer, &message.body, false);
        tokio::select! {
            biased;
            _ = cancelled.wait_for(|value| *value) => return Ok(AttemptOutcome::Complete),
            outcome = host.submit_first_input(
                &target,
                window,
                &text,
                deadline,
            ) => outcome,
        }
    } else {
        SubmissionOutcome::Unavailable
    };
    let (outcome, reason) = match outcome {
        SubmissionOutcome::ConfirmedHandoff(_) => (DirectDeliveryOutcome::HandedOff, String::new()),
        SubmissionOutcome::Uncertain => (
            DirectDeliveryOutcome::InputUnknown,
            "Could not confirm the first window input.".to_owned(),
        ),
        _ => (
            DirectDeliveryOutcome::NotHandedOff,
            "The window is not ready for its first input.".to_owned(),
        ),
    };
    let mut report = unconfirmed_end(&offer);
    report.route = DirectDeliveryRoute::FirstInput.into();
    report.outcome = outcome.into();
    report.reason = reason;
    if let Some(end) = &tracking.end_report {
        *end.lock().unwrap() = report;
    } else {
        worker.report_direct_delivery_outcome(report).await?;
    }
    Ok(AttemptOutcome::Complete)
}

fn bounded_body_deadline(
    expires_ms: Option<i64>,
    (wall, monotonic): (SystemTime, Instant),
    budget: Duration,
) -> Option<Instant> {
    let remaining = if let Some(expires) = expires_ms {
        let expires =
            UNIX_EPOCH.checked_add(Duration::from_millis(u64::try_from(expires).ok()?))?;
        let remaining = expires.duration_since(wall).ok()?;
        remaining.min(budget)
    } else {
        budget
    };
    (!remaining.is_zero()).then(|| monotonic + remaining)
}

fn rendered_body(offer: &Delivery, raw: &str, retransmission: bool) -> String {
    let message = offer.message.as_option().expect("Message payload");
    let mut body = if retransmission || offer.retransmission {
        format!("[再送 / Resent delivery {}]\n\n{}", offer.delivery_id, raw)
    } else {
        raw.to_owned()
    };
    if offer.delivery_id.starts_with("delivery:message:")
        && !message.operator_sender
        && let Some(reply) = azami_message::formation::message_reply_command(
            &message.source_team_id,
            &message.source_member_id,
            &offer.run_id,
            &offer.member_id,
        )
    {
        body = format!("{reply}\n\n{body}");
    }
    if offer.short_reference.is_empty() {
        body
    } else {
        azami_message::DeliveryFrame::append_reference(&body, &offer.short_reference)
    }
}

#[cfg(unix)]
async fn submit_body(
    worker: &ConnectedWorker,
    host: &dyn WorkerHost,
    agents: &AgentCatalog,
    offer: &Delivery,
    budget: Duration,
    tracking: &DirectTracking,
) -> (DirectDeliveryRoute, Result<(), DirectFailure>) {
    let Some(message) = offer.message.as_option() else {
        return (
            DirectDeliveryRoute::Unspecified,
            Err(DirectFailure::MissingBody),
        );
    };
    let target = TargetId(offer.pane_id.clone());
    let deadline = Instant::now() + budget;
    let text = rendered_body(offer, &message.body, tracking.retransmission);
    let native = async {
        use crate::delivery::native_input::CodexReconciliation;
        use sha2::{Digest, Sha256};

        let digest = Sha256::digest(offer.short_reference.as_bytes()).into();
        let reconciliation = if tracking.codex_unconfirmed && message.body.is_empty() {
            CodexReconciliation::WaitForListener
        } else if tracking.retransmission || offer.retransmission {
            CodexReconciliation::Check
        } else {
            CodexReconciliation::None
        };
        let input = crate::delivery::native_input::try_direct_input(
            host,
            agents,
            offer,
            &target,
            &text,
            (
                deadline,
                reconciliation,
                tracking.codex_unconfirmed
                    || (reconciliation != CodexReconciliation::None
                        && (message.message_id.starts_with("message:")
                            || offer.delivery_id.starts_with("delivery:report:"))),
                &tracking.history_scans,
                Some(worker),
                Some((tracking.cancelled.subscribe(), tracking.started.as_ref())),
            ),
            (
                |session: &str, route| {
                    if *tracking.cancelled.borrow() {
                        return false;
                    }
                    worker.watch_direct_start(
                        &offer.short_reference,
                        digest,
                        session,
                        route,
                        &tracking.started,
                    );
                    tracking.started.route().is_none() && !*tracking.cancelled.borrow()
                },
                || check_saved_receipt(tracking.receipt.as_ref(), deadline),
            ),
        )
        .await;
        if let DirectInput::Native(_, SubmissionOutcome::ConfirmedHandoff(evidence)) = &input
            && let Some(process) = &evidence.socket_process
        {
            let _ = tracking.socket_process.set(process.clone());
        }
        input
    };
    submit_current(native, async {
        if reconnect_message_check(offer) {
            return Ok(SubmissionOutcome::Uncertain);
        }
        if tracking.started.route().is_some() || *tracking.cancelled.borrow() {
            return Ok(SubmissionOutcome::Unavailable);
        }
        let Some(window_id) = offer
            .window_id
            .as_deref()
            .filter(|id| !id.is_empty() && id.len() <= 256)
        else {
            return Ok(SubmissionOutcome::Unavailable);
        };
        let deadline = Instant::now() + budget;
        check_saved_receipt(tracking.receipt.as_ref(), deadline)
            .await
            .map_err(DirectFailure::Window)?;
        if tracking.started.route().is_some() || *tracking.cancelled.borrow() {
            return Ok(SubmissionOutcome::Unavailable);
        }
        Ok(host
            .submit_to_window(
                Submission {
                    target: &target,
                    expected_session: &SessionId(String::new()),
                    text: &text,
                    deadline,
                },
                window_id,
            )
            .await)
    })
    .await
}

type ReceiptCheck = dyn Fn() -> Pin<Box<dyn Future<Output = Option<bool>> + Send>> + Send + Sync;

#[derive(Clone)]
pub(super) struct ReceiptProbe(Arc<ReceiptCheck>);

impl ReceiptProbe {
    pub(super) fn from_replay(directory: std::path::PathBuf, reference: String) -> Self {
        Self::new(move || {
            let directory = directory.clone();
            let reference = reference.clone();
            async move {
                #[cfg(unix)]
                return tokio::task::spawn_blocking(move || {
                    crate::hook_receipts::ReceiptStore::read_direct_replay(&directory, &reference)
                        .ok()
                        .map(|receipt| receipt.is_some())
                })
                .await
                .ok()
                .flatten();
                #[cfg(not(unix))]
                {
                    let _ = (directory, reference);
                    Some(false)
                }
            }
        })
    }

    pub(super) fn new<F: Future<Output = Option<bool>> + Send + 'static>(
        check: impl Fn() -> F + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(move || Box::pin(check())))
    }

    async fn found(&self) -> Option<bool> {
        (self.0)().await
    }
}

#[cfg(unix)]
async fn check_saved_receipt(
    receipt: Option<&ReceiptProbe>,
    deadline: Instant,
) -> Result<(), DirectWindowError> {
    let Some(receipt) = receipt else {
        return Ok(());
    };
    let cutoff = tokio::time::Instant::from_std(deadline)
        .min(tokio::time::Instant::now() + INPUT_RECEIPT_CHECK_BUDGET);
    match tokio::time::timeout_at(cutoff, receipt.found()).await {
        Ok(Some(false)) => Ok(()),
        Ok(Some(true)) => Err(DirectWindowError::SavedStartReceipt),
        Ok(None) | Err(_) => Err(DirectWindowError::ReceiptCheckUnavailable),
    }
}

async fn submit_current(
    native: impl Future<Output = DirectInput>,
    #[cfg(unix)] terminal: impl Future<Output = Result<SubmissionOutcome, DirectFailure>>,
) -> (DirectDeliveryRoute, Result<(), DirectFailure>) {
    match native.await {
        #[cfg(unix)]
        DirectInput::Window(error @ DirectWindowError::ClaudeConversationAdvanced) => (
            DirectDeliveryRoute::SessionSocket,
            Err(DirectFailure::Window(error)),
        ),
        #[cfg(unix)]
        DirectInput::Window(error) => (
            DirectDeliveryRoute::Unspecified,
            Err(DirectFailure::Window(error)),
        ),
        DirectInput::Unobserved => (
            DirectDeliveryRoute::Unspecified,
            Err(DirectFailure::AgentUnavailable),
        ),
        #[cfg(unix)]
        DirectInput::CodexThreadMissing => (
            DirectDeliveryRoute::SessionQueue,
            Err(DirectFailure::CodexThreadMissing),
        ),
        #[cfg(unix)]
        DirectInput::CodexAwaitingPickup => (
            DirectDeliveryRoute::CodexQueued,
            Err(DirectFailure::CodexAwaitingPickup),
        ),
        #[cfg(unix)]
        DirectInput::CodexTurnPending => (
            DirectDeliveryRoute::SessionQueue,
            Err(DirectFailure::CodexTurnPending),
        ),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        DirectInput::SocketInputUnconfirmed => (
            DirectDeliveryRoute::SessionSocket,
            Err(DirectFailure::Uncertain),
        ),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        DirectInput::SharedReceiverBusy => (
            DirectDeliveryRoute::SessionSocket,
            Err(DirectFailure::SharedReceiverBusy),
        ),
        #[cfg(unix)]
        DirectInput::CodexRecheckOnReconnect => (
            DirectDeliveryRoute::SessionQueue,
            Err(DirectFailure::CodexRecheckOnReconnect),
        ),
        #[cfg(unix)]
        DirectInput::CodexEndpointUnavailable => (
            DirectDeliveryRoute::SessionQueue,
            Err(DirectFailure::CodexEndpointUnavailable),
        ),
        #[cfg(unix)]
        DirectInput::Native(route, outcome) => {
            let outcome = match outcome {
                SubmissionOutcome::ConfirmedHandoff(_) => Ok(()),
                SubmissionOutcome::Uncertain if route == DirectDeliveryRoute::SessionQueue => {
                    Err(DirectFailure::CodexUnconfirmed)
                }
                SubmissionOutcome::Uncertain => Err(DirectFailure::NativeUnconfirmed),
                SubmissionOutcome::DefinitiveNonSubmission(
                    azami_plugin::NonSubmissionReason::DeadlineExpired,
                ) => Err(DirectFailure::NativeDeadline),
                SubmissionOutcome::DefinitiveNonSubmission(
                    azami_plugin::NonSubmissionReason::SessionMismatch,
                ) => Err(DirectFailure::NativeSessionChanged),
                SubmissionOutcome::DefinitiveNonSubmission(
                    azami_plugin::NonSubmissionReason::RejectedBeforeInput,
                ) => Err(DirectFailure::NativeRefused),
                _ => Err(DirectFailure::NativeUnavailable),
            };
            (route, outcome)
        }
        #[cfg(unix)]
        DirectInput::Terminal => {
            let outcome = terminal.await.and_then(|outcome| match outcome {
                SubmissionOutcome::ConfirmedHandoff(_) => Ok(()),
                SubmissionOutcome::Unavailable | SubmissionOutcome::DefinitiveNonSubmission(_) => {
                    Err(DirectFailure::WindowUnavailable)
                }
                _ => Err(DirectFailure::Uncertain),
            });
            (DirectDeliveryRoute::Terminal, outcome)
        }
    }
}

// Track the lifetime of targets that have received offers. The existing
// observation stream invalidates retries when it sees a target disappear.
#[derive(Default)]
pub(super) struct DirectWindows(Mutex<HashMap<String, Arc<DirectWindow>>>);

#[cfg(unix)]
fn reconnect_message_check(offer: &Delivery) -> bool {
    offer.retransmission
        && offer.action.as_known() == Some(DeliveryAction::DirectHandOff)
        && offer.delivery_id.starts_with("delivery:message:")
        && !offer.short_reference.is_empty()
        && offer
            .message
            .as_option()
            .is_some_and(|message| message.message_id.starts_with("message:"))
}

#[derive(Default)]
struct DirectWindow {
    #[cfg(unix)]
    reconnect_check: tokio::sync::Mutex<()>,
    id: Option<String>,
    closed: tokio::sync::watch::Sender<bool>,
    uncertain: Mutex<HashMap<String, HashSet<String>>>,
    #[cfg(unix)]
    socket_deadlines: Mutex<HashMap<(String, String), tokio::time::Instant>>,
}

impl DirectWindow {
    #[cfg(unix)]
    fn socket_deadline(
        &self,
        offer: &Delivery,
        first: tokio::time::Instant,
    ) -> tokio::time::Instant {
        *self
            .socket_deadlines
            .lock()
            .unwrap()
            .entry((offer.delivery_id.clone(), offer.short_reference.clone()))
            .or_insert(first)
    }

    #[cfg(unix)]
    fn clear_socket_deadline(&self, delivery: String, reference: String) {
        self.socket_deadlines
            .lock()
            .unwrap()
            .remove(&(delivery, reference));
    }

    #[cfg(any(unix, test))]
    fn remember_uncertain(&self, offer: &Delivery) {
        self.uncertain
            .lock()
            .unwrap()
            .entry(offer.delivery_id.clone())
            .or_default()
            .insert(offer.short_reference.clone());
        #[cfg(unix)]
        self.clear_socket_deadline(offer.delivery_id.clone(), offer.short_reference.clone());
    }

    fn was_uncertain(&self, offer: &Delivery) -> bool {
        self.uncertain
            .lock()
            .unwrap()
            .get(&offer.delivery_id)
            .is_some_and(|references| references.contains(&offer.short_reference))
    }
}

#[derive(Default)]
pub(super) struct DirectTracking {
    socket_process: std::sync::OnceLock<String>,
    #[cfg(unix)]
    queue_reported: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(unix)]
    history_scans: Arc<crate::delivery::native_input::CodexDeliveryProbe>,
    #[cfg(unix)]
    endpoint_wait_deadline: Option<tokio::time::Instant>,
    #[cfg(unix)]
    socket_recheck_deadline: Option<tokio::time::Instant>,
    started: Arc<DirectStart>,
    #[cfg(any(unix, test))]
    window: Arc<DirectWindow>,
    cancelled: Arc<tokio::sync::watch::Sender<bool>>,
    retransmission: bool,
    #[cfg(any(unix, test))]
    codex_unconfirmed: bool,
    end_report: Option<Arc<Mutex<ReportDirectDeliveryOutcomeRequest>>>,
    #[cfg(unix)]
    pub(super) receipt: Option<ReceiptProbe>,
}

impl DirectWindows {
    pub(super) fn observe(&self, observation: &ObservationPayload) {
        match observation {
            ObservationPayload::Snapshot(panes) => {
                let present: HashSet<_> = panes.iter().map(|pane| pane.pane_id.as_str()).collect();
                self.0.lock().unwrap().retain(|target, window| {
                    let open = present.contains(target.as_str());
                    if !open {
                        window.closed.send_replace(true);
                    }
                    open
                });
            }
            ObservationPayload::PaneRemoved(target)
            | ObservationPayload::NativeWindowClosed(target) => {
                if let Some(window) = self.0.lock().unwrap().remove(target) {
                    window.closed.send_replace(true);
                }
            }
            _ => {}
        }
    }

    fn window(&self, target: &str, id: Option<&str>) -> Arc<DirectWindow> {
        let mut windows = self.0.lock().unwrap();
        let window = windows.entry(target.into()).or_default();
        if window.id.as_deref() != id {
            window.closed.send_replace(true);
            *window = Arc::new(DirectWindow {
                id: id.map(str::to_owned),
                ..DirectWindow::default()
            });
        }
        window.clone()
    }

    fn is_open(&self, attempt: &Attempt) -> bool {
        self.0
            .lock()
            .unwrap()
            .get(&attempt.offer.pane_id)
            .is_some_and(|window| Arc::ptr_eq(window, &attempt.window))
    }
}

struct Attempt {
    #[cfg(unix)]
    queue_reported: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(unix)]
    history_scans: Arc<crate::delivery::native_input::CodexDeliveryProbe>,
    offer: Delivery,
    window: Arc<DirectWindow>,
    retry_delay: Option<Duration>,
    endpoint_wait_deadline: Option<tokio::time::Instant>,
    #[cfg(unix)]
    socket_recheck_deadline: Option<tokio::time::Instant>,
    started: Arc<DirectStart>,
    cancelled: Arc<tokio::sync::watch::Sender<bool>>,
    retransmission: bool,
    #[cfg(any(unix, test))]
    codex_unconfirmed: bool,
    end_report: Option<Arc<Mutex<ReportDirectDeliveryOutcomeRequest>>>,
    receipt: Option<ReceiptProbe>,
}

struct ActiveOffer {
    window: Arc<DirectWindow>,
    reference: String,
    cancelled: Arc<tokio::sync::watch::Sender<bool>>,
    end_report: Option<Arc<Mutex<ReportDirectDeliveryOutcomeRequest>>>,
}

enum Event {
    CodexChecked(Option<String>, Result<AttemptOutcome, ClientError>),
    OfferEnded(Result<(), ClientError>),
    Attempted {
        attempt: Attempt,
        outcome: Result<AttemptOutcome, ClientError>,
        release_slot: bool,
    },
    RetryReady(Attempt),
    AwaitingReceipt,
}

pub(super) struct DirectDeliveries {
    pub(super) delivery_budget: Duration,
    windows: Arc<DirectWindows>,
    offers: HashMap<String, ActiveOffer>,
    waiting: HashMap<String, VecDeque<Attempt>>,
    events: JoinSet<Event>,
    socket_checks: HashSet<String>,
    heartbeat: Option<tokio::sync::watch::Receiver<bool>>,
    waiting_for_codex: HashMap<String, Attempt>,
    worker: Option<ConnectedWorker>,
}

impl Default for DirectDeliveries {
    fn default() -> Self {
        Self {
            delivery_budget: Duration::from_millis(
                azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get(),
            ),
            windows: Arc::default(),
            offers: HashMap::new(),
            waiting: HashMap::new(),
            events: JoinSet::new(),
            socket_checks: HashSet::new(),
            heartbeat: None,
            waiting_for_codex: HashMap::new(),
            worker: None,
        }
    }
}

impl DirectDeliveries {
    pub(super) fn with_heartbeat(
        windows: Arc<DirectWindows>,
        heartbeat: tokio::sync::watch::Receiver<bool>,
        worker: Option<ConnectedWorker>,
    ) -> Self {
        Self {
            windows,
            heartbeat: Some(heartbeat),
            worker,
            ..Default::default()
        }
    }

    #[cfg(test)]
    fn with_windows(windows: Arc<DirectWindows>) -> Self {
        Self {
            windows,
            ..Default::default()
        }
    }

    #[cfg(test)]
    fn windows(&self) -> Arc<DirectWindows> {
        self.windows.clone()
    }

    #[cfg(test)]
    pub(super) fn push<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        offer: Delivery,
        submit: &impl Fn(Delivery, bool, DirectTracking) -> F,
    ) {
        self.push_with_receipt(offer, submit, None);
    }

    pub(super) fn push_with_receipt<
        F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static,
    >(
        &mut self,
        offer: Delivery,
        submit: &impl Fn(Delivery, bool, DirectTracking) -> F,
        receipt: Option<ReceiptProbe>,
    ) {
        if offer.socket_process.is_some() || crate::delivery::is_codex_delivery_check(&offer) {
            // A read-only check can arrive after the fresh body offer. It has
            // no input slot or cancellation relationship with that offer.
            let id = offer.socket_process.as_ref().map(|_| &offer.delivery_id);
            if id.is_some_and(|id| !self.socket_checks.insert(id.clone())) {
                return;
            }
            let socket = id.cloned();
            let check = submit(offer, false, DirectTracking::default());
            self.events
                .spawn(async move { Event::CodexChecked(socket, check.await) });
            return;
        }
        let window = self
            .windows
            .window(&offer.pane_id, offer.window_id.as_deref());
        if self.offers.get(&offer.delivery_id).is_some_and(|current| {
            let current_reference = current
                .end_report
                .as_ref()
                .and_then(|report| report.lock().unwrap().direct_offer_reference.clone());
            match (
                current_reference.as_deref(),
                offer.direct_offer_reference.as_deref(),
            ) {
                (Some(current), Some(incoming)) => current == incoming,
                _ => {
                    !self.waiting_for_codex.contains_key(&offer.delivery_id)
                        && !*current.cancelled.borrow()
                        && Arc::ptr_eq(&current.window, &window)
                        && (offer.retransmission || current.reference == offer.short_reference)
                }
            }
        }) {
            return;
        }
        if window.was_uncertain(&offer) {
            self.report_end(unconfirmed_end(&offer), None);
            return;
        }
        self.finish_offer(&offer.delivery_id);
        let (cancelled, _) = tokio::sync::watch::channel(false);
        let cancelled = Arc::new(cancelled);
        let mut report = unconfirmed_end(&offer);
        if !offer.retransmission {
            report.outcome = DirectDeliveryOutcome::NotHandedOff.into();
            report.reason = "The Worker stopped handling the offer before attempting input.".into();
        }
        let end_report = Some(Arc::new(Mutex::new(report)));
        self.offers.insert(
            offer.delivery_id.clone(),
            ActiveOffer {
                window: window.clone(),
                reference: offer.short_reference.clone(),
                cancelled: Arc::clone(&cancelled),
                end_report: end_report.clone(),
            },
        );
        let attempt = Attempt {
            #[cfg(unix)]
            queue_reported: Arc::default(),
            #[cfg(unix)]
            history_scans: Arc::default(),
            #[cfg(unix)]
            socket_recheck_deadline: (offer.retransmission
                && (offer.delivery_id.starts_with("delivery:report:")
                    || offer.delivery_id.starts_with("delivery:message:")
                    || crate::delivery::is_message_failure_recheck(&offer)))
            .then(|| {
                window.socket_deadline(&offer, tokio::time::Instant::now() + self.delivery_budget)
            }),
            offer,
            window,
            retry_delay: None,
            endpoint_wait_deadline: None,
            started: Arc::default(),
            cancelled,
            retransmission: false,
            #[cfg(any(unix, test))]
            codex_unconfirmed: false,
            end_report,
            receipt,
        };
        if attempt.offer.retransmission {
            self.events.spawn(async move {
                sleep(REPLY_LOST_RETRY).await;
                if !*attempt.cancelled.borrow()
                    && let Some(receipt) = &attempt.receipt
                    && matches!(
                        tokio::time::timeout(SAVED_RECEIPT_READ_BUDGET, receipt.found()).await,
                        Ok(Some(true))
                    )
                {
                    // Receipt forwarding owns recovery now. Keep the offer
                    // registered for withdrawal without holding a pane slot.
                    return Event::AwaitingReceipt;
                }
                Event::RetryReady(attempt)
            });
        } else {
            self.enqueue(attempt, submit);
        }
    }

    pub(super) fn withdraw(&mut self, offer: &Delivery) {
        if self
            .offers
            .get(&offer.delivery_id)
            .is_some_and(|current| current.window.id == offer.window_id)
        {
            self.finish_offer(&offer.delivery_id);
        }
    }

    pub(super) async fn advance<
        F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static,
    >(
        &mut self,
        submit: &impl Fn(Delivery, bool, DirectTracking) -> F,
    ) -> Result<(), ClientError> {
        let event = tokio::select! {
            biased;
            event = async {
                match self.events.join_next().await {
                    Some(event) => event,
                    None => pending().await,
                }
            } => event.map_err(|_| ClientError::Unavailable)?,
            Ok(()) = async {
                match &mut self.heartbeat {
                    Some(heartbeat) => heartbeat.changed().await,
                    None => pending().await,
                }
            }, if !self.waiting_for_codex.is_empty() => {
                for (_, attempt) in std::mem::take(&mut self.waiting_for_codex) {
                    if self.is_current(&attempt) {
                        if self.windows.is_open(&attempt) {
                            self.enqueue(attempt, submit);
                        } else {
                            self.finish_offer(&attempt.offer.delivery_id);
                        }
                    }
                }
                return Ok(());
            }
        };
        match event {
            Event::CodexChecked(socket, outcome) => {
                if let Some(id) = socket {
                    self.socket_checks.remove(&id);
                }
                if let Err(error) = outcome {
                    if error.code() == "worker_delivery_connection_expired" {
                        return Err(error);
                    }
                    emit(
                        Priority::Routine,
                        format_args!("Delivery check could not be reported: {}", error.code()),
                    );
                }
            }
            Event::OfferEnded(result) => result?,
            Event::Attempted {
                mut attempt,
                outcome,
                release_slot,
            } => {
                if !release_slot && !self.is_current(&attempt) {
                    return Ok(());
                }
                let outcome = outcome?;
                if release_slot {
                    self.take_next(&attempt.offer.pane_id, submit);
                }
                if self.is_current(&attempt) {
                    match outcome {
                        #[cfg(unix)]
                        AttemptOutcome::CodexQueueAccepted => {
                            let Some(worker) = self.worker.clone() else {
                                self.finish_offer(&attempt.offer.delivery_id);
                                return Ok(());
                            };
                            let report = ReportDirectDeliveryOutcomeRequest {
                                outcome: DirectDeliveryOutcome::CodexAwaitingPickup.into(),
                                route: DirectDeliveryRoute::CodexQueued.into(),
                                reason: String::new(),
                                reconciliation_pending: None,
                                ..unconfirmed_end(&attempt.offer)
                            };
                            // The durable claim still makes reoffers read-only. Only
                            // this delivery's local reconciliation waits for its ACK.
                            self.events.spawn(async move {
                                let outcome = report_continuing_offer(
                                    &worker,
                                    report,
                                    AttemptOutcome::CodexRetryUnconfirmed,
                                )
                                .await;
                                Event::Attempted {
                                    attempt,
                                    outcome,
                                    release_slot: false,
                                }
                            });
                        }
                        AttemptOutcome::Retry
                        | AttemptOutcome::RetryReceiptCheck
                        | AttemptOutcome::RetryUnconfirmed
                        | AttemptOutcome::CodexRetryUnconfirmed => {
                            let unconfirmed = matches!(
                                outcome,
                                AttemptOutcome::RetryUnconfirmed
                                    | AttemptOutcome::CodexRetryUnconfirmed
                            );
                            #[cfg(any(unix, test))]
                            {
                                attempt.codex_unconfirmed |=
                                    outcome == AttemptOutcome::CodexRetryUnconfirmed;
                            }
                            attempt.retransmission |= unconfirmed;
                            if outcome == AttemptOutcome::CodexRetryUnconfirmed {
                                attempt.endpoint_wait_deadline = None;
                            }
                            let delay = attempt.retry_delay.map_or(FIRST_RETRY, |delay| {
                                super::next_retry_delay(delay, MAX_RETRY)
                            });
                            let delay = if unconfirmed {
                                delay.max(REPLY_LOST_RETRY)
                            } else {
                                delay
                            };
                            attempt.retry_delay = Some(delay);
                            self.events.spawn(async move {
                                tokio::select! {
                                    () = sleep(delay) => {}
                                    () = attempt.started.wait_for_start() => {}
                                }
                                Event::RetryReady(attempt)
                            });
                        }
                        AttemptOutcome::Complete => {
                            self.finish_offer(&attempt.offer.delivery_id);
                        }
                        #[cfg(any(unix, test))]
                        AttemptOutcome::RecheckOnReconnect => {
                            self.finish_offer(&attempt.offer.delivery_id);
                        }
                        #[cfg(any(unix, test))]
                        AttemptOutcome::Uncertain => {
                            attempt.window.remember_uncertain(&attempt.offer);
                            self.finish_offer(&attempt.offer.delivery_id);
                        }
                        #[cfg(unix)]
                        AttemptOutcome::AwaitCodexEndpoint | AttemptOutcome::AwaitCodexTurn => {
                            if outcome == AttemptOutcome::AwaitCodexTurn {
                                attempt.endpoint_wait_deadline = None;
                            } else if (attempt.offer.message.message_id.starts_with("message:")
                                || attempt.offer.delivery_id.starts_with("delivery:report:"))
                                && !attempt
                                    .queue_reported
                                    .load(std::sync::atomic::Ordering::Relaxed)
                            {
                                attempt.endpoint_wait_deadline.get_or_insert_with(|| {
                                    tokio::time::Instant::now() + self.delivery_budget
                                });
                            }
                            attempt.retransmission = true;
                            attempt.codex_unconfirmed = true;
                            // Further attempts only read the original conversation.
                            if let Some(message) = attempt.offer.message.as_option_mut() {
                                message.body = String::new();
                            }
                            attempt.retry_delay = Some(REPLY_LOST_RETRY);
                            if self.waiting_for_codex.is_empty()
                                && let Some(heartbeat) = &mut self.heartbeat
                            {
                                heartbeat.borrow_and_update();
                            }
                            self.waiting_for_codex
                                .insert(attempt.offer.delivery_id.clone(), attempt);
                        }
                    }
                }
            }
            Event::RetryReady(attempt) if self.is_current(&attempt) => {
                if self.windows.is_open(&attempt) {
                    self.enqueue(attempt, submit);
                } else {
                    self.finish_offer(&attempt.offer.delivery_id);
                }
            }
            Event::RetryReady(_) | Event::AwaitingReceipt => {}
        }
        Ok(())
    }

    #[cfg(test)]
    fn has_work(&self) -> bool {
        !self.events.is_empty()
    }

    fn is_current(&self, attempt: &Attempt) -> bool {
        self.offers
            .get(&attempt.offer.delivery_id)
            .is_some_and(|current| Arc::ptr_eq(&current.cancelled, &attempt.cancelled))
    }

    fn finish_offer(&mut self, delivery: &str) {
        if let Some(offer) = self.offers.remove(delivery) {
            offer.cancelled.send_replace(true);
            self.waiting_for_codex.remove(delivery);
            if let Some(report) = offer.end_report {
                let report = report.lock().unwrap().clone();
                self.report_end(report, Some((offer.window, offer.reference)));
            }
        }
    }

    fn report_end(
        &mut self,
        report: ReportDirectDeliveryOutcomeRequest,
        socket_attempt: Option<(Arc<DirectWindow>, String)>,
    ) {
        #[cfg(not(unix))]
        let _ = socket_attempt;
        if let Some(worker) = self.worker.clone() {
            self.events.spawn(async move {
                #[cfg(unix)]
                let confirmed = report.outcome.as_known() == Some(DirectDeliveryOutcome::HandedOff);
                #[cfg(unix)]
                let delivery = report.delivery_id.clone();
                let result = worker.report_direct_delivery_outcome(report).await;
                // Reconnect must keep the original deadline when the outcome reply is lost.
                #[cfg(unix)]
                if result.is_ok()
                    && confirmed
                    && let Some((window, reference)) = socket_attempt
                {
                    window.clear_socket_deadline(delivery, reference);
                }
                Event::OfferEnded(result)
            });
        }
    }

    fn enqueue<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        attempt: Attempt,
        submit: &impl Fn(Delivery, bool, DirectTracking) -> F,
    ) {
        #[cfg(unix)]
        if reconnect_message_check(&attempt.offer)
            || (attempt.codex_unconfirmed
                && attempt.retransmission
                && !attempt.offer.delivery_id.starts_with("non-delivery:"))
        {
            // History-only reads never write input. Notice retries still use the slot.
            self.start(attempt, submit, false);
            return;
        }
        match self.waiting.entry(attempt.offer.pane_id.clone()) {
            Entry::Occupied(mut entry) => entry.get_mut().push_back(attempt),
            Entry::Vacant(entry) => {
                entry.insert(VecDeque::new());
                self.start(attempt, submit, true);
            }
        }
    }

    fn take_next<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        target: &str,
        submit: &impl Fn(Delivery, bool, DirectTracking) -> F,
    ) {
        while let Some(attempt) = self.waiting.get_mut(target).and_then(VecDeque::pop_front) {
            if self.is_current(&attempt) {
                if attempt.retry_delay.is_none() || self.windows.is_open(&attempt) {
                    self.start(attempt, submit, true);
                    return;
                }
                self.finish_offer(&attempt.offer.delivery_id);
            }
        }
        self.waiting.remove(target);
    }

    fn start<F: Future<Output = Result<AttemptOutcome, ClientError>> + Send + 'static>(
        &mut self,
        attempt: Attempt,
        submit: &impl Fn(Delivery, bool, DirectTracking) -> F,
        release_slot: bool,
    ) {
        if let Some(report) = &attempt.end_report {
            *report.lock().unwrap() = unconfirmed_end(&attempt.offer);
        }
        let delivery = submit(
            attempt.offer.clone(),
            attempt.retry_delay.is_some(),
            DirectTracking {
                socket_process: Default::default(),
                #[cfg(unix)]
                queue_reported: attempt.queue_reported.clone(),
                #[cfg(unix)]
                history_scans: attempt.history_scans.clone(),
                #[cfg(unix)]
                endpoint_wait_deadline: attempt.endpoint_wait_deadline,
                #[cfg(unix)]
                socket_recheck_deadline: attempt.socket_recheck_deadline,
                started: attempt.started.clone(),
                #[cfg(any(unix, test))]
                window: attempt.window.clone(),
                cancelled: attempt.cancelled.clone(),
                retransmission: attempt.retransmission,
                #[cfg(any(unix, test))]
                codex_unconfirmed: attempt.codex_unconfirmed,
                end_report: attempt.end_report.clone(),
                #[cfg(unix)]
                receipt: attempt.receipt.clone(),
            },
        );
        self.events.spawn(async move {
            #[cfg(unix)]
            let delivery = async {
                // Limit old reads independently of the pane's fresh input slot.
                let _check = if reconnect_message_check(&attempt.offer) {
                    Some(attempt.window.reconnect_check.lock().await)
                } else {
                    None
                };
                delivery.await
            };
            let outcome = if release_slot {
                delivery.await
            } else {
                let mut cancelled = attempt.cancelled.subscribe();
                let mut closed = attempt.window.closed.subscribe();
                tokio::select! {
                    biased;
                    _ = cancelled.wait_for(|value| *value) => Ok(AttemptOutcome::Complete),
                    _ = closed.wait_for(|value| *value) => Ok(AttemptOutcome::Complete),
                    outcome = delivery => outcome,
                }
            };
            Event::Attempted {
                attempt,
                outcome,
                release_slot,
            }
        });
    }
}

#[cfg(test)]
mod tests {
    async fn submit(
        worker: &ConnectedWorker,
        input: Option<(&dyn WorkerHost, &AgentCatalog)>,
        offer: Delivery,
        retrying: bool,
        tracking: DirectTracking,
    ) -> Result<AttemptOutcome, ClientError> {
        super::submit(
            worker,
            input,
            offer,
            retrying,
            tracking,
            Duration::from_millis(azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get()),
        )
        .await
    }

    use std::{future::poll_fn, sync::Arc, task::Poll};

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn live_socket_process_does_not_confirm_exit() {
        use azami_plugin::unix_process::process_info;
        let pid = std::process::id();
        let start = process_info(pid).unwrap().generation;
        let launch = crate::host::foreground_launch((pid, start)).unwrap();
        assert_eq!(
            super::socket_process_ended(&format!("{pid}:{start}:{launch}")),
            Some(false)
        );
        assert_eq!(super::socket_process_ended("not a process"), None);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn a_queued_receipt_postpones_the_exit_report() {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_reply_gate(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &[
                crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
                &[azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY],
            ]
            .concat(),
            |_| Duration::ZERO,
            "generation",
            |_| async {},
            // The loopback RPC also uses a real-time deadline.
            90_000,
        )
        .await;
        let offer = Delivery {
            delivery_id: "delivery:original".into(),
            socket_process: Some(format!("{}:1:{}", std::process::id(), "a".repeat(64))),
            ..Default::default()
        };
        let checked = Arc::new(Notify::new());
        let queued = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let tracking = DirectTracking {
            receipt: Some(ReceiptProbe::new({
                let checked = Arc::clone(&checked);
                let queued = Arc::clone(&queued);
                move || {
                    checked.notify_one();
                    std::future::ready(Some(queued.load(std::sync::atomic::Ordering::Relaxed)))
                }
            })),
            ..Default::default()
        };
        tokio::time::pause();
        let report =
            tokio::spawn(async move { submit(&worker, None, offer, false, tracking).await });
        checked.notified().await;
        tokio::task::yield_now().await;
        assert!(!server.is_finished());
        queued.store(false, std::sync::atomic::Ordering::Relaxed);
        tokio::time::advance(Duration::from_secs(4)).await;
        tokio::time::resume();
        tokio::time::timeout(Duration::from_secs(3), report)
            .await
            .expect("clearing the queue lets the next check report the exit")
            .unwrap()
            .unwrap();
        assert_eq!(server.await.unwrap().len(), 1);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn a_persistent_receipt_only_delays_an_exit_report_for_sixty_seconds() {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_reply_gate(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &[
                crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
                &[azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY],
            ]
            .concat(),
            |_| Duration::ZERO,
            "generation",
            |_| async {},
            // The loopback RPC also uses a real-time deadline.
            90_000,
        )
        .await;
        let pending_receipt = Arc::new(Notify::new());
        let tracking = DirectTracking {
            receipt: Some(ReceiptProbe::new({
                let pending_receipt = Arc::clone(&pending_receipt);
                move || {
                    pending_receipt.notify_one();
                    std::future::ready(Some(true))
                }
            })),
            ..Default::default()
        };
        let offer = Delivery {
            delivery_id: "delivery:unrelated".into(),
            socket_process: Some(format!("{}:1:{}", std::process::id(), "a".repeat(64))),
            ..Default::default()
        };
        tokio::time::pause();
        let report =
            tokio::spawn(async move { submit(&worker, None, offer, false, tracking).await });
        pending_receipt.notified().await;
        tokio::time::advance(Duration::from_secs(59)).await;
        tokio::task::yield_now().await;
        assert!(
            !report.is_finished(),
            "keep checking the Receipt until the grace period ends"
        );
        tokio::time::resume();
        tokio::time::timeout(Duration::from_secs(3), report)
            .await
            .expect("the grace period expires with the Receipt still pending")
            .unwrap()
            .unwrap();
        let requests = tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .expect("the unrelated process exit reaches the Server")
            .unwrap();
        assert_eq!(requests.len(), 1);
    }

    #[tokio::test]
    async fn repeated_exit_report_checks_share_one_pending_check() {
        let mut deliveries = DirectDeliveries::default();
        let attempts = std::cell::Cell::new(0);
        let submit = |_, _, _| {
            attempts.set(attempts.get() + 1);
            std::future::ready(Ok(AttemptOutcome::Complete))
        };
        let offer = Delivery {
            delivery_id: "delivery:original".into(),
            socket_process: Some("process".into()),
            ..Default::default()
        };
        deliveries.push(offer.clone(), &submit);
        deliveries.push(offer.clone(), &submit);
        assert_eq!(attempts.get(), 1);
        deliveries.advance(&submit).await.unwrap();
        deliveries.push(offer, &submit);
        assert_eq!(attempts.get(), 2);
    }

    use tokio::sync::{Notify, mpsc};

    use super::*;

    #[tokio::test]
    async fn owned_start_notice_stops_read_only_retries_at_expiry() {
        use azami_plugin::{
            HostFuture, HostUnavailable, ObservationSubscription, Submission,
            worker::OwnedMessageSubmission,
        };

        #[derive(Default)]
        struct Host(Mutex<Vec<(bool, bool)>>);

        impl WorkerHost for Host {
            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                panic!("the owned relay must not observe a terminal")
            }

            fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                panic!("the owned relay must not use terminal input")
            }

            fn submit_owned_message<'a>(
                &'a self,
                message: OwnedMessageSubmission<'a>,
            ) -> HostFuture<'a, SubmissionOutcome> {
                self.0
                    .lock()
                    .unwrap()
                    .push((message.read_only, message.body.is_empty()));
                Box::pin(std::future::ready(SubmissionOutcome::Uncertain))
            }
        }

        let capabilities = [
            crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
            &[
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                crate::delivery::tests::FIXTURE_OWNED_MESSAGE_CAPABILITY,
            ],
        ]
        .concat();
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &capabilities,
        )
        .await;
        assert!(worker.supports_owned_message_delivery());
        let host = Host::default();
        let agents = AgentCatalog::bundled().unwrap();
        let future_expiry = (SystemTime::now() + Duration::from_secs(60))
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
            .try_into()
            .unwrap();
        let mut offer = Delivery {
            delivery_id: "start-unconfirmed:delivery:message:fixture".into(),
            expected_session_id: "owned:codex:fedcba9876543210fedcba9876543210".into(),
            window_id: Some("window".into()),
            owned_binding_revision: Some("revision".into()),
            owned_message_placement: Some("placement".into()),
            short_reference: "1234abcd".into(),
            ..Default::default()
        };
        offer.message.get_or_insert_default().body = "Start unconfirmed".into();
        for (retrying, expires, expected) in [
            (false, future_expiry, AttemptOutcome::RetryUnconfirmed),
            (true, future_expiry, AttemptOutcome::RetryUnconfirmed),
            (true, 1, AttemptOutcome::Complete),
        ] {
            offer.body_expires_at_unix_ms = Some(expires);
            assert_eq!(
                submit(
                    &worker,
                    Some((&host, &agents)),
                    offer.clone(),
                    retrying,
                    DirectTracking {
                        retransmission: retrying,
                        ..Default::default()
                    },
                )
                .await
                .unwrap(),
                expected
            );
        }
        assert_eq!(*host.0.lock().unwrap(), [(false, false), (true, true)]);
        assert_eq!(server.await.unwrap().len(), 1);
    }

    #[test]
    fn first_input_uses_the_original_body_deadline_after_waiting() {
        let wall = UNIX_EPOCH + Duration::from_millis(1_000);
        let monotonic = Instant::now();
        let clock = (wall, monotonic);
        let budget = Duration::from_millis(azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get());
        assert_eq!(bounded_body_deadline(Some(950), clock, budget), None);
        assert_eq!(bounded_body_deadline(Some(1_000), clock, budget), None);
        assert_eq!(
            bounded_body_deadline(Some(1_050), clock, budget),
            Some(monotonic + Duration::from_millis(50))
        );
        assert_eq!(
            bounded_body_deadline(None, clock, budget),
            Some(monotonic + budget)
        );
    }

    #[test]
    fn first_input_honors_a_shorter_delivery_budget() {
        let monotonic = Instant::now();
        let clock = (UNIX_EPOCH, monotonic);
        let budget = Duration::from_secs(2);
        assert_eq!(
            bounded_body_deadline(Some(120_000), clock, budget),
            Some(monotonic + budget)
        );
    }

    #[test]
    fn first_input_honors_a_longer_delivery_budget() {
        let monotonic = Instant::now();
        let clock = (UNIX_EPOCH, monotonic);
        let budget = Duration::from_secs(60);
        assert_eq!(
            bounded_body_deadline(None, clock, budget),
            Some(monotonic + budget)
        );
        assert_eq!(
            bounded_body_deadline(Some(45_000), clock, budget),
            Some(monotonic + Duration::from_secs(45))
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[derive(Clone, Copy)]
    enum ClaudePinFixture {
        UnreadablePin,
        UnavailableDirectory,
        AmbiguousPlugin,
        SavedAlias { still_reported: bool },
        ReusedAlias,
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    #[ignore = "requires disposable controlling terminals"]
    async fn an_unreadable_pin_delivers_once_to_the_current_conversation() {
        check_claude_pin_delivery(ClaudePinFixture::UnreadablePin).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    #[ignore = "requires disposable controlling terminals"]
    async fn unavailable_pin_storage_does_not_stop_delivery() {
        check_claude_pin_delivery(ClaudePinFixture::UnavailableDirectory).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    #[ignore = "requires disposable controlling terminals"]
    async fn ambiguous_plugin_targets_cannot_receive_direct_delivery() {
        check_claude_pin_delivery(ClaudePinFixture::AmbiguousPlugin).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    #[ignore = "requires disposable controlling terminals"]
    async fn ambiguous_plugin_targets_hide_a_saved_alias_that_is_still_reported() {
        check_claude_pin_delivery(ClaudePinFixture::SavedAlias {
            still_reported: true,
        })
        .await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    #[ignore = "requires disposable controlling terminals"]
    async fn ambiguous_plugin_targets_hide_a_saved_alias_that_is_absent() {
        check_claude_pin_delivery(ClaudePinFixture::SavedAlias {
            still_reported: false,
        })
        .await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    #[ignore = "requires disposable controlling terminals"]
    async fn a_reused_plugin_target_delivers_to_its_new_process_during_ambiguity() {
        check_claude_pin_delivery(ClaudePinFixture::ReusedAlias).await;
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn check_claude_pin_delivery(fixture: ClaudePinFixture) {
        use azami_plugin::{
            HostFuture, HostUnavailable, ObservationChange, ObservationSnapshot,
            ObservationSubscription, PaneObservation, SessionObservation,
            claude_process::{process_stamp, worker_effective_uid},
            worker::{
                ContinuityLost, NativeRouteRejection, NativeSessionIdentity, NativeSocket,
                ObservationUpdates,
            },
        };
        use buffa::Message as _;
        use sha2::{Digest as _, Sha256};
        use std::io::{Read as _, Write as _};

        use crate::claude::ClaudeHost;

        const REUSED_TARGET: &str = "plugin-a";
        const REUSED_WINDOW: &str = "new-plugin-a-window";

        #[derive(Clone)]
        struct Terminal {
            process: (u32, std::num::NonZeroU64),
            panes: &'static [&'static str],
            reused: Option<(NativeSocket, NativeSessionIdentity)>,
        }

        impl Terminal {
            fn reused_at(
                &self,
                target: &TargetId,
            ) -> Option<&(NativeSocket, NativeSessionIdentity)> {
                self.reused
                    .as_ref()
                    .filter(|(_, identity)| &identity.target == target)
            }
        }

        impl ObservationUpdates for Terminal {
            fn next(&mut self) -> HostFuture<'_, Result<ObservationChange, ContinuityLost>> {
                Box::pin(std::future::pending())
            }

            fn qualified_foreground_process(
                &self,
                target: &TargetId,
            ) -> Option<(u32, std::num::NonZeroU64)> {
                Some(self.reused_at(target).map_or(self.process, |(socket, _)| {
                    (socket.process_id, socket.process_generation)
                }))
            }

            fn foreground_claude_conversation(&self, target: &TargetId) -> Option<&str> {
                Some(
                    self.reused_at(target)
                        .map_or("broken", |(_, identity)| identity.id.as_str()),
                )
            }
        }

        impl WorkerHost for Terminal {
            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                let panes = self
                    .panes
                    .iter()
                    .copied()
                    .map(|id| PaneObservation {
                        alternate_target_id: None,
                        kind: azami_plugin::worker::TargetKind::Adapter,
                        target: TargetId(id.into()),
                        workspace_id: None,
                        window_id: Some(
                            if id == REUSED_TARGET && self.reused.is_some() {
                                REUSED_WINDOW
                            } else {
                                id
                            }
                            .into(),
                        ),
                        label: None,
                        session: Some(SessionObservation {
                            ended_predecessor: None,
                            id: SessionId(id.into()),
                            agent_label: Some("claude-code".into()),
                            activity: None,
                            window_rebind_verified: false,
                        }),
                    })
                    .collect();
                Box::pin(std::future::ready(Ok(ObservationSubscription {
                    initial: ObservationSnapshot { panes },
                    updates: Box::new(self.clone()),
                })))
            }

            fn native_sessions(
                &self,
            ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
                let identities = self
                    .reused
                    .iter()
                    .map(|(_, identity)| identity.clone())
                    .collect();
                Box::pin(std::future::ready(Ok(identities)))
            }

            fn native_sessions_at<'a>(
                &'a self,
                target: &'a TargetId,
            ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
                let (_, identity) = self
                    .reused_at(target)
                    .expect("direct delivery must not delegate to an ambiguous plugin target");
                Box::pin(std::future::ready(Ok(vec![identity.clone()])))
            }

            fn native_socket_with_identity<'a>(
                &'a self,
                target: &'a TargetId,
            ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>>
            {
                let route = self
                    .reused_at(target)
                    .cloned()
                    .ok_or(NativeRouteRejection::SocketMissing);
                Box::pin(std::future::ready(route))
            }

            fn window_id_at<'a>(
                &'a self,
                target: &'a TargetId,
            ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
                Box::pin(std::future::ready(Ok(self
                    .reused_at(target)
                    .map(|_| REUSED_WINDOW.into()))))
            }

            fn submit<'a>(
                &'a self,
                _: azami_plugin::Submission<'a>,
            ) -> HostFuture<'a, SubmissionOutcome> {
                panic!("a native Claude offer cannot use terminal input");
            }
        }

        let root = tempfile::tempdir_in("/tmp").unwrap();
        let pins = root.path().join("windows");
        let sessions = root.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        let mut terminals = Vec::new();
        let mut broken_process = None;
        let reused_alias = matches!(fixture, ClaudePinFixture::ReusedAlias);
        let mut delayed_registration = None;
        for session in ["broken", "healthy"] {
            let socket = root.path().join(format!("{session}.sock"));
            let mut terminal = crate::test_terminal::TerminalPeer::spawn("capture", Some(&socket));
            let pid_number = terminal.ready()[0];
            if session == "broken" {
                let (generation, _) =
                    process_stamp(pid_number, worker_effective_uid().unwrap()).unwrap();
                broken_process = Some((pid_number, generation));
            }
            let registration = serde_json::json!({
                "pid": pid_number,
                "sessionId": session,
                "messagingSocketPath": socket,
            });
            let path = sessions.join(format!("{pid_number}.json"));
            if reused_alias && session == "healthy" {
                delayed_registration = Some((path, registration));
            } else {
                std::fs::write(path, registration.to_string()).unwrap();
            }
            terminals.push(terminal);
        }

        let host = |panes: &'static [&'static str], reused| {
            let terminal = Arc::new(Terminal {
                process: broken_process.unwrap(),
                panes,
                reused,
            });
            ClaudeHost::new(Some(terminal))
                .with_window_pins(pins.clone(), true)
                .with_test_config(root.path().to_owned())
        };
        let plain = ClaudeHost::new(None).with_test_config(root.path().to_owned());
        drop(plain.observe().await.unwrap());
        let identities = plain.native_sessions().await.unwrap();
        let target = |session| {
            identities
                .iter()
                .find(|identity| identity.id == session)
                .unwrap()
                .target
                .clone()
        };
        let broken = target("broken");
        let offer = |target: &TargetId, binding: &str, reference: &str| {
            let mut offer = Delivery {
                delivery_id: format!("offer-{reference}"),
                action: azami_client::DeliveryAction::DirectHandOff.into(),
                pane_id: target.0.clone(),
                window_id: Some(target.0.clone()),
                expected_session_id: binding.into(),
                direct_offer_reference: Some(format!("offer-reference-{reference}")),
                short_reference: reference.into(),
                ..Default::default()
            };
            let message = offer.message.get_or_insert_default();
            message.message_id = format!("message:{reference}");
            message.body = "Offer body".into();
            offer
        };
        let saved_alias = reused_alias || matches!(fixture, ClaudePinFixture::SavedAlias { .. });
        let original = host(if saved_alias { &[REUSED_TARGET] } else { &[] }, None);
        let original_snapshot = original.observe().await.unwrap().initial;
        let original_alias = original_snapshot
            .panes
            .iter()
            .find(|pane| pane.target.0 == REUSED_TARGET);
        let pin = pins.join(hex::encode(Sha256::digest(&broken.0)));
        let saved = std::fs::read(&pin).unwrap();
        if saved_alias {
            assert!(original_alias.is_some());
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&saved).unwrap()["alias"]["target"],
                "plugin-a"
            );
        } else if matches!(fixture, ClaudePinFixture::UnavailableDirectory) {
            std::fs::rename(&pins, root.path().join("saved-windows")).unwrap();
            std::fs::write(&pins, b"not a directory").unwrap();
        } else {
            std::fs::write(&pin, b"invalid pin").unwrap();
        }
        for entry in std::fs::read_dir(&sessions).unwrap() {
            let path = entry.unwrap().path();
            let mut registration: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            if !saved_alias && registration["sessionId"] == "broken" {
                registration["sessionId"] = "replacement-conversation".into();
                std::fs::write(path, registration.to_string()).unwrap();
            }
        }

        let (healthy, reused) = if let Some((path, registration)) = delayed_registration {
            std::fs::write(path, registration.to_string()).unwrap();
            drop(plain.observe().await.unwrap());
            let target = plain
                .native_sessions()
                .await
                .unwrap()
                .into_iter()
                .find(|identity| identity.id == "healthy")
                .unwrap()
                .target;
            let (socket, mut identity) = plain.native_socket_with_identity(&target).await.unwrap();
            identity.target = TargetId(REUSED_TARGET.into());
            identity.binding = SessionId(REUSED_TARGET.into());
            #[cfg(target_os = "macos")]
            let socket = NativeSocket {
                identity: identity.clone(),
                ..socket
            };
            (identity.target.clone(), Some((socket, identity)))
        } else {
            (target("healthy"), None)
        };

        let (plugin_panes, blocked): (&[_], &[_]) = match fixture {
            ClaudePinFixture::AmbiguousPlugin
            | ClaudePinFixture::SavedAlias {
                still_reported: true,
            } => (&["plugin-a", "plugin-b"], &["plugin-a", "plugin-b"]),
            ClaudePinFixture::SavedAlias {
                still_reported: false,
            } => (
                &["plugin-b", "plugin-c"],
                &["plugin-a", "plugin-b", "plugin-c"],
            ),
            ClaudePinFixture::ReusedAlias => (
                &[REUSED_TARGET, "plugin-b", "plugin-c"],
                &["plugin-b", "plugin-c"],
            ),
            _ => (&[], &[]),
        };
        let replacement = Arc::new(host(plugin_panes, reused));
        let subscription = replacement.observe().await.unwrap();
        let published = &subscription.initial;
        let mut published_targets: Vec<_> = published
            .panes
            .iter()
            .map(|pane| pane.target.0.as_str())
            .collect();
        published_targets.sort_unstable();
        let mut expected = vec![healthy.0.as_str()];
        if !reused_alias {
            expected.push(if saved_alias {
                REUSED_TARGET
            } else {
                broken.0.as_str()
            });
        }
        expected.sort_unstable();
        assert_eq!(published_targets, expected);
        let mut projected: Vec<_> = replacement
            .native_sessions()
            .await
            .unwrap()
            .into_iter()
            .map(|identity| identity.target.0)
            .collect();
        projected.sort_unstable();
        let mut expected_routes = vec![healthy.0.as_str()];
        if !saved_alias {
            expected_routes.push(broken.0.as_str());
        }
        expected_routes.sort_unstable();
        assert_eq!(projected, expected_routes);
        let current_binding = |target: &TargetId| {
            published
                .panes
                .iter()
                .find(|pane| pane.target == *target)
                .unwrap()
                .session
                .as_ref()
                .unwrap()
                .id
                .0
                .as_str()
        };
        let issued = if let Some(alias) = original_alias {
            let mut stale = offer(
                &alias.target,
                &alias.session.as_ref().unwrap().id.0,
                "1234abcd",
            );
            stale.window_id.clone_from(&alias.window_id);
            stale
        } else {
            offer(&broken, current_binding(&broken), "1234abcd")
        };

        let capabilities: Vec<_> = crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.observations",
            ])
            .collect();
        let outcome_ack = (
            "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
            "200 OK",
            "application/proto",
            Vec::new(),
        );
        let attempts = 2 + blocked.len();
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![outcome_ack; attempts],
            &capabilities,
        )
        .await;
        let agents = Arc::new(AgentCatalog::bundled().unwrap());
        let send = |offer, retransmission, tracking| {
            let worker = worker.clone();
            let host = replacement.clone();
            let agents = agents.clone();
            async move {
                submit(
                    &worker,
                    Some((&*host, &agents)),
                    offer,
                    retransmission,
                    tracking,
                )
                .await
            }
        };
        let (_heartbeat, heartbeat) = tokio::sync::watch::channel(false);
        let mut deliveries = DirectDeliveries::with_heartbeat(
            Arc::new(DirectWindows::default()),
            heartbeat,
            Some(worker.clone()),
        );
        deliveries.push(issued.clone(), &send);
        deliveries.push(issued, &send);
        let mut healthy_offer = offer(&healthy, current_binding(&healthy), "abcd1234");
        if reused_alias {
            healthy_offer.window_id = Some(REUSED_WINDOW.into());
            healthy_offer.message.get_or_insert_default().body = "Offer for reused pane".into();
        }
        deliveries.push(healthy_offer, &send);
        for (&target, reference) in blocked.iter().zip(["aa11aa11", "bb22bb22", "cc33cc33"]) {
            let mut denied = offer(&TargetId(target.into()), target, reference);
            denied.message.get_or_insert_default().body = "Ambiguous offer body".into();
            deliveries.push(denied, &send);
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            while deliveries.has_work() {
                deliveries.advance(&send).await.unwrap();
            }
        })
        .await
        .expect("terminal attempts and their outcome reports");
        let reports = tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("one outcome per offer")
            .unwrap();
        assert_eq!(reports.len(), attempts);
        for bytes in reports {
            let report = ReportDirectDeliveryOutcomeRequest::decode_from_slice(&bytes).unwrap();
            let expected = match report.delivery_id.as_str() {
                "offer-1234abcd" if !saved_alias => DirectDeliveryOutcome::HandedOff,
                "offer-abcd1234" => DirectDeliveryOutcome::HandedOff,
                _ => DirectDeliveryOutcome::NotHandedOff,
            };
            assert_eq!(report.outcome.as_known(), Some(expected), "{report:?}");
        }
        if saved_alias {
            assert_eq!(std::fs::read(pin).unwrap(), saved);
        } else if matches!(fixture, ClaudePinFixture::UnavailableDirectory) {
            assert_eq!(std::fs::read(pins).unwrap(), b"not a directory");
        } else {
            assert_eq!(std::fs::read(pin).unwrap(), b"invalid pin");
        }

        let conversation = if saved_alias {
            "broken"
        } else {
            "replacement-conversation"
        };
        for (mut terminal, session) in terminals.into_iter().zip([conversation, "healthy"]) {
            terminal.input().write_all(b"\n").unwrap();
            let mut bytes = Vec::new();
            terminal.output.read_to_end(&mut bytes).unwrap();
            assert!(terminal.child.wait().unwrap().success());
            if saved_alias && session == "broken" {
                assert!(
                    bytes.is_empty(),
                    "the old conversation received input: {bytes:?}"
                );
                continue;
            }
            // Parsing exactly one JSON value also rejects a duplicate input.
            let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(payload["session_id"], session);
            let content = payload["message"]["content"].as_str().unwrap();
            let expected = if reused_alias && session == "healthy" {
                "Offer for reused pane"
            } else {
                "Offer body"
            };
            assert!(content.contains(expected));
            assert!(!content.contains("Ambiguous offer body"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn direct_delivery_passes_the_full_text_and_reports_once() {
        check_direct_terminal_delivery(false).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn retransmitted_report_never_falls_back_to_terminal_input() {
        check_direct_terminal_delivery(true).await;
    }

    #[cfg(unix)]
    async fn check_direct_terminal_delivery(report_recheck: bool) {
        use azami_plugin::{HandoffEvidence, HostFuture, HostUnavailable, ObservationSubscription};
        use buffa::Message as _;

        struct Terminal {
            report_recheck: bool,
        }

        impl WorkerHost for Terminal {
            fn window_id_at<'a>(
                &'a self,
                target: &'a TargetId,
            ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
                assert_eq!(target.0, "target");
                Box::pin(std::future::ready(Ok(Some("current-window".into()))))
            }

            fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
                panic!("fallback must not look up a session")
            }

            fn native_sessions(
                &self,
            ) -> HostFuture<
                '_,
                Result<Vec<azami_plugin::worker::NativeSessionIdentity>, HostUnavailable>,
            > {
                Box::pin(async {
                    Ok(vec![azami_plugin::worker::NativeSessionIdentity {
                        target: TargetId("target".into()),
                        agent_label: "terminal-agent".into(),
                        binding: SessionId("current".into()),
                        id: "current".into(),
                    }])
                })
            }

            fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
                panic!("direct terminal delivery requires a window guard")
            }

            fn submit_to_window<'a>(
                &'a self,
                submission: Submission<'a>,
                window_id: &'a str,
            ) -> HostFuture<'a, SubmissionOutcome> {
                Box::pin(async move {
                    assert!(
                        !self.report_recheck,
                        "a Report recheck must not enter the terminal"
                    );
                    assert_eq!(submission.target.0, "target");
                    assert_eq!(window_id, "current-window");
                    assert_eq!(
                        submission.text,
                        "first line\nsecond line\n\n[azami-delivery:v3 1234abcd]"
                    );
                    SubmissionOutcome::ConfirmedHandoff(HandoffEvidence {
                        socket_process: None,
                        receipt_id: None,
                        observed_at: None,
                    })
                })
            }
        }

        let capabilities: Vec<_> = crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.observations",
            ])
            .collect();
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &capabilities,
        )
        .await;
        assert!(worker.supports_direct_delivery());
        let mut offer = Delivery {
            delivery_id: "delivery".into(),
            action: azami_client::DeliveryAction::DirectHandOff.into(),
            pane_id: "target".into(),
            window_id: Some("current-window".into()),
            expected_session_id: "previous".into(),
            short_reference: "1234abcd".into(),
            ..Default::default()
        };
        offer.message.get_or_insert_default().body = "first line\nsecond line".into();
        if report_recheck {
            offer.delivery_id = "delivery:report:fixture".into();
            offer.retransmission = true;
        }
        let disposition = submit(
            &worker,
            Some((
                &Terminal { report_recheck },
                &AgentCatalog::bundled().unwrap(),
            )),
            offer,
            false,
            DirectTracking::default(),
        )
        .await
        .unwrap();
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 1);
        if report_recheck {
            assert_eq!(disposition, AttemptOutcome::RecheckOnReconnect);
            let report =
                ReportDirectDeliveryOutcomeRequest::decode_from_slice(&requests[0]).unwrap();
            assert_eq!(
                report.outcome.as_known(),
                Some(DirectDeliveryOutcome::InputUnknown)
            );
            return;
        }
        assert_eq!(disposition, AttemptOutcome::Complete);
        let mut expected = Vec::new();
        crate::delivery::tests::append_fixture_field(&mut expected, 0x0a, b"delivery");
        crate::delivery::tests::append_fixture_field(
            &mut expected,
            0x12,
            worker.generation().as_bytes(),
        );
        expected.extend([
            0x18,
            DirectDeliveryOutcome::HandedOff as u8,
            0x28,
            DirectDeliveryRoute::Terminal as u8,
        ]);
        crate::delivery::tests::append_fixture_field(&mut expected, 0x32, b"current-window");
        assert_eq!(requests[0], expected);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_older_server_receives_the_original_codex_refusal() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, append_fixture_field,
            connect_fixture_worker_with_capabilities,
        };

        for check_capability in [
            None,
            Some("worker.codex-delivery-checks"),
            Some("worker.codex-delivery-checks-v2"),
        ] {
            let mut capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
                .iter()
                .copied()
                .chain([
                    azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                    "worker.observations",
                ])
                .collect();
            capabilities.extend(check_capability);
            let (worker, server) = connect_fixture_worker_with_capabilities(
                vec![(
                    "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "200 OK",
                    "application/proto",
                    Vec::new(),
                )],
                &capabilities,
            )
            .await;
            let mut offer = Delivery {
                delivery_id: "delivery:message:fixture".into(),
                window_id: Some("window".into()),
                ..Default::default()
            };
            offer.message.get_or_insert_default().message_id = "message:fixture".into();
            report_attempt(
                &worker,
                offer,
                false,
                &DirectTracking::default(),
                (
                    DirectDeliveryRoute::SessionQueue,
                    Err(DirectFailure::CodexThreadMissing),
                ),
            )
            .await
            .unwrap();
            let requests = server.await.unwrap();
            let mut expected = Vec::new();
            append_fixture_field(&mut expected, 0x0a, b"delivery:message:fixture");
            append_fixture_field(&mut expected, 0x12, worker.generation().as_bytes());
            expected.extend([0x18, DirectDeliveryOutcome::NotHandedOff as u8]);
            append_fixture_field(&mut expected, 0x22, CODEX_THREAD_MISSING.as_bytes());
            expected.extend([0x28, DirectDeliveryRoute::SessionQueue as u8]);
            append_fixture_field(&mut expected, 0x32, b"window");
            if check_capability == Some("worker.codex-delivery-checks-v2") {
                expected.extend([0x3a, 2, 0x08, 1]);
            }
            assert_eq!(requests, [expected]);
        }
    }

    #[tokio::test]
    async fn agent_unavailable_returns_the_message_without_a_local_retry() {
        let capabilities: Vec<_> = crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.observations",
            ])
            .collect();
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &capabilities,
        )
        .await;
        let mut offer = Delivery {
            delivery_id: "delivery:message:fixture".into(),
            window_id: Some("window".into()),
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = "message:fixture".into();
        assert!(matches!(
            submit(&worker, None, offer, false, DirectTracking::default())
                .await
                .unwrap(),
            AttemptOutcome::Complete
        ));
        let mut prefix = Vec::new();
        crate::delivery::tests::append_fixture_field(
            &mut prefix,
            0x0a,
            b"delivery:message:fixture",
        );
        crate::delivery::tests::append_fixture_field(
            &mut prefix,
            0x12,
            worker.generation().as_bytes(),
        );
        prefix.extend([0x18, DirectDeliveryOutcome::NotHandedOff as u8]);
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with(&prefix));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn a_busy_shared_receiver_returns_the_report_to_the_server() {
        let offer = Delivery {
            delivery_id: "delivery:report:fixture".into(),
            window_id: Some("window".into()),
            ..Default::default()
        };
        let end_report = Arc::new(Mutex::new(unconfirmed_end(&offer)));
        let tracking = DirectTracking {
            end_report: Some(Arc::clone(&end_report)),
            ..Default::default()
        };
        let (worker, server) = crate::delivery::tests::connect_fixture_worker(Vec::new()).await;
        let outcome = submit_current(std::future::ready(DirectInput::SharedReceiverBusy), async {
            panic!("a busy shared receiver must not fall back to its terminal")
        })
        .await;
        assert_eq!(
            report_attempt(&worker, offer, false, &tracking, outcome)
                .await
                .unwrap(),
            AttemptOutcome::Complete
        );
        let report = end_report.lock().unwrap().clone();
        assert_eq!(
            report.outcome.as_known(),
            Some(DirectDeliveryOutcome::NotHandedOff)
        );
        assert_eq!(
            report.route.as_known(),
            Some(DirectDeliveryRoute::SessionSocket)
        );
        assert_eq!(
            report.reason,
            azami_formation::message::DIRECT_RECEIVER_BUSY
        );
        assert_eq!(report.reconciliation_pending, Some(false));
        assert!(server.await.unwrap().is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_busy_codex_message_does_not_report_unknown_before_pickup() {
        let capabilities: Vec<_> = crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.observations",
            ])
            .collect();
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![(
                "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            &capabilities,
        )
        .await;
        let mut offer = Delivery {
            delivery_id: "delivery:message:fixture".into(),
            window_id: Some("window".into()),
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = "message:fixture".into();
        let route = DirectDeliveryRoute::SessionQueue;

        assert_eq!(
            report_attempt(
                &worker,
                offer.clone(),
                false,
                &DirectTracking::default(),
                (route, Err(DirectFailure::CodexAwaitingPickup))
            )
            .await
            .unwrap(),
            AttemptOutcome::CodexRetryUnconfirmed
        );
        assert!(
            !server.is_finished(),
            "a queued Message must not publish Unknown"
        );

        assert_eq!(
            report_attempt(
                &worker,
                offer,
                true,
                &DirectTracking::default(),
                (route, Err(DirectFailure::CodexRecheckOnReconnect))
            )
            .await
            .unwrap(),
            AttemptOutcome::RecheckOnReconnect
        );
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .windows(2)
                .any(|field| field == [0x18, DirectDeliveryOutcome::InputUnknown as u8])
        );
    }

    #[tokio::test]
    async fn matching_prompt_evidence_finishes_a_retry_without_input() {
        use azami_client::{
            DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
            RecordDeliveryReceiptRequest,
        };

        let capabilities: Vec<_> = crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.observations",
            ])
            .collect();
        let hook_rpc = (
            "/azami.v1.WorkerService/RecordDeliveryReceipt",
            "200 OK",
            "application/proto",
            b"\x0a\x07receipt".to_vec(),
        );
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_capabilities(
            vec![
                hook_rpc.clone(),
                hook_rpc,
                (
                    "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                    "200 OK",
                    "application/proto",
                    Vec::new(),
                ),
            ],
            &capabilities,
        )
        .await;
        let started = std::sync::OnceLock::new();
        let reference = "1234abcd";
        let digest = [7; 32];
        let route = DirectDeliveryRoute::SessionQueue;
        let send = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
            let worker = worker.clone();
            let started = started.get_or_init(|| tracking.started.clone()).clone();
            if !retrying {
                worker.watch_direct_start(reference, digest, "current", route, &started);
            }
            async move {
                if retrying {
                    assert_eq!(started.route(), Some(route));
                    return submit(&worker, None, offer, true, tracking).await;
                }
                Ok(AttemptOutcome::Retry)
            }
        };
        let mut deliveries = DirectDeliveries {
            worker: Some(worker.clone()),
            ..Default::default()
        };
        deliveries.push(
            Delivery {
                delivery_id: "delivery".into(),
                window_id: Some("offered-window".into()),
                ..Default::default()
            },
            &send,
        );

        let request = |session: &str| RecordDeliveryReceiptRequest {
            command_id: "hook".into(),
            receipt: DeliveryReceipt {
                delivery_id: reference.into(),
                source: ReceiptSource::AgentHook.into(),
                stage: ReceiptStage::TurnStarted.into(),
                ..Default::default()
            }
            .into(),
            hook_evidence: DeliveryHookEvidence {
                session_id: session.into(),
                token_digest: digest.to_vec(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        worker
            .record_delivery_receipt(request("another"))
            .await
            .unwrap();
        assert_eq!(started.get().unwrap().route(), None);
        worker
            .record_delivery_receipt(request("current"))
            .await
            .unwrap();
        assert_eq!(started.get().unwrap().route(), Some(route));
        tokio::time::pause();
        deliveries.advance(&send).await.unwrap();
        tokio::time::timeout(FIRST_RETRY / 2, deliveries.advance(&send))
            .await
            .unwrap()
            .unwrap();
        // Keep the retry timer deterministic without advancing the RPC deadline.
        tokio::time::resume();
        deliveries.advance(&send).await.unwrap();
        assert!(deliveries.offers.is_empty());
        deliveries.advance(&send).await.unwrap();
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 3);
        let mut expected = vec![
            0x18,
            DirectDeliveryOutcome::HandedOff as u8,
            0x28,
            route as u8,
        ];
        crate::delivery::tests::append_fixture_field(&mut expected, 0x32, b"offered-window");
        expected.extend([0x48, 0x00]); // reconciliation_pending = false
        assert!(requests[2].ends_with(&expected));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn native_failures_never_use_the_terminal() {
        use azami_plugin::NonSubmissionReason;

        for route in [
            DirectDeliveryRoute::SessionSocket,
            DirectDeliveryRoute::SessionQueue,
        ] {
            for outcome in [
                SubmissionOutcome::Unavailable,
                SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::DeadlineExpired),
                SubmissionOutcome::DefinitiveNonSubmission(
                    NonSubmissionReason::RejectedBeforeInput,
                ),
                SubmissionOutcome::Uncertain,
            ] {
                let (selected, result) = submit_current(
                    std::future::ready(DirectInput::Native(route, outcome)),
                    async { panic!("native-only delivery cannot call the terminal") },
                )
                .await;
                assert_eq!(selected, route);
                assert!(matches!(
                    result,
                    Err(DirectFailure::NativeUnavailable
                        | DirectFailure::NativeDeadline
                        | DirectFailure::NativeRefused
                        | DirectFailure::NativeUnconfirmed
                        | DirectFailure::CodexUnconfirmed)
                ));
            }
        }
    }

    #[tokio::test]
    async fn an_unobserved_agent_never_uses_the_terminal() {
        let (_, result) = submit_current(
            std::future::ready(DirectInput::Unobserved),
            #[cfg(unix)]
            async {
                panic!("a missing observation is not evidence of a terminal-only agent");
            },
        )
        .await;
        assert!(matches!(result, Err(DirectFailure::AgentUnavailable)));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_blocked_terminal_only_agent_can_retry() {
        let attempts = std::cell::Cell::new(0);
        let (route, result) = submit_current(std::future::ready(DirectInput::Terminal), async {
            attempts.set(attempts.get() + 1);
            Ok(SubmissionOutcome::DefinitiveNonSubmission(
                azami_plugin::NonSubmissionReason::AgentBlocked,
            ))
        })
        .await;
        assert_eq!(route, DirectDeliveryRoute::Terminal);
        assert!(matches!(result, Err(DirectFailure::WindowUnavailable)));
        assert_eq!(attempts.get(), 1);
    }

    #[tokio::test]
    async fn a_waiting_target_does_not_hold_up_another_target() {
        let mut deliveries = DirectDeliveries::default();
        let first_released = Arc::new(Notify::new());
        let (started, mut received) = mpsc::unbounded_channel();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let submit = |offer: Delivery, _retrying, _| {
            let first_released = first_released.clone();
            let started = started.clone();
            async move {
                let first = offer.delivery_id == "first";
                started.send(offer.delivery_id).unwrap();
                if first {
                    tokio::time::timeout_at(deadline, first_released.notified())
                        .await
                        .expect("timed out waiting to release the first target");
                }
                Ok(AttemptOutcome::Complete)
            }
        };
        for (delivery_id, target) in [("first", "a"), ("second", "a"), ("other", "b")] {
            deliveries.push(
                Delivery {
                    delivery_id: delivery_id.into(),
                    pane_id: target.into(),
                    ..Default::default()
                },
                &submit,
            );
        }

        deliveries.advance(&submit).await.unwrap();
        let mut initial = tokio::time::timeout_at(deadline, async {
            [
                received.recv().await.unwrap(),
                received.recv().await.unwrap(),
            ]
        })
        .await
        .expect("timed out waiting for both initial targets to start");
        initial.sort();
        assert_eq!(initial, ["first", "other"]);
        let advance = deliveries.advance(&submit);
        tokio::pin!(advance);
        assert!(
            poll_fn(|cx| Poll::Ready(advance.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        first_released.notify_one();
        advance.await.unwrap();
        assert_eq!(
            tokio::time::timeout_at(deadline, received.recv())
                .await
                .expect("timed out waiting for the second offer to start")
                .as_deref(),
            Some("second")
        );
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_lost_native_reply_retries_after_later_input_to_the_same_target() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::time::Instant;

        let mut deliveries = DirectDeliveries::default();
        let attempts = Arc::new(AtomicUsize::new(0));
        let (sent, mut received) = mpsc::unbounded_channel();
        let start = Instant::now();
        let submit = |offer: Delivery, retrying, _| {
            let attempts = attempts.clone();
            let sent = sent.clone();
            async move {
                let failure = if offer.delivery_id == "first" {
                    match attempts.fetch_add(1, Ordering::Relaxed) {
                        0 => Some(SubmissionOutcome::Uncertain),
                        1 => Some(SubmissionOutcome::Unavailable),
                        _ => None,
                    }
                } else {
                    None
                };
                sent.send((
                    offer.delivery_id,
                    offer.short_reference,
                    retrying,
                    start.elapsed(),
                ))
                .unwrap();
                let native = failure.unwrap_or(SubmissionOutcome::ConfirmedHandoff(
                    azami_plugin::HandoffEvidence {
                        socket_process: None,
                        receipt_id: None,
                        observed_at: None,
                    },
                ));
                let (_, outcome) = submit_current(
                    std::future::ready(DirectInput::Native(
                        DirectDeliveryRoute::SessionSocket,
                        native,
                    )),
                    async { panic!("a retry must stay on the native route") },
                )
                .await;
                Ok(disposition(&outcome))
            }
        };
        for id in ["first", "later"] {
            deliveries.push(
                Delivery {
                    delivery_id: id.into(),
                    pane_id: "same".into(),
                    short_reference: "same-ref".into(),
                    ..Default::default()
                },
                &submit,
            );
        }
        for _ in 0..6 {
            deliveries.advance(&submit).await.unwrap();
        }
        let started: Vec<_> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert_eq!(
            started,
            [
                (
                    "first".to_owned(),
                    "same-ref".to_owned(),
                    false,
                    Duration::ZERO
                ),
                (
                    "later".to_owned(),
                    "same-ref".to_owned(),
                    false,
                    Duration::ZERO
                ),
                (
                    "first".to_owned(),
                    "same-ref".to_owned(),
                    true,
                    REPLY_LOST_RETRY
                ),
                (
                    "first".to_owned(),
                    "same-ref".to_owned(),
                    true,
                    REPLY_LOST_RETRY * 3,
                ),
            ]
        );
        assert!(deliveries.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_codex_reply_that_cannot_be_reconciled_waits_for_a_new_connection() {
        let (sent, mut received) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, tracking: DirectTracking| {
            sent.send((offer.retransmission, tracking.codex_unconfirmed))
                .unwrap();
            std::future::ready(Ok(if offer.retransmission || tracking.codex_unconfirmed {
                AttemptOutcome::RecheckOnReconnect
            } else {
                AttemptOutcome::CodexRetryUnconfirmed
            }))
        };
        let mut offer = Delivery {
            delivery_id: "delivery".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            ..Default::default()
        };
        let mut first = DirectDeliveries::default();
        first.push(offer.clone(), &submit);
        assert_eq!(received.recv().await.unwrap(), (false, false));
        for _ in 0..3 {
            first.advance(&submit).await.unwrap();
        }
        assert_eq!(received.try_recv().unwrap(), (false, true));

        offer.retransmission = true;
        assert!(first.events.is_empty());
        assert!(received.try_recv().is_err());
        let mut replacement = DirectDeliveries::with_windows(first.windows());
        drop(first);
        replacement.push(offer, &submit);
        replacement.advance(&submit).await.unwrap();
        assert_eq!(received.try_recv().unwrap(), (true, false));
        replacement.advance(&submit).await.unwrap();
        assert!(replacement.events.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_codex_offer_can_be_rechecked_without_holding_later_input() {
        let mut deliveries = DirectDeliveries::default();
        let (sent, mut received) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, _: DirectTracking| {
            sent.send(offer.delivery_id.clone()).unwrap();
            std::future::ready(Ok(if offer.retransmission {
                AttemptOutcome::RecheckOnReconnect
            } else {
                AttemptOutcome::Complete
            }))
        };
        let uncertain = Delivery {
            delivery_id: "uncertain".into(),
            pane_id: "pane".into(),
            retransmission: true,
            ..Default::default()
        };
        deliveries.push(uncertain.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.events.is_empty());

        deliveries.push(
            Delivery {
                delivery_id: "later".into(),
                pane_id: "pane".into(),
                ..Default::default()
            },
            &submit,
        );
        deliveries.advance(&submit).await.unwrap();
        // A new offer after a changed observation may recheck on this connection.
        deliveries.push(uncertain, &submit);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();

        assert_eq!(received.try_recv().unwrap(), "uncertain");
        assert_eq!(received.try_recv().unwrap(), "later");
        assert_eq!(received.try_recv().unwrap(), "uncertain");
        assert!(deliveries.events.is_empty());
        assert!(received.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_codex_check_does_not_cancel_the_body_offer() {
        let mut deliveries = DirectDeliveries::default();
        let (submitted, mut submissions) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _: bool, tracking: DirectTracking| {
            let submitted = submitted.clone();
            async move {
                if !*tracking.cancelled.borrow() {
                    submitted
                        .send(offer.message.as_option().map(|body| body.body.clone()))
                        .unwrap();
                }
                Ok(AttemptOutcome::Complete)
            }
        };
        let mut body = Delivery {
            delivery_id: "delivery:message:fixture".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            short_reference: "aaaaaaaa".into(),
            purpose: azami_client::DeliveryPurpose::TeamMessage.into(),
            action: azami_client::DeliveryAction::DirectHandOff.into(),
            ..Default::default()
        };
        body.message.get_or_insert_default().body = "One Message".into();
        let check = Delivery {
            short_reference: String::new(),
            action: azami_client::DeliveryAction::CheckRecovery.into(),
            message: Default::default(),
            ..body.clone()
        };
        deliveries.push(body, &submit);
        deliveries.push(check, &submit);
        while deliveries.has_work() {
            deliveries.advance(&submit).await.unwrap();
        }
        let attempts: Vec<_> = std::iter::from_fn(|| submissions.try_recv().ok()).collect();
        assert_eq!(attempts.len(), 2);
        assert!(attempts.contains(&Some("One Message".into())));
        assert!(attempts.contains(&None));
    }

    #[tokio::test]
    async fn a_failed_codex_check_report_keeps_the_body_offer_in_flight() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use azami_client::{CodexDeliveryCheck, codex_delivery_check::State};

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY])
            .collect();
        for expired in [false, true] {
            let (status, failure) = if expired {
                (
                    "400 Bad Request",
                    r#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#,
                )
            } else {
                (
                    "503 Service Unavailable",
                    r#"{"code":"unavailable","message":"Worker registration is unavailable"}"#,
                )
            };
            let mut responses =
                vec![(RPC, status, "application/json", failure.as_bytes().to_vec())];
            if !expired {
                responses.push((RPC, "200 OK", "application/proto", Vec::new()));
            }
            let (worker, server) =
                connect_fixture_worker_with_capabilities(responses, &capabilities).await;
            let mut deliveries = DirectDeliveries::default();
            let body_started = Arc::new(Notify::new());
            let finish_body = Arc::new(Notify::new());
            let (submitted, mut submissions) = mpsc::unbounded_channel();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            let submit = |offer: Delivery, _: bool, tracking: DirectTracking| {
                let worker = worker.clone();
                let body_started = body_started.clone();
                let finish_body = finish_body.clone();
                let submitted = submitted.clone();
                async move {
                    let mut request = ReportDirectDeliveryOutcomeRequest {
                        delivery_id: offer.delivery_id.clone(),
                        window_id: offer.window_id.clone(),
                        route: DirectDeliveryRoute::SessionQueue.into(),
                        ..Default::default()
                    };
                    if crate::delivery::is_codex_delivery_check(&offer) {
                        request.codex_check = CodexDeliveryCheck {
                            state: State::StillUnloaded.into(),
                            session_id: offer.expected_session_id,
                            ..Default::default()
                        }
                        .into();
                    } else {
                        body_started.notify_one();
                        tokio::time::timeout_at(deadline, finish_body.notified())
                            .await
                            .expect("timed out waiting to finish the in-flight Codex body offer");
                        assert!(!*tracking.cancelled.borrow());
                        submitted.send(offer.message.body.clone()).unwrap();
                        request.outcome = DirectDeliveryOutcome::HandedOff.into();
                    }
                    worker.report_direct_delivery_outcome(request).await?;
                    Ok(AttemptOutcome::Complete)
                }
            };
            let mut body = Delivery {
                delivery_id: "delivery:message:fixture".into(),
                pane_id: "pane".into(),
                window_id: Some("window".into()),
                expected_session_id: "session".into(),
                short_reference: "aaaaaaaa".into(),
                purpose: azami_client::DeliveryPurpose::TeamMessage.into(),
                action: azami_client::DeliveryAction::DirectHandOff.into(),
                ..Default::default()
            };
            body.message.get_or_insert_default().body = "One Message".into();
            let check = Delivery {
                recovery_check_id: body.delivery_id.clone(),
                short_reference: String::new(),
                action: azami_client::DeliveryAction::CheckRecovery.into(),
                message: Default::default(),
                ..body.clone()
            };
            deliveries.push(body, &submit);
            tokio::time::timeout_at(deadline, body_started.notified())
                .await
                .expect("timed out waiting for the in-flight Codex body offer to start");
            deliveries.push(check, &submit);
            let result = deliveries.advance(&submit).await;
            if expired {
                assert_eq!(
                    result.unwrap_err().code(),
                    "worker_delivery_connection_expired"
                );
                assert!(submissions.try_recv().is_err());
                assert_eq!(server.await.unwrap().len(), 1);
            } else {
                assert_eq!(result, Ok(()));
                finish_body.notify_one();
                deliveries.advance(&submit).await.unwrap();
                assert_eq!(submissions.try_recv().unwrap(), "One Message");
                assert!(submissions.try_recv().is_err());
                assert_eq!(server.await.unwrap().len(), 2);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_fresh_conversation_offer_replaces_a_definitively_unsent_retry_in_the_same_window() {
        let mut deliveries = DirectDeliveries::default();
        let (attempted, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
            assert!(!retrying && !tracking.codex_unconfirmed && !offer.retransmission);
            let outcome = if offer.expected_session_id == "conversation-a" {
                AttemptOutcome::Retry
            } else {
                AttemptOutcome::Complete
            };
            attempted
                .send((offer.expected_session_id, offer.short_reference))
                .unwrap();
            std::future::ready(Ok(outcome))
        };
        let mut offer = Delivery {
            delivery_id: "delivery".into(),
            pane_id: "pane".into(),
            window_id: Some("same-window".into()),
            expected_session_id: "conversation-a".into(),
            short_reference: "aaaaaaaa".into(),
            ..Default::default()
        };
        deliveries.push(offer.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();

        offer.expected_session_id = "conversation-b".into();
        offer.short_reference = "bbbbbbbb".into();
        deliveries.push(offer, &submit);
        while !deliveries.events.is_empty() {
            deliveries.advance(&submit).await.unwrap();
        }
        assert_eq!(
            attempts.try_recv().unwrap(),
            ("conversation-a".into(), "aaaaaaaa".into())
        );
        assert_eq!(
            attempts.try_recv().unwrap(),
            ("conversation-b".into(), "bbbbbbbb".into())
        );
        assert!(attempts.try_recv().is_err());
        assert!(deliveries.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn removing_a_target_cancels_its_pending_retry() {
        let mut deliveries = DirectDeliveries::default();
        let submit = |_: Delivery, retrying: bool, _| async move {
            assert!(!retrying, "the removed target must not retry");
            Ok(AttemptOutcome::Retry)
        };
        deliveries.push(
            Delivery {
                delivery_id: "first".into(),
                pane_id: "closed".into(),
                ..Default::default()
            },
            &submit,
        );
        deliveries.advance(&submit).await.unwrap();
        deliveries
            .windows()
            .observe(&ObservationPayload::PaneRemoved("closed".into()));
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.events.is_empty());
        assert!(deliveries.offers.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn closing_the_window_reports_the_final_outcome_once() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use buffa::Message as _;

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY])
            .collect();
        for (route, expected) in [
            (
                DirectDeliveryRoute::SessionQueue,
                DirectDeliveryOutcome::InputUnknown,
            ),
            (
                DirectDeliveryRoute::SessionSocket,
                DirectDeliveryOutcome::NotHandedOff,
            ),
        ] {
            let codex = route == DirectDeliveryRoute::SessionQueue;
            let (worker, server) = connect_fixture_worker_with_capabilities(
                vec![(RPC, "200 OK", "application/proto", Vec::new()); if codex { 2 } else { 1 }],
                &capabilities,
            )
            .await;
            let (_, heartbeat) = tokio::sync::watch::channel(false);
            let mut deliveries =
                DirectDeliveries::with_heartbeat(Arc::default(), heartbeat, Some(worker.clone()));
            let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
                assert!(!retrying, "the closed pane must never be entered again");
                let worker = worker.clone();
                async move {
                    report_attempt(
                        &worker,
                        offer,
                        retrying,
                        &tracking,
                        (
                            route,
                            Err(if codex {
                                DirectFailure::CodexUnconfirmed
                            } else {
                                DirectFailure::NativeRefused
                            }),
                        ),
                    )
                    .await
                }
            };
            let mut offer = Delivery {
                delivery_id: "delivery:message:fixture".into(),
                pane_id: "pane".into(),
                window_id: Some("window".into()),
                direct_offer_reference: Some("original-offer".into()),
                ..Default::default()
            };
            offer.message.get_or_insert_default().message_id = "message:fixture".into();
            deliveries.push(offer, &submit);
            deliveries.advance(&submit).await.unwrap();
            assert!(
                !server.is_finished(),
                "the original attempt has no final outcome yet"
            );
            deliveries
                .windows()
                .observe(&ObservationPayload::PaneRemoved("pane".into()));
            deliveries.advance(&submit).await.unwrap();
            assert!(deliveries.offers.is_empty());
            assert!(
                deliveries.has_work(),
                "the removed offer must report its end"
            );
            deliveries.advance(&submit).await.unwrap();
            let responses = server.await.unwrap();
            let (pending, final_reports) = if codex {
                let (start, remaining) = responses.split_first().unwrap();
                (
                    Some(ReportDirectDeliveryOutcomeRequest::decode_from_slice(start).unwrap()),
                    remaining,
                )
            } else {
                (None, responses.as_slice())
            };
            if let Some(pending) = pending {
                assert_eq!(
                    pending.outcome.as_known(),
                    Some(DirectDeliveryOutcome::InputUnknown)
                );
                assert_eq!(pending.reconciliation_pending, Some(true));
            }
            let [report] = final_reports else {
                panic!("expected one end report")
            };
            let report = ReportDirectDeliveryOutcomeRequest::decode_from_slice(report).unwrap();
            assert_eq!(report.outcome.as_known(), Some(expected));
            assert_eq!(report.reconciliation_pending, Some(false));
            if expected == DirectDeliveryOutcome::NotHandedOff {
                assert_eq!(report.reason, DirectFailure::NativeRefused.to_string());
            }
            assert_eq!(
                report.direct_offer_reference.as_deref(),
                Some("original-offer")
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn closing_the_window_reports_the_end_of_codex_reconciliation() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use buffa::Message as _;

        #[derive(Debug)]
        enum Resume {
            Heartbeat,
            DelayedRetry,
            PaneQueue,
        }

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        const DELIVERY: &str = "delivery:message:fixture";
        const PANE: &str = "pane";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY])
            .collect();
        for (resume, accepted_turn) in [
            (Resume::Heartbeat, false),
            (Resume::Heartbeat, true),
            (Resume::DelayedRetry, false),
            (Resume::PaneQueue, false),
        ] {
            let (worker, server) = connect_fixture_worker_with_capabilities(
                vec![(RPC, "200 OK", "application/proto", Vec::new()); 2],
                &capabilities,
            )
            .await;
            let (heartbeat, ticks) = tokio::sync::watch::channel(false);
            let mut deliveries =
                DirectDeliveries::with_heartbeat(Arc::default(), ticks, Some(worker.clone()));
            let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
                assert!(
                    !retrying,
                    "a closed window must not get another input attempt"
                );
                let worker = worker.clone();
                async move {
                    report_attempt(
                        &worker,
                        offer,
                        retrying,
                        &tracking,
                        (
                            DirectDeliveryRoute::SessionQueue,
                            Err(if accepted_turn {
                                DirectFailure::CodexTurnPending
                            } else {
                                DirectFailure::CodexEndpointUnavailable
                            }),
                        ),
                    )
                    .await
                }
            };
            let mut offer = Delivery {
                delivery_id: DELIVERY.into(),
                pane_id: PANE.into(),
                window_id: Some("window".into()),
                direct_offer_reference: Some("original-offer".into()),
                ..Default::default()
            };
            offer.message.get_or_insert_default().message_id = "message:fixture".into();
            deliveries.push(offer, &submit);
            deliveries.advance(&submit).await.unwrap();
            assert_eq!(
                deliveries.waiting_for_codex[DELIVERY]
                    .endpoint_wait_deadline
                    .is_none(),
                accepted_turn,
                "an acknowledged turn cannot consume the endpoint wait"
            );
            deliveries
                .windows()
                .observe(&ObservationPayload::PaneRemoved(PANE.into()));
            match resume {
                Resume::Heartbeat => {
                    heartbeat.send_replace(true);
                    deliveries.advance(&submit).await.unwrap();
                }
                Resume::DelayedRetry => {
                    let attempt = deliveries.waiting_for_codex.remove(DELIVERY).unwrap();
                    deliveries
                        .events
                        .spawn(async { Event::RetryReady(attempt) });
                    deliveries.advance(&submit).await.unwrap();
                }
                Resume::PaneQueue => {
                    let attempt = deliveries.waiting_for_codex.remove(DELIVERY).unwrap();
                    deliveries
                        .waiting
                        .insert(PANE.into(), VecDeque::from([attempt]));
                    deliveries.take_next(PANE, &submit);
                }
            }
            assert!(deliveries.offers.is_empty());
            assert!(
                deliveries.has_work(),
                "missing end report through {resume:?}"
            );
            deliveries.advance(&submit).await.unwrap();
            let requests = server.await.unwrap();
            assert_eq!(requests.len(), 2);
            for (bytes, pending) in requests.into_iter().zip([true, false]) {
                let request =
                    ReportDirectDeliveryOutcomeRequest::decode_from_slice(&bytes).unwrap();
                assert_eq!(
                    request.outcome.as_known(),
                    Some(DirectDeliveryOutcome::InputUnknown)
                );
                assert_eq!(request.reconciliation_pending, Some(pending));
                assert_eq!(
                    request.direct_offer_reference.as_deref(),
                    Some("original-offer")
                );
                assert_eq!(request.window_id.as_deref(), Some("window"));
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_pending_queue_acceptance_report_does_not_block_the_same_window() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_reply_gate,
        };
        use buffa::Message;

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.codex-awaiting-pickup",
            ])
            .collect();
        let report_opened = Arc::new(Notify::new());
        let drop_ack = Arc::new(Notify::new());
        let finish_withdrawal = Arc::new(Notify::new());
        let (worker, server) = connect_fixture_worker_with_reply_gate(
            vec![
                (RPC, "disconnect", "", Vec::new()),
                (RPC, "200 OK", "application/proto", Vec::new()),
                (RPC, "200 OK", "application/proto", Vec::new()),
            ],
            &capabilities,
            |_| Duration::ZERO,
            "generation",
            {
                let (opened, drop_ack, finish_withdrawal) = (
                    report_opened.clone(),
                    drop_ack.clone(),
                    finish_withdrawal.clone(),
                );
                move |index| {
                    let (opened, drop_ack, finish_withdrawal) =
                        (opened.clone(), drop_ack.clone(), finish_withdrawal.clone());
                    async move {
                        if index == 1 {
                            opened.notify_one();
                            drop_ack.notified().await;
                        } else if index == 2 {
                            finish_withdrawal.notified().await;
                        }
                    }
                }
            },
            3_000,
        )
        .await;
        let (_heartbeat, ticks) = tokio::sync::watch::channel(false);
        let mut deliveries =
            DirectDeliveries::with_heartbeat(Arc::default(), ticks, Some(worker.clone()));
        let (submitted, mut submissions) = mpsc::unbounded_channel();
        let finish_second = Arc::new(Notify::new());
        let submit = |offer: Delivery, retrying, tracking: DirectTracking| {
            let submitted = submitted.clone();
            let finish_second = finish_second.clone();
            let worker = worker.clone();
            async move {
                submitted
                    .send((offer.delivery_id.clone(), retrying))
                    .unwrap();
                if offer.delivery_id == "first" {
                    report_attempt(
                        &worker,
                        offer,
                        retrying,
                        &tracking,
                        (
                            DirectDeliveryRoute::CodexQueued,
                            Err(DirectFailure::CodexAwaitingPickup),
                        ),
                    )
                    .await
                } else {
                    finish_second.notified().await;
                    report_attempt(
                        &worker,
                        offer,
                        retrying,
                        &tracking,
                        (DirectDeliveryRoute::CodexQueued, Ok(())),
                    )
                    .await
                }
            }
        };
        for id in ["first", "second"] {
            let mut offer = Delivery {
                delivery_id: id.into(),
                pane_id: "same-pane".into(),
                window_id: Some("same-window".into()),
                direct_offer_reference: Some(id.into()),
                ..Default::default()
            };
            offer.message.get_or_insert_default().message_id = format!("message:{id}");
            deliveries.push(offer, &submit);
        }
        let guard = Duration::from_secs(1);
        assert_eq!(
            tokio::time::timeout(guard, submissions.recv())
                .await
                .unwrap()
                .unwrap(),
            ("first".into(), false)
        );
        let next = tokio::time::timeout(guard, async {
            let mut report_started = false;
            let mut next_input = None;
            while !report_started || next_input.is_none() {
                tokio::select! {
                    result = deliveries.advance(&submit) => result.unwrap(),
                    () = report_opened.notified(), if !report_started => report_started = true,
                    input = submissions.recv(), if next_input.is_none() => next_input = input,
                }
            }
            next_input
        })
        .await;
        assert_eq!(
            next.ok().flatten(),
            Some(("second".into(), false)),
            "the unanswered queue acceptance RPC must not hold the input slot"
        );

        deliveries.withdraw(&Delivery {
            delivery_id: "first".into(),
            window_id: Some("same-window".into()),
            ..Default::default()
        });
        drop_ack.notify_one();
        tokio::time::timeout(guard, deliveries.advance(&submit))
            .await
            .expect("A's acceptance response was lost")
            .expect("a stale acceptance report must leave B on the same connection");
        finish_withdrawal.notify_one();
        finish_second.notify_one();
        tokio::time::timeout(guard, async {
            while deliveries.has_work() {
                deliveries.advance(&submit).await.unwrap();
            }
        })
        .await
        .unwrap();
        let bodies = server.await.unwrap();
        let second = ReportDirectDeliveryOutcomeRequest::decode(&mut bodies[2].as_slice()).unwrap();
        assert_eq!(second.delivery_id, "second");
        assert_eq!(
            second.outcome.as_known(),
            Some(DirectDeliveryOutcome::HandedOff)
        );
        assert!(submissions.try_recv().is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_expired_reconciliation_leaves_other_delivery_work_running() {
        for queue_found in [false, true] {
            assert_expired_reconciliation_keeps_other_work_running(queue_found).await;
        }
    }

    #[cfg(unix)]
    async fn assert_expired_reconciliation_keeps_other_work_running(queue_found: bool) {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use buffa::Message as _;

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([
                azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY,
                "worker.codex-awaiting-pickup",
            ])
            .collect();
        let accepted = (RPC, "200 OK", "application/proto", Vec::new());
        let (worker, server) = connect_fixture_worker_with_capabilities(
            vec![
                accepted.clone(),
                (RPC, "400 Bad Request", "application/json",
                    br#"{"code":"failed_precondition","message":"direct_delivery_offer_unavailable"}"#.to_vec()),
                accepted.clone(),
                accepted,
            ],
            &capabilities,
        ).await;
        let (heartbeat, ticks) = tokio::sync::watch::channel(false);
        let mut deliveries =
            DirectDeliveries::with_heartbeat(Arc::default(), ticks, Some(worker.clone()));
        let other_started = Arc::new(Notify::new());
        let finish_other = Arc::new(Notify::new());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
            let worker = worker.clone();
            let other_started = other_started.clone();
            let finish_other = finish_other.clone();
            async move {
                let mut route = DirectDeliveryRoute::SessionQueue;
                let outcome = if offer.pane_id == "other-pane" {
                    other_started.notify_one();
                    tokio::time::timeout_at(deadline, finish_other.notified())
                        .await
                        .expect("timed out waiting to finish the other pane's delivery");
                    assert!(!*tracking.cancelled.borrow());
                    Ok(())
                } else {
                    if retrying {
                        assert!(offer.message.body.is_empty());
                    }
                    if retrying && queue_found {
                        route = DirectDeliveryRoute::CodexQueued;
                        Err(DirectFailure::CodexAwaitingPickup)
                    } else {
                        Err(DirectFailure::CodexEndpointUnavailable)
                    }
                };
                report_attempt(&worker, offer, retrying, &tracking, (route, outcome)).await
            }
        };
        for (id, pane) in [("expired", "pane"), ("other", "other-pane")] {
            let mut offer = Delivery {
                delivery_id: format!("delivery:message:{id}"),
                pane_id: pane.into(),
                window_id: Some(pane.into()),
                direct_offer_reference: Some(id.into()),
                ..Default::default()
            };
            let message = offer.message.get_or_insert_default();
            message.message_id = format!("message:{id}");
            message.body = id.into();
            deliveries.push(offer, &submit);
            if id == "expired" {
                deliveries.advance(&submit).await.unwrap();
            }
        }
        tokio::time::timeout_at(deadline, other_started.notified())
            .await
            .expect("timed out waiting for the other pane's delivery to start");
        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        while deliveries.offers.contains_key("delivery:message:expired") {
            deliveries.advance(&submit).await.unwrap();
        }
        assert!(deliveries.offers.contains_key("delivery:message:other"));
        deliveries.advance(&submit).await.unwrap();
        finish_other.notify_one();
        while deliveries.has_work() {
            deliveries.advance(&submit).await.unwrap();
        }
        let requests = server.await.unwrap();
        let reports: Vec<_> = requests
            .into_iter()
            .map(|bytes| {
                let report = ReportDirectDeliveryOutcomeRequest::decode_from_slice(&bytes).unwrap();
                (
                    report.direct_offer_reference.unwrap(),
                    report.reconciliation_pending,
                    report.outcome.as_known(),
                )
            })
            .collect();
        assert_eq!(
            reports,
            [
                (
                    "expired".into(),
                    Some(true),
                    Some(DirectDeliveryOutcome::InputUnknown)
                ),
                (
                    "expired".into(),
                    (!queue_found).then_some(true),
                    Some(if queue_found {
                        DirectDeliveryOutcome::CodexAwaitingPickup
                    } else {
                        DirectDeliveryOutcome::InputUnknown
                    })
                ),
                (
                    "expired".into(),
                    Some(false),
                    Some(DirectDeliveryOutcome::InputUnknown)
                ),
                (
                    "other".into(),
                    Some(false),
                    Some(DirectDeliveryOutcome::HandedOff)
                ),
            ]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_unknown_reports_whether_the_same_offer_stays_live() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use buffa::Message as _;

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let (worker, server) = connect_fixture_worker_with_capabilities(
            vec![(RPC, "200 OK", "application/proto", Vec::new()); 3],
            &FIXTURE_DELIVERY_CAPABILITIES
                .iter()
                .copied()
                .chain([azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY])
                .collect::<Vec<_>>(),
        )
        .await;
        let mut offer = Delivery {
            delivery_id: "delivery:message:fixture".into(),
            window_id: Some("window".into()),
            direct_offer_reference: Some("original-offer".into()),
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = "message:fixture".into();
        for (failure, expected) in [
            (
                DirectFailure::CodexUnconfirmed,
                AttemptOutcome::CodexRetryUnconfirmed,
            ),
            (
                DirectFailure::CodexEndpointUnavailable,
                AttemptOutcome::AwaitCodexEndpoint,
            ),
            (
                DirectFailure::CodexRecheckOnReconnect,
                AttemptOutcome::RecheckOnReconnect,
            ),
        ] {
            let outcome = report_attempt(
                &worker,
                offer.clone(),
                false,
                &DirectTracking::default(),
                (DirectDeliveryRoute::SessionQueue, Err(failure)),
            )
            .await
            .unwrap();
            assert_eq!(outcome, expected);
        }
        let requests = server.await.unwrap();
        assert_eq!(requests.len(), 3);
        for (bytes, pending) in requests.into_iter().zip([true, true, false]) {
            let request = ReportDirectDeliveryOutcomeRequest::decode_from_slice(&bytes).unwrap();
            assert_eq!(
                request.outcome.as_known(),
                Some(DirectDeliveryOutcome::InputUnknown)
            );
            assert_eq!(request.reconciliation_pending, Some(pending));
            assert_eq!(request.direct_offer_reference, offer.direct_offer_reference);
        }
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_heartbeat_rechecks_the_same_offer_after_the_codex_endpoint_returns() {
        let default = Duration::from_millis(azami_config::DEFAULT_DELIVERY_DEADLINE_MS.get());
        for budget in [Duration::from_secs(2), default, Duration::from_secs(60)] {
            for queued in [false, true] {
                assert_codex_endpoint_returns(queued, budget).await;
            }
        }
    }

    #[cfg(unix)]
    async fn assert_codex_endpoint_returns(queued: bool, budget: Duration) {
        use futures_util::FutureExt as _;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (heartbeat, ticks) = tokio::sync::watch::channel(false);
        let mut deliveries = DirectDeliveries::with_heartbeat(Arc::default(), ticks, None);
        deliveries.delivery_budget = budget;
        let available = AtomicBool::new(false);
        let (sent, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, tracking: DirectTracking| {
            tracking.queue_reported.store(queued, Ordering::Relaxed);
            sent.send((offer, tracking.codex_unconfirmed)).unwrap();
            std::future::ready(Ok(if available.load(Ordering::Relaxed) {
                AttemptOutcome::Complete
            } else {
                AttemptOutcome::AwaitCodexEndpoint
            }))
        };
        let mut original = Delivery {
            delivery_id: "uncertain".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            expected_session_id: "original-session".into(),
            short_reference: "1234abcd".into(),
            retransmission: true,
            ..Default::default()
        };
        let message = original.message.get_or_insert_default();
        message.message_id = "message:original".into();
        message.body = "Original body".into();
        deliveries.push(original.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), (original.clone(), false));
        assert!(deliveries.advance(&submit).now_or_never().is_none());

        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        let (waiting, reconcile_only) = attempts.try_recv().unwrap();
        assert!(reconcile_only);
        assert!(waiting.message.as_option().unwrap().body.is_empty());
        assert_eq!(deliveries.waiting_for_codex.len(), 1);

        assert_eq!(
            deliveries.waiting_for_codex[&original.delivery_id].endpoint_wait_deadline,
            (!queued).then(|| tokio::time::Instant::now() + budget)
        );
        let budget_ms = budget.as_millis() as u64;
        tokio::time::advance(Duration::from_millis(budget_ms - 1)).await;
        available.store(true, Ordering::Relaxed);
        tokio::time::advance(Duration::from_millis(2)).await;
        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        let (offer, reconcile_only) = attempts.try_recv().unwrap();
        assert!(reconcile_only);
        let mut expected = original;
        expected.message.as_option_mut().unwrap().body.clear();
        assert_eq!(offer, expected);
        assert!(deliveries.waiting_for_codex.is_empty());
        assert!(attempts.try_recv().is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn direct_rechecks_leave_the_same_window_input_slot_free() {
        use crate::delivery::tests::connect_fixture_worker;

        let (worker, server) = connect_fixture_worker(Vec::new()).await;
        assert!(server.await.unwrap().is_empty());
        tokio::time::pause();
        for finish in ["confirm", "withdraw", "remove"] {
            let (heartbeat, ticks) = tokio::sync::watch::channel(false);
            let mut deliveries = DirectDeliveries::with_heartbeat(Arc::default(), ticks, None);
            let release = Arc::new(Notify::new());
            let (sent, mut submissions) = mpsc::unbounded_channel();
            let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
                sent.send((offer.delivery_id.clone(), offer.message.body.clone()))
                    .unwrap();
                let worker = worker.clone();
                let release = release.clone();
                async move {
                    if offer.delivery_id == "later" {
                        return Ok(AttemptOutcome::Complete);
                    }
                    if !retrying {
                        return Ok(AttemptOutcome::AwaitCodexEndpoint);
                    }
                    release.notified().await;
                    report_attempt(
                        &worker,
                        offer,
                        retrying,
                        &tracking,
                        (DirectDeliveryRoute::SessionQueue, Ok(())),
                    )
                    .await
                }
            };
            let mut original = Delivery {
                delivery_id: "original".into(),
                pane_id: "pane".into(),
                window_id: Some("window".into()),
                short_reference: "1234abcd".into(),
                ..Default::default()
            };
            original.message.get_or_insert_default().body = "first body".into();
            deliveries.push(original.clone(), &submit);
            let report = deliveries.offers["original"].end_report.clone().unwrap();
            deliveries.advance(&submit).await.unwrap();
            assert_eq!(
                submissions.try_recv().unwrap(),
                ("original".into(), "first body".into())
            );
            heartbeat.send_replace(true);
            deliveries.advance(&submit).await.unwrap();
            assert_eq!(
                submissions.try_recv().unwrap(),
                ("original".into(), String::new())
            );

            let mut later = Delivery {
                delivery_id: "later".into(),
                ..original.clone()
            };
            later.message.get_or_insert_default().body = "later body".into();
            deliveries.push(later, &submit);
            assert_eq!(
                submissions.try_recv().ok(),
                Some(("later".into(), "later body".into())),
                "the pending history read held the next input in the same window"
            );
            deliveries.advance(&submit).await.unwrap();
            match finish {
                "withdraw" => deliveries.withdraw(&original),
                "remove" => deliveries
                    .windows()
                    .observe(&ObservationPayload::NativeWindowClosed("pane".into())),
                _ => {}
            }
            release.notify_one();
            while deliveries.has_work() {
                deliveries.advance(&submit).await.unwrap();
            }
            assert!(deliveries.offers.is_empty());
            assert!(submissions.try_recv().is_err());
            assert_eq!(
                report.lock().unwrap().outcome.as_known(),
                Some(if finish == "confirm" {
                    DirectDeliveryOutcome::HandedOff
                } else {
                    DirectDeliveryOutcome::InputUnknown
                })
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_recheck_report_timeout_leaves_fresh_input_running() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_reply_gate,
        };
        use buffa::Message as _;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let capabilities = [
            FIXTURE_DELIVERY_CAPABILITIES,
            &[azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY],
        ]
        .concat();
        for (status, content_type, body, connection_error) in [
            ("", "application/proto", &b""[..], None),
            (
                "401 Unauthorized",
                "application/json",
                &br#"{"code":"unauthenticated"}"#[..],
                Some("client_authentication_failed"),
            ),
            (
                "400 Bad Request",
                "application/json",
                &br#"{"code":"failed_precondition","message":"worker_delivery_connection_expired"}"#[..],
                Some("worker_delivery_connection_expired"),
            ),
        ] {
            let (worker, server) = connect_fixture_worker_with_reply_gate(
                vec![(
                    "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome",
                    status,
                    content_type,
                    body.to_vec(),
                )],
                &capabilities,
                |_| Duration::ZERO,
                "fixture-generation",
                |_| async {},
                1_000,
            )
            .await;
            let (heartbeat, ticks) = tokio::sync::watch::channel(false);
            let mut deliveries = DirectDeliveries::with_heartbeat(Arc::default(), ticks, None);
            let (fresh_started, fresh_active) = tokio::sync::watch::channel(false);
            let release = Arc::new(Notify::new());
            let completed = Arc::new(AtomicUsize::new(0));
            let submit = |offer: Delivery, retrying, tracking: DirectTracking| {
                let worker = worker.clone();
                let fresh_started = fresh_started.clone();
                let mut fresh_active = fresh_active.clone();
                let release = Arc::clone(&release);
                let completed = Arc::clone(&completed);
                async move {
                    if !offer.retransmission {
                        assert_eq!(offer.message.body, "fresh body");
                        fresh_started.send_replace(true);
                        release.notified().await;
                        completed.fetch_add(1, Ordering::Relaxed);
                        return Ok(AttemptOutcome::Complete);
                    }
                    if retrying {
                        assert!(offer.message.body.is_empty());
                        return Ok(AttemptOutcome::Complete);
                    }
                    fresh_active.wait_for(|active| *active).await.unwrap();
                    report_attempt(
                        &worker,
                        offer,
                        retrying,
                        &tracking,
                        (
                            DirectDeliveryRoute::SessionQueue,
                            Err(DirectFailure::CodexEndpointUnavailable),
                        ),
                    )
                    .await
                }
            };
            let mut old = Delivery {
                action: DeliveryAction::DirectHandOff.into(),
                delivery_id: "delivery:message:old".into(),
                pane_id: "pane".into(),
                window_id: Some("window".into()),
                short_reference: "1234abcd".into(),
                retransmission: true,
                ..Default::default()
            };
            old.message.get_or_insert_default().message_id = "message:old".into();
            let mut fresh = Delivery {
                delivery_id: "delivery:message:fresh".into(),
                short_reference: "1234abce".into(),
                retransmission: false,
                ..old.clone()
            };
            fresh.message.get_or_insert_default().message_id = "message:fresh".into();
            fresh.message.get_or_insert_default().body = "fresh body".into();
            deliveries.push(old, &submit);
            deliveries.push(fresh, &submit);
            deliveries.advance(&submit).await.unwrap();
            let outcome = tokio::time::timeout(Duration::from_secs(4), deliveries.advance(&submit))
                .await
                .expect("the recheck report must complete");
            let requests = server.await.unwrap();
            let [request] = requests.as_slice() else {
                panic!("the fixture must receive exactly one initial outcome");
            };
            let report = ReportDirectDeliveryOutcomeRequest::decode(&mut request.as_slice()).unwrap();
            assert_eq!(report.reconciliation_pending, Some(true));
            assert_eq!(report.delivery_id, "delivery:message:old");
            assert_eq!(completed.load(Ordering::Relaxed), 0);
            if let Some(code) = connection_error {
                assert_eq!(outcome.unwrap_err().code(), code);
                continue;
            }
            outcome.expect("a timeout on the old recheck must not end the connection");
            assert!(deliveries.waiting_for_codex.contains_key("delivery:message:old"));
            release.notify_one();
            deliveries.advance(&submit).await.unwrap();
            assert_eq!(completed.load(Ordering::Relaxed), 1);
            heartbeat.send_replace(true);
            deliveries.advance(&submit).await.unwrap();
            deliveries.advance(&submit).await.unwrap();
            assert!(deliveries.offers.is_empty());
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn direct_rechecks_keep_the_first_socket_deadline_across_reconnects() {
        assert_socket_deadline_across_reconnects(false).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn direct_rechecks_start_the_socket_deadline_before_the_first_read() {
        assert_socket_deadline_across_reconnects(true).await;
    }

    #[cfg(unix)]
    async fn assert_socket_deadline_across_reconnects(first_read_is_interrupted: bool) {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_reply_gate,
        };
        use buffa::Message as _;

        let rpc = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let (worker, server) = connect_fixture_worker_with_reply_gate(
            vec![(rpc, "200 OK", "application/proto", Vec::new())],
            &[
                FIXTURE_DELIVERY_CAPABILITIES,
                &[azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY],
            ]
            .concat(),
            |_| Duration::ZERO,
            "generation",
            |_| async {},
            // The loopback RPC also uses a real-time deadline.
            90_000,
        )
        .await;
        tokio::time::pause();
        let windows = Arc::new(DirectWindows::default());
        let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
            let worker = worker.clone();
            async move {
                assert!(offer.retransmission);
                if first_read_is_interrupted
                    && offer.direct_offer_reference.as_deref() == Some("offer-0")
                {
                    return std::future::pending().await;
                }
                report_attempt(
                    &worker,
                    offer,
                    retrying,
                    &tracking,
                    (
                        DirectDeliveryRoute::SessionSocket,
                        Err(DirectFailure::Uncertain),
                    ),
                )
                .await
            }
        };
        let mut offer = Delivery {
            delivery_id: "delivery:message:lost".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            short_reference: "1234abcd".into(),
            retransmission: true,
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = "message:lost".into();
        let began = tokio::time::Instant::now();
        let mut first_final_report = None;
        for generation in 0..4 {
            offer.direct_offer_reference = Some(format!("offer-{generation}"));
            let mut connection = DirectDeliveries {
                windows: Arc::clone(&windows),
                worker: first_final_report.is_none().then(|| worker.clone()),
                ..DirectDeliveries::default()
            };
            connection.delivery_budget = Duration::from_secs(30);
            let disconnect = began + Duration::from_secs(20) * (generation + 1);
            connection.push(offer.clone(), &submit);
            if let Some(active) = connection.offers.get(&offer.delivery_id) {
                let report = active.end_report.clone().unwrap();
                while connection.offers.contains_key(&offer.delivery_id) {
                    match tokio::time::timeout_at(disconnect, connection.advance(&submit)).await {
                        Ok(result) => result.unwrap(),
                        Err(_) => break,
                    }
                }
                let report = report.lock().unwrap().clone();
                if report.route.as_known() == Some(DirectDeliveryRoute::SessionSocket) {
                    assert!(first_final_report.is_none());
                    assert_eq!(
                        report.outcome.as_known(),
                        Some(DirectDeliveryOutcome::InputUnknown)
                    );
                    assert_eq!(report.reconciliation_pending, Some(false));
                    first_final_report = Some(began.elapsed());
                    // The mock RPC uses a real socket. Do not advance its I/O deadline.
                    tokio::time::resume();
                    connection.advance(&submit).await.unwrap();
                    tokio::time::pause();
                }
            }
            drop(connection);
            tokio::time::advance(disconnect.saturating_duration_since(tokio::time::Instant::now()))
                .await;
        }
        assert!(
            first_final_report.is_some_and(|elapsed| (Duration::from_secs(30)
                ..Duration::from_secs(40))
                .contains(&elapsed)),
            "the unavailable notice must use the first deadline across three reconnects, got {first_final_report:?}"
        );
        let bodies = server.await.unwrap();
        assert_eq!(bodies.len(), 1);
        let report = ReportDirectDeliveryOutcomeRequest::decode(&mut bodies[0].as_slice()).unwrap();
        assert_eq!(report.delivery_id, offer.delivery_id);
        assert_eq!(report.direct_offer_reference.as_deref(), Some("offer-1"));
        assert_eq!(
            report.outcome.as_known(),
            Some(DirectDeliveryOutcome::InputUnknown)
        );
        assert_eq!(report.reconciliation_pending, Some(false));
        tokio::time::resume();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_lost_confirmed_socket_outcome_does_not_restart_the_recheck_budget() {
        check_lost_socket_confirmation(false).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_lost_socket_confirmation_reply_does_not_report_unknown_before_the_deadline() {
        check_lost_socket_confirmation(true).await;
    }

    #[cfg(unix)]
    async fn check_lost_socket_confirmation(reconfirm_before_deadline: bool) {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_reply_gate,
        };
        use buffa::Message as _;
        use std::sync::atomic::{AtomicBool, Ordering};

        let rpc = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let capabilities = [
            FIXTURE_DELIVERY_CAPABILITIES,
            &[azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY],
        ]
        .concat();
        let (worker, server) = connect_fixture_worker_with_reply_gate(
            vec![(rpc, "disconnect", "application/proto", Vec::new())],
            &capabilities,
            |_| Duration::ZERO,
            "original-generation",
            |_| async {},
            90_000,
        )
        .await;
        let windows = Arc::new(DirectWindows::default());
        let budget = Duration::from_secs(30);
        let mut offer = Delivery {
            delivery_id: "delivery:report:history-confirmed".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            short_reference: "1234abcd".into(),
            direct_offer_reference: Some("first-offer".into()),
            retransmission: true,
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = "report:history-confirmed".into();
        let history_restored = Arc::new(AtomicBool::new(false));
        let submit = |offer: Delivery, retrying, tracking: DirectTracking| {
            let worker = worker.clone();
            let history_restored = Arc::clone(&history_restored);
            async move {
                assert!(offer.retransmission);
                assert!(offer.message.body.is_empty());
                let outcome = if offer.direct_offer_reference.as_deref() == Some("first-offer")
                    || history_restored.load(Ordering::Relaxed)
                {
                    tracking
                        .socket_process
                        .set("123:456:observed-launch".into())
                        .unwrap();
                    Ok(())
                } else {
                    // The original transcript is temporarily unavailable after reconnect.
                    Err(DirectFailure::Uncertain)
                };
                report_attempt(
                    &worker,
                    offer,
                    retrying,
                    &tracking,
                    (DirectDeliveryRoute::SessionSocket, outcome),
                )
                .await
            }
        };
        let mut original = DirectDeliveries {
            windows: Arc::clone(&windows),
            delivery_budget: budget,
            worker: Some(worker.clone()),
            ..DirectDeliveries::default()
        };
        original.push(offer.clone(), &submit);
        original.advance(&submit).await.unwrap();
        original.advance(&submit).await.unwrap();
        let rpc_result = tokio::time::timeout(Duration::from_secs(5), original.advance(&submit))
            .await
            .expect("the fixture must disconnect without acknowledging HandedOff");
        assert!(rpc_result.is_err());
        drop(original);

        let received = server.await.unwrap();
        assert_eq!(received.len(), 1);
        let lost = ReportDirectDeliveryOutcomeRequest::decode(&mut received[0].as_slice()).unwrap();
        assert_eq!(
            lost.outcome.as_known(),
            Some(DirectDeliveryOutcome::HandedOff)
        );
        assert_eq!(lost.direct_offer_reference.as_deref(), Some("first-offer"));
        assert_eq!(
            lost.socket_process.as_deref(),
            Some("123:456:observed-launch")
        );

        let confirmation = if reconfirm_before_deadline {
            Some(
                connect_fixture_worker_with_reply_gate(
                    vec![(rpc, "200 OK", "application/proto", Vec::new())],
                    &capabilities,
                    |_| Duration::ZERO,
                    "replacement-generation",
                    |_| async {},
                    90_000,
                )
                .await,
            )
        } else {
            None
        };

        tokio::time::pause();
        tokio::time::advance(if reconfirm_before_deadline {
            budget - REPLY_LOST_RETRY * 3
        } else {
            budget
        })
        .await;
        offer.direct_offer_reference = Some("replacement-offer".into());
        let mut replacement = DirectDeliveries::with_windows(Arc::clone(&windows));
        replacement.delivery_budget = budget;
        replacement.worker = confirmation.as_ref().map(|(worker, _)| worker.clone());
        replacement.push(offer.clone(), &submit);
        replacement.advance(&submit).await.unwrap();
        replacement.advance(&submit).await.unwrap();

        if let Some((_, server)) = confirmation {
            assert!(
                replacement.offers.contains_key(&offer.delivery_id),
                "the replacement must not report unknown before the first deadline"
            );
            history_restored.store(true, Ordering::Relaxed);
            replacement.advance(&submit).await.unwrap();
            replacement.advance(&submit).await.unwrap();
            assert!(replacement.offers.is_empty());
            tokio::time::resume();
            replacement.advance(&submit).await.unwrap();
            let reports = server.await.unwrap();
            assert_eq!(reports.len(), 1);
            let report =
                ReportDirectDeliveryOutcomeRequest::decode(&mut reports[0].as_slice()).unwrap();
            assert_eq!(
                report.outcome.as_known(),
                Some(DirectDeliveryOutcome::HandedOff)
            );
            assert_eq!(
                report.direct_offer_reference.as_deref(),
                Some("replacement-offer")
            );
            let window = windows.window(&offer.pane_id, offer.window_id.as_deref());
            assert!(window.socket_deadlines.lock().unwrap().is_empty());
        } else {
            assert!(
                !replacement.offers.contains_key(&offer.delivery_id),
                "the first socket budget has expired, so retrying must not start a fresh budget"
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn claude_recheck_waits_for_history_or_receipt_before_reporting_unknown() {
        use crate::delivery::tests::connect_fixture_worker;
        use std::sync::atomic::{AtomicBool, Ordering};

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Evidence {
            Missing,
            History,
            Receipt,
        }

        let (worker, server) = connect_fixture_worker(Vec::new()).await;
        assert!(server.await.unwrap().is_empty());
        tokio::time::pause();
        for (kind, evidence) in [
            ("report", Evidence::Missing),
            ("report", Evidence::History),
            ("message", Evidence::Missing),
            ("message", Evidence::History),
            ("message", Evidence::Receipt),
        ] {
            let (_heartbeat, ticks) = tokio::sync::watch::channel(false);
            let mut deliveries = DirectDeliveries::with_heartbeat(Arc::default(), ticks, None);
            let budget = REPLY_LOST_RETRY * 4;
            deliveries.delivery_budget = budget;
            let late_history = std::cell::Cell::new(false);
            let saved_receipt = Arc::new(AtomicBool::new(false));
            let receipt = ReceiptProbe::new({
                let saved_receipt = Arc::clone(&saved_receipt);
                move || std::future::ready(Some(saved_receipt.load(Ordering::Relaxed)))
            });
            let submit = |offer, retrying, tracking: DirectTracking| {
                let found = late_history.get();
                let worker = worker.clone();
                async move {
                    let route = DirectDeliveryRoute::SessionSocket;
                    let deadline = tokio::time::Instant::now().into_std() + budget;
                    let (route, outcome) = if let Err(error) =
                        check_saved_receipt(tracking.receipt.as_ref(), deadline).await
                    {
                        (
                            DirectDeliveryRoute::Unspecified,
                            Err(DirectFailure::Window(error)),
                        )
                    } else if found {
                        if kind == "report" {
                            let _ = tracking
                                .socket_process
                                .set("123:456:observed-launch".into());
                        }
                        (route, Ok(()))
                    } else {
                        (route, Err(DirectFailure::Uncertain))
                    };
                    report_attempt(&worker, offer, retrying, &tracking, (route, outcome)).await
                }
            };
            let mut offer = Delivery {
                delivery_id: format!("delivery:{kind}:fixture"),
                retransmission: true,
                direct_offer_reference: Some("original-offer".into()),
                ..Default::default()
            };
            offer.message.get_or_insert_default().message_id = format!("{kind}:fixture");
            deliveries.push_with_receipt(offer.clone(), &submit, Some(receipt));
            let end_report = deliveries.offers[&offer.delivery_id]
                .end_report
                .as_ref()
                .unwrap()
                .clone();
            deliveries.advance(&submit).await.unwrap();
            deliveries.advance(&submit).await.unwrap();
            assert!(
                !deliveries.offers.is_empty(),
                "{kind} ended before the grace period with {evidence:?} still pending"
            );
            assert_eq!(
                end_report.lock().unwrap().route.as_known(),
                Some(DirectDeliveryRoute::Unspecified)
            );

            late_history.set(evidence == Evidence::History);
            saved_receipt.store(evidence == Evidence::Receipt, Ordering::Relaxed);
            tokio::time::advance(if evidence == Evidence::Missing {
                budget
            } else {
                REPLY_LOST_RETRY
            })
            .await;
            deliveries.advance(&submit).await.unwrap();
            deliveries.advance(&submit).await.unwrap();
            if evidence == Evidence::Receipt {
                assert!(deliveries.offers.contains_key(&offer.delivery_id));
                assert_eq!(
                    end_report.lock().unwrap().route.as_known(),
                    Some(DirectDeliveryRoute::Unspecified),
                    "Receipt forwarding owns the outcome"
                );
                deliveries.withdraw(&offer);
                deliveries.advance(&submit).await.unwrap();
                assert!(deliveries.offers.is_empty());
                assert!(!deliveries.has_work());
                continue;
            }
            assert!(deliveries.offers.is_empty());
            assert!(!deliveries.has_work());
            let report = end_report.lock().unwrap();
            let confirmed = evidence == Evidence::History;
            assert_eq!(
                report.route.as_known(),
                Some(DirectDeliveryRoute::SessionSocket)
            );
            assert_eq!(
                report.outcome.as_known(),
                Some(if confirmed {
                    DirectDeliveryOutcome::HandedOff
                } else {
                    DirectDeliveryOutcome::InputUnknown
                })
            );
            assert_eq!(report.reconciliation_pending, Some(false));
            assert_eq!(
                report.socket_process.as_deref(),
                (confirmed && kind == "report").then_some("123:456:observed-launch")
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_final_read_reports_the_result_once() {
        type Read = fn() -> Result<(), DirectFailure>;
        let cases: [(Read, DirectDeliveryOutcome); 3] = [
            (
                || Err(DirectFailure::CodexEndpointUnavailable),
                DirectDeliveryOutcome::InputUnknown,
            ),
            (
                || Err(DirectFailure::CodexRecheckOnReconnect),
                DirectDeliveryOutcome::InputUnknown,
            ),
            (|| Ok(()), DirectDeliveryOutcome::HandedOff),
        ];
        for (last_read, expected) in cases {
            assert_codex_final_read(last_read, expected).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_report_without_pickup_ends_once_after_the_accepted_turn() {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use buffa::Message as _;
        use std::sync::atomic::{AtomicBool, Ordering};

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        const DELIVERY: &str = "delivery:report:fixture";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY])
            .collect();
        let (worker, server) = connect_fixture_worker_with_capabilities(
            vec![(RPC, "200 OK", "application/proto", Vec::new()); 2],
            &capabilities,
        )
        .await;
        let (heartbeat, ticks) = tokio::sync::watch::channel(false);
        let mut deliveries =
            DirectDeliveries::with_heartbeat(Arc::default(), ticks, Some(worker.clone()));
        let turn_ended = AtomicBool::new(false);
        let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
            let worker = worker.clone();
            let outcome = if retrying {
                assert!(tracking.retransmission && tracking.codex_unconfirmed);
                assert!(
                    offer.message.body.is_empty(),
                    "a recheck must never submit the body"
                );
                if turn_ended.load(Ordering::Relaxed) {
                    DirectFailure::CodexEndpointUnavailable
                } else {
                    DirectFailure::CodexTurnPending
                }
            } else {
                assert_eq!(offer.message.body, "Original Report");
                DirectFailure::CodexTurnPending
            };
            async move {
                report_attempt(
                    &worker,
                    offer,
                    retrying,
                    &tracking,
                    (DirectDeliveryRoute::SessionQueue, Err(outcome)),
                )
                .await
            }
        };
        let mut offer = Delivery {
            delivery_id: DELIVERY.into(),
            short_reference: "1234abcd".into(),
            direct_offer_reference: Some("original-offer".into()),
            ..Default::default()
        };
        let message = offer.message.get_or_insert_default();
        message.message_id = "report:fixture".into();
        message.body = "Original Report".into();
        deliveries.push(offer, &submit);
        deliveries.advance(&submit).await.unwrap();

        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        assert!(
            deliveries.waiting_for_codex[DELIVERY]
                .endpoint_wait_deadline
                .is_none()
        );

        turn_ended.store(true, Ordering::Relaxed);
        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        let waiting = deliveries.waiting_for_codex.get_mut(DELIVERY).unwrap();
        assert!(
            waiting.endpoint_wait_deadline.is_some(),
            "a Report with no history after its accepted turn must get a deadline"
        );
        // Move the cutoff without advancing the real RPC fixture's clock.
        waiting.endpoint_wait_deadline = Some(tokio::time::Instant::now());
        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.offers.is_empty());
        assert!(deliveries.waiting_for_codex.is_empty());
        assert!(!deliveries.has_work());

        let reports = server.await.unwrap();
        assert_eq!(reports.len(), 2);
        for (bytes, pending) in reports.into_iter().zip([true, false]) {
            let report = ReportDirectDeliveryOutcomeRequest::decode_from_slice(&bytes).unwrap();
            assert_eq!(report.delivery_id, DELIVERY);
            assert_eq!(report.reconciliation_pending, Some(pending));
            assert_eq!(
                report.outcome.as_known(),
                Some(DirectDeliveryOutcome::InputUnknown)
            );
            if !pending {
                assert_eq!(
                    report.reason,
                    azami_formation::message::CODEX_ENDPOINT_CONFIRMATION_EXPIRED
                );
            }
        }
    }

    #[cfg(unix)]
    async fn assert_codex_final_read(
        last_read: fn() -> Result<(), DirectFailure>,
        expected: DirectDeliveryOutcome,
    ) {
        use crate::delivery::tests::{
            FIXTURE_DELIVERY_CAPABILITIES, connect_fixture_worker_with_capabilities,
        };
        use buffa::Message as _;

        const RPC: &str = "/azami.v1.DirectDeliveryService/ReportDirectDeliveryOutcome";
        let capabilities: Vec<_> = FIXTURE_DELIVERY_CAPABILITIES
            .iter()
            .copied()
            .chain([azami_client::WORKER_DIRECT_DELIVERY_CAPABILITY])
            .collect();
        let (worker, server) = connect_fixture_worker_with_capabilities(
            vec![(RPC, "200 OK", "application/proto", Vec::new()); 2],
            &capabilities,
        )
        .await;
        let (heartbeat, ticks) = tokio::sync::watch::channel(false);
        let mut deliveries =
            DirectDeliveries::with_heartbeat(Arc::default(), ticks, Some(worker.clone()));
        let submit = |offer: Delivery, retrying: bool, tracking: DirectTracking| {
            if retrying {
                assert!(tracking.retransmission);
                assert!(offer.message.body.is_empty());
            }
            let worker = worker.clone();
            async move {
                let result = if retrying {
                    (DirectDeliveryRoute::SessionQueue, last_read())
                } else {
                    submit_current(
                        std::future::ready(DirectInput::CodexEndpointUnavailable),
                        std::future::pending(),
                    )
                    .await
                };
                report_attempt(&worker, offer, retrying, &tracking, result).await
            }
        };
        let mut offer = Delivery {
            delivery_id: "delivery:message:fixture".into(),
            short_reference: "1234abcd".into(),
            direct_offer_reference: Some("original-offer".into()),
            ..Default::default()
        };
        offer.message.get_or_insert_default().message_id = "message:fixture".into();
        deliveries.push(offer, &submit);
        deliveries.advance(&submit).await.unwrap();
        // Put the next heartbeat at the cutoff without advancing the RPC clock.
        deliveries
            .waiting_for_codex
            .get_mut("delivery:message:fixture")
            .unwrap()
            .endpoint_wait_deadline = Some(tokio::time::Instant::now());
        heartbeat.send_replace(true);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.offers.is_empty());
        deliveries.advance(&submit).await.unwrap();
        assert!(!deliveries.has_work());
        let reports = server.await.unwrap();
        assert_eq!(reports.len(), 2);
        for (bytes, pending) in reports.into_iter().zip([true, false]) {
            let report = ReportDirectDeliveryOutcomeRequest::decode_from_slice(&bytes).unwrap();
            assert_eq!(report.reconciliation_pending, Some(pending));
            if !pending && expected == DirectDeliveryOutcome::InputUnknown {
                assert_eq!(
                    report.reason,
                    azami_formation::message::CODEX_ENDPOINT_CONFIRMATION_EXPIRED
                );
            }
            assert_eq!(
                report.outcome.as_known(),
                Some(if pending {
                    DirectDeliveryOutcome::InputUnknown
                } else {
                    expected
                })
            );
            assert_eq!(
                report.direct_offer_reference.as_deref(),
                Some("original-offer")
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn reconnect_keeps_saved_receipt_and_original_reference_through_codex_outage() {
        use futures_util::FutureExt as _;
        use std::sync::atomic::{AtomicBool, Ordering};

        let (heartbeat, ticks) = tokio::sync::watch::channel(false);
        let mut reconnected = DirectDeliveries::with_heartbeat(Arc::default(), ticks, None);
        let available = AtomicBool::new(false);
        let (sent, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, tracking: DirectTracking| {
            let reconcile = offer.retransmission || tracking.codex_unconfirmed;
            let outcome = if offer.delivery_id == "old" {
                assert!(reconcile, "the old Message must never reach input again");
                assert_eq!(offer.expected_session_id, "original");
                assert_eq!(offer.short_reference, "1234abcd");
                if available.load(Ordering::Relaxed) {
                    // The live window now contains another conversation.
                    AttemptOutcome::RecheckOnReconnect
                } else {
                    AttemptOutcome::AwaitCodexEndpoint
                }
            } else {
                assert!(!reconcile);
                assert_eq!(offer.expected_session_id, "replacement");
                AttemptOutcome::Complete
            };
            sent.send(offer.delivery_id).unwrap();
            std::future::ready(Ok(outcome))
        };
        let old = Delivery {
            delivery_id: "old".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            expected_session_id: "original".into(),
            short_reference: "1234abcd".into(),
            retransmission: true,
            ..Default::default()
        };
        reconnected.push(old.clone(), &submit);
        reconnected.push(
            Delivery {
                delivery_id: "fresh".into(),
                expected_session_id: "replacement".into(),
                short_reference: "4321abcd".into(),
                retransmission: false,
                ..old.clone()
            },
            &submit,
        );
        reconnected.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), "fresh");
        assert!(
            tokio::time::timeout(REPLY_LOST_RETRY / 2, reconnected.advance(&submit))
                .await
                .is_err(),
            "the reconnect grace should hold only the old reoffer"
        );

        reconnected.advance(&submit).await.unwrap();
        reconnected.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), "old");
        assert_eq!(reconnected.waiting_for_codex.len(), 1);
        assert!(reconnected.advance(&submit).now_or_never().is_none());

        available.store(true, Ordering::Relaxed);
        heartbeat.send_replace(true);
        reconnected.advance(&submit).await.unwrap();
        reconnected.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), "old");
        assert!(reconnected.waiting_for_codex.is_empty());
        assert!(attempts.try_recv().is_err());

        // The next subscription sees the original reference again. Its
        // saved Receipt can now reach the Server while input is still held.
        let mut final_connection = DirectDeliveries::default();
        final_connection.push_with_receipt(
            old.clone(),
            &submit,
            Some(ReceiptProbe::new(|| std::future::ready(Some(true)))),
        );
        assert!(
            tokio::time::timeout(REPLY_LOST_RETRY, final_connection.advance(&submit))
                .await
                .is_err()
        );
        final_connection.withdraw(&old);
        final_connection.advance(&submit).await.unwrap();
        assert!(attempts.try_recv().is_err());
        assert!(final_connection.offers.is_empty());
    }

    #[tokio::test]
    async fn a_fresh_offer_can_return_to_a_window_with_an_uncertain_older_offer() {
        let mut deliveries = DirectDeliveries::default();
        let (sent, mut received) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, _: DirectTracking| {
            sent.send(offer.short_reference.clone()).unwrap();
            std::future::ready(Ok(if offer.short_reference == "original" {
                AttemptOutcome::Uncertain
            } else {
                AttemptOutcome::Complete
            }))
        };
        let original = Delivery {
            delivery_id: "report".into(),
            pane_id: "pane-a".into(),
            window_id: Some("a".into()),
            short_reference: "original".into(),
            ..Default::default()
        };
        deliveries.push(original.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(received.try_recv().unwrap(), "original");
        deliveries.push(original.clone(), &submit);
        assert!(
            deliveries.events.is_empty(),
            "the original uncertain offer stays suppressed"
        );

        let replacement = Delivery {
            pane_id: "pane-b".into(),
            window_id: Some("b".into()),
            short_reference: "replacement".into(),
            ..original.clone()
        };
        deliveries.push(replacement, &submit);
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(received.try_recv().unwrap(), "replacement");

        deliveries.push(
            Delivery {
                short_reference: "returned".into(),
                ..original
            },
            &submit,
        );
        assert!(
            !deliveries.events.is_empty(),
            "a fresh offer to A must be attempted"
        );
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(received.try_recv().unwrap(), "returned");
    }

    /// An older Server can offer a moved Message again without withdrawing it first.
    #[tokio::test]
    async fn a_second_offer_for_another_window_stops_input_to_the_first() {
        for queued in [false, true] {
            let mut deliveries = DirectDeliveries::default();
            let release = Arc::new(tokio::sync::Notify::new());
            let (started, mut attempts) = mpsc::unbounded_channel();
            let (entered, mut inputs) = mpsc::unbounded_channel();
            let submit = |offer: Delivery, _, tracking: DirectTracking| {
                let (release, started, entered) =
                    (Arc::clone(&release), started.clone(), entered.clone());
                async move {
                    let window = offer.window_id.unwrap();
                    started.send(()).unwrap();
                    if window == "old" {
                        release.notified().await;
                    }
                    if !*tracking.cancelled.borrow() {
                        entered.send((offer.delivery_id, window)).unwrap();
                    }
                    Ok(AttemptOutcome::Complete)
                }
            };
            let offer = |delivery: &str, window: &str| Delivery {
                delivery_id: delivery.into(),
                pane_id: window.into(),
                window_id: Some(window.into()),
                short_reference: "1234abcd".into(),
                direct_offer_reference: Some(format!("{delivery}-{window}")),
                ..Default::default()
            };
            if queued {
                deliveries.push(offer("earlier", "old"), &submit);
            }
            deliveries.push(offer("moved", "old"), &submit);
            attempts.recv().await.unwrap();
            deliveries.push(offer("moved", "new"), &submit);
            release.notify_one();
            while deliveries.has_work() {
                deliveries.advance(&submit).await.unwrap();
            }
            let mut entered = Vec::new();
            while let Ok(input) = inputs.try_recv() {
                entered.push(input);
            }
            entered.sort();
            let mut expected = vec![("moved".to_owned(), "new".to_owned())];
            if queued {
                expected.insert(0, ("earlier".into(), "old".into()));
            }
            assert_eq!(entered, expected);
            assert!(deliveries.offers.is_empty());
        }
    }

    #[tokio::test]
    async fn withdrawing_an_offer_cancels_active_and_queued_input_for_that_window() {
        let mut deliveries = DirectDeliveries::default();
        let release = Arc::new(tokio::sync::Notify::new());
        let (started, mut attempts) = mpsc::unbounded_channel();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let submit = |offer: Delivery, _, tracking: DirectTracking| {
            let release = Arc::clone(&release);
            let started = started.clone();
            async move {
                assert_eq!(offer.delivery_id, "active");
                started.send(()).unwrap();
                tokio::time::timeout_at(deadline, release.notified())
                    .await
                    .expect("timed out waiting to release the withdrawn offer");
                assert!(*tracking.cancelled.borrow());
                Ok(AttemptOutcome::Complete)
            }
        };
        let active = Delivery {
            delivery_id: "active".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            ..Default::default()
        };
        let queued = Delivery {
            delivery_id: "queued".into(),
            ..active.clone()
        };
        deliveries.push(active.clone(), &submit);
        deliveries.push(queued.clone(), &submit);
        tokio::time::timeout_at(deadline, attempts.recv())
            .await
            .expect("timed out waiting for the active offer before withdrawing it")
            .unwrap();
        deliveries.withdraw(&queued);
        deliveries.withdraw(&active);
        release.notify_one();
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.waiting.is_empty());
        assert!(deliveries.offers.is_empty());
        assert!(attempts.try_recv().is_err());
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn a_stalled_receipt_probe_releases_the_pane_and_retries_the_same_offer() {
        let mut deliveries = DirectDeliveries::default();
        let start = tokio::time::Instant::now();
        let (attempted, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, tracking: DirectTracking| {
            let attempted = attempted.clone();
            async move {
                let (_, result) =
                    submit_current(std::future::ready(DirectInput::Terminal), async {
                        check_saved_receipt(
                            tracking.receipt.as_ref(),
                            Instant::now() + Duration::from_secs(30),
                        )
                        .await
                        .map_err(DirectFailure::Window)?;
                        attempted
                            .send((offer.delivery_id, offer.short_reference))
                            .unwrap();
                        Ok(SubmissionOutcome::ConfirmedHandoff(
                            azami_plugin::HandoffEvidence {
                                socket_process: None,
                                receipt_id: None,
                                observed_at: None,
                            },
                        ))
                    })
                    .await;
                Ok(disposition(&result))
            }
        };
        let original = Delivery {
            delivery_id: "original".into(),
            pane_id: "same-pane".into(),
            window_id: Some("window".into()),
            short_reference: "1234abcd".into(),
            ..Default::default()
        };
        let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let receipt = ReceiptProbe::new({
            let ready = ready.clone();
            move || {
                let ready = ready.load(std::sync::atomic::Ordering::Relaxed);
                async move { if ready { Some(false) } else { pending().await } }
            }
        });
        deliveries.push_with_receipt(original.clone(), &submit, Some(receipt));
        deliveries.push(
            Delivery {
                delivery_id: "following".into(),
                ..original
            },
            &submit,
        );
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.offers.contains_key("original"));
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap().0, "following");
        assert_eq!(start.elapsed(), INPUT_RECEIPT_CHECK_BUDGET);
        assert!(attempts.try_recv().is_err());

        ready.store(true, std::sync::atomic::Ordering::Relaxed);
        deliveries.advance(&submit).await.unwrap();
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(
            attempts.try_recv().unwrap(),
            ("original".into(), "1234abcd".into())
        );
        assert!(deliveries.offers.is_empty());
        assert!(attempts.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_saved_receipt_prevents_reinput_after_reconnect() {
        let mut reconnected = DirectDeliveries::default();
        let (attempted, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, _: DirectTracking| {
            attempted.send(offer.delivery_id).unwrap();
            async { Ok(AttemptOutcome::Complete) }
        };
        let repeated = Delivery {
            delivery_id: "saved".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            short_reference: "1234abcd".into(),
            retransmission: true,
            ..Default::default()
        };
        // The receipt is saved locally. Its replay has not reached the Server.
        reconnected.push_with_receipt(
            repeated.clone(),
            &submit,
            Some(ReceiptProbe::new(|| std::future::ready(Some(true)))),
        );
        reconnected.push(
            Delivery {
                delivery_id: "new".into(),
                pane_id: "pane".into(),
                window_id: Some("window".into()),
                ..Default::default()
            },
            &submit,
        );
        reconnected.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), "new");
        assert!(
            tokio::time::timeout(
                REPLY_LOST_RETRY + SAVED_RECEIPT_READ_BUDGET + Duration::from_secs(1),
                async {
                    reconnected.advance(&submit).await.unwrap();
                    attempts.recv().await
                }
            )
            .await
            .is_err(),
            "provider received another input while the saved receipt remained unconfirmed"
        );
        // The existing Server receipt path withdraws the matching offer.
        assert!(reconnected.offers.contains_key(&repeated.delivery_id));
        reconnected.withdraw(&repeated);
        assert!(attempts.try_recv().is_err());
        assert!(reconnected.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_saved_receipt_leaves_the_existing_reoffer_eligible() {
        let mut reconnected = DirectDeliveries::default();
        let (attempted, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, _, _: DirectTracking| {
            attempted.send(offer.delivery_id).unwrap();
            async { Ok(AttemptOutcome::Complete) }
        };
        reconnected.push_with_receipt(
            Delivery {
                delivery_id: "saved".into(),
                pane_id: "pane".into(),
                window_id: Some("window".into()),
                short_reference: "1234abcd".into(),
                retransmission: true,
                ..Default::default()
            },
            &submit,
            Some(ReceiptProbe::new(|| std::future::ready(Some(false)))),
        );
        reconnected.advance(&submit).await.unwrap();
        reconnected.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), "saved");
        assert!(reconnected.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_reoffer_allows_the_original_hook_to_withdraw_it_before_input() {
        let mut deliveries = DirectDeliveries::default();
        let submit = |_: Delivery, _, _: DirectTracking| async {
            panic!("the original hook withdrew the reoffer during its grace period");
        };
        let offer = Delivery {
            delivery_id: "delivery".into(),
            pane_id: "pane".into(),
            window_id: Some("window".into()),
            retransmission: true,
            ..Default::default()
        };
        deliveries.push(offer.clone(), &submit);
        assert!(
            tokio::time::timeout(REPLY_LOST_RETRY / 2, deliveries.advance(&submit))
                .await
                .is_err()
        );
        deliveries.withdraw(&offer);
        deliveries.advance(&submit).await.unwrap();
        assert!(deliveries.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_window_at_the_same_target_replaces_the_old_retry() {
        let mut deliveries = DirectDeliveries::default();
        let (attempted, mut attempts) = mpsc::unbounded_channel();
        let submit = |offer: Delivery, retrying: bool, _| {
            let attempted = attempted.clone();
            async move {
                assert!(!retrying);
                let window = offer.window_id.unwrap();
                attempted.send(window.clone()).unwrap();
                Ok(if window == "old" {
                    AttemptOutcome::Retry
                } else {
                    AttemptOutcome::Complete
                })
            }
        };
        let mut offer = Delivery {
            delivery_id: "delivery".into(),
            pane_id: "pane".into(),
            window_id: Some("old".into()),
            ..Default::default()
        };
        deliveries.push(offer.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();
        assert_eq!(attempts.try_recv().unwrap(), "old");

        offer.window_id = Some("new".into());
        deliveries.push(offer, &submit);
        while !deliveries.events.is_empty() {
            deliveries.advance(&submit).await.unwrap();
        }
        assert_eq!(attempts.try_recv().unwrap(), "new");
        assert!(attempts.try_recv().is_err());
        assert!(deliveries.offers.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_uncertain_terminal_delivery_ignores_reoffers_in_the_same_window() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let mut deliveries = DirectDeliveries::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let submit = |_: Delivery, retrying: bool, _| {
            let calls = calls.clone();
            async move {
                assert!(!retrying);
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(AttemptOutcome::Uncertain)
            }
        };
        let offer = Delivery {
            delivery_id: "uncertain".into(),
            pane_id: "pane".into(),
            ..Default::default()
        };
        deliveries.push(offer.clone(), &submit);
        deliveries.advance(&submit).await.unwrap();
        let windows = deliveries.windows();
        drop(deliveries);
        let mut reconnected = DirectDeliveries::with_windows(windows);
        reconnected.push(offer, &submit);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(reconnected.events.is_empty());
    }
}

#[cfg(all(test, unix))]
mod reconnect_queue_tests;
