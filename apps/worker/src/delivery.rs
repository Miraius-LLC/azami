use std::time::{Instant, SystemTime};

use azami_agent_runtime::{AgentDefinition, NativeRoute};
use azami_client::{
    ClientError, ConnectedWorker, Delivery, DeliveryAction, DeliveryDeferralReason,
    DeliveryReceipt, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
    ReportDeliveryDeferralRequest,
};
use azami_message::{HandoffAdapter, HandoffKey, HandoffOutcome};
use azami_plugin::{
    HandoffEvidence, HostFuture, NonSubmissionReason, Submission, SubmissionOutcome,
};

/// Report an offer as pending when the Worker has no eligible native route.
///
/// # Errors
/// Returns a protocol error for an invalid offer and propagates connection
/// errors so the Worker can reconnect.
pub async fn defer_unroutable_offer(
    worker: &ConnectedWorker,
    offer: Delivery,
) -> Result<(), ClientError> {
    match worker
        .report_delivery_deferral(deferral_request(offer)?)
        .await
    {
        Ok(_) => Ok(()),
        Err(error @ ClientError::RunRejected(_)) => {
            eprintln!("Delivery deferral rejected: {error}");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn deferral_request(offer: Delivery) -> Result<ReportDeliveryDeferralRequest, ClientError> {
    if offer.action.as_known() != Some(DeliveryAction::HandOff)
        || offer.expected_session_id.is_empty()
    {
        return Err(ClientError::ProtocolIncompatible);
    }
    Ok(ReportDeliveryDeferralRequest {
        command_id: format!("worker-deferred:{}", offer.delivery_id),
        delivery_id: offer.delivery_id,
        reason: DeliveryDeferralReason::NoEligibleNativeRoute.into(),
        ..Default::default()
    })
}

/// The live session adapter for a route declared in an agent definition.
pub trait NativeDelivery: Send + Sync {
    /// Attempt this route for the expected session. Return unavailable if the
    /// route cannot verify the live target or cannot preserve the guard.
    fn submit<'a>(
        &'a self,
        route: NativeRoute,
        request: Submission<'a>,
    ) -> HostFuture<'a, SubmissionOutcome>;
}

/// The reason to publish a pending Delivery and notify its coordinator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeferralReason {
    DeadlineExpired,
    NoEligibleRoute,
}

/// The next action for the Worker connection to report to the server.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryDisposition {
    Confirmed {
        route: NativeRoute,
        evidence: HandoffEvidence,
    },
    /// Publish a visible deferral and notify the coordinator.
    Deferred(DeferralReason),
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
        delivery_id: &str,
    ) -> Result<Option<String>, ClientError> {
        match self {
            Self::Confirmed { evidence, .. } => worker
                .record_delivery_receipt(pane_receipt(
                    command_id,
                    delivery_id,
                    evidence.observed_at,
                )?)
                .await
                .map(Some),
            Self::Deferred(_) | Self::Reconcile(_) => Ok(None),
        }
    }

    /// Look up proof for an earlier offer without sending input.
    ///
    /// Use the Delivery ID as the handoff key's correlation key, and reuse the
    /// original receipt command ID if it may already have committed.
    /// # Errors
    /// Returns a client error if confirmed evidence cannot be recorded.
    pub async fn reconcile_receipt(
        adapter: &dyn HandoffAdapter,
        worker: &ConnectedWorker,
        command_id: &str,
        key: HandoffKey<'_>,
        deadline: Instant,
    ) -> Result<Option<String>, ClientError> {
        match lookup_receipt(adapter, command_id, key, deadline).await? {
            Some(receipt) => worker.record_delivery_receipt(receipt).await.map(Some),
            None => Ok(None),
        }
    }
}

async fn lookup_receipt(
    adapter: &dyn HandoffAdapter,
    command_id: &str,
    key: HandoffKey<'_>,
    deadline: Instant,
) -> Result<Option<RecordDeliveryReceiptRequest>, ClientError> {
    match adapter.lookup_evidence(key, deadline).await {
        HandoffOutcome::Confirmed(evidence) => {
            pane_receipt(command_id, key.correlation_key, evidence.observed_at).map(Some)
        }
        HandoffOutcome::Uncertain | HandoffOutcome::ProvenNonSubmission(_) => Ok(None),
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

/// Evaluate native routes in declaration order.
///
/// Route adapters enforce the live-session precondition and the absolute deadline.
pub async fn route_delivery(
    agent: &AgentDefinition,
    native: &dyn NativeDelivery,
    request: Submission<'_>,
) -> DeliveryDisposition {
    for &route in &agent.native_routes {
        if request.deadline <= std::time::Instant::now() {
            return DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired);
        }
        let attempt = Submission { ..request };
        let outcome = native.submit(route, attempt).await;
        if let Some(disposition) = classify(route, outcome) {
            return disposition;
        }
    }
    if request.deadline <= std::time::Instant::now() {
        return DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired);
    }
    DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute)
}

fn classify(route: NativeRoute, outcome: SubmissionOutcome) -> Option<DeliveryDisposition> {
    let outcome = match outcome {
        SubmissionOutcome::ConfirmedHandoff(evidence) => HandoffOutcome::Confirmed(evidence),
        SubmissionOutcome::DefinitiveNonSubmission(reason) => {
            HandoffOutcome::ProvenNonSubmission(Some(reason))
        }
        SubmissionOutcome::Unavailable => HandoffOutcome::ProvenNonSubmission(None),
        _ => HandoffOutcome::Uncertain,
    };

    match outcome {
        HandoffOutcome::Confirmed(evidence) => {
            Some(DeliveryDisposition::Confirmed { route, evidence })
        }
        HandoffOutcome::ProvenNonSubmission(Some(NonSubmissionReason::DeadlineExpired)) => Some(
            DeliveryDisposition::Deferred(DeferralReason::DeadlineExpired),
        ),
        HandoffOutcome::ProvenNonSubmission(_) => None,
        HandoffOutcome::Uncertain => Some(DeliveryDisposition::Reconcile(route)),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::Mutex,
        time::{Duration, Instant},
    };

    use azami_plugin::{SessionId, TargetId};

    use super::*;

    #[test]
    fn repeated_unroutable_offers_keep_the_same_deferral_command() {
        let offer = Delivery {
            action: DeliveryAction::HandOff.into(),
            delivery_id: "delivery-1".into(),
            expected_session_id: "session-1".into(),
            ..Default::default()
        };
        let first = deferral_request(offer.clone()).unwrap();
        let repeated = deferral_request(offer).unwrap();

        assert_eq!(first.command_id, "worker-deferred:delivery-1");
        assert_eq!(repeated.command_id, first.command_id);
        assert_eq!(first.delivery_id, "delivery-1");
        assert_eq!(
            first.reason.as_known(),
            Some(DeliveryDeferralReason::NoEligibleNativeRoute)
        );
    }

    #[test]
    fn deferral_rejects_an_offer_without_an_expected_session_or_handoff_action() {
        let mut offer = Delivery {
            action: DeliveryAction::HandOff.into(),
            ..Default::default()
        };
        assert!(matches!(
            deferral_request(offer.clone()),
            Err(ClientError::ProtocolIncompatible)
        ));

        offer.expected_session_id = "session-1".into();
        offer.action = DeliveryAction::Reconcile.into();
        assert!(matches!(
            deferral_request(offer),
            Err(ClientError::ProtocolIncompatible)
        ));
    }

    struct FakeRoute {
        outcomes: Mutex<VecDeque<SubmissionOutcome>>,
        calls: Mutex<Vec<NativeRoute>>,
    }

    impl FakeRoute {
        fn new(outcomes: impl IntoIterator<Item = SubmissionOutcome>) -> Self {
            Self {
                outcomes: Mutex::new(outcomes.into_iter().collect()),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn attempt(&self, route: NativeRoute) -> SubmissionOutcome {
            self.calls.lock().unwrap().push(route);
            self.outcomes
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected attempt")
        }

        fn calls(&self) -> Vec<NativeRoute> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl NativeDelivery for FakeRoute {
        fn submit<'a>(
            &'a self,
            route: NativeRoute,
            _: Submission<'a>,
        ) -> HostFuture<'a, SubmissionOutcome> {
            Box::pin(async move { self.attempt(route) })
        }
    }

    fn agent() -> AgentDefinition {
        AgentDefinition::parse(
            r#"version = 1
id = "fixture"
display_name = "Fixture"
native_routes = ["session-queue", "session-socket"]
"#,
        )
        .unwrap()
    }

    async fn deliver(agent: &AgentDefinition, native: &FakeRoute) -> DeliveryDisposition {
        route_delivery(
            agent,
            native,
            Submission {
                target: &TargetId("pane".into()),
                expected_session: &SessionId("session".into()),
                text: "text",
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .await
    }

    #[tokio::test]
    async fn bundled_agent_definitions_select_their_native_adapters() {
        let definitions = azami_agent_runtime::bundled_definitions().unwrap();
        for (id, route) in [
            ("claude-code", NativeRoute::SessionSocket),
            ("codex", NativeRoute::SessionQueue),
        ] {
            let agent = definitions
                .iter()
                .find(|definition| definition.id.as_str() == id)
                .expect("bundled runtime definition");
            let evidence = HandoffEvidence {
                receipt_id: None,
                observed_at: None,
            };
            let native = FakeRoute::new([SubmissionOutcome::ConfirmedHandoff(evidence.clone())]);

            assert_eq!(
                deliver(agent, &native).await,
                DeliveryDisposition::Confirmed { route, evidence },
            );
            assert_eq!(native.calls(), [route]);
        }
    }

    #[tokio::test]
    async fn exhaustive_native_non_submission_defers_for_the_coordinator() {
        let native = FakeRoute::new([
            SubmissionOutcome::DefinitiveNonSubmission(NonSubmissionReason::RejectedBeforeInput),
            SubmissionOutcome::Unavailable,
        ]);

        assert_eq!(
            deliver(&agent(), &native).await,
            DeliveryDisposition::Deferred(DeferralReason::NoEligibleRoute)
        );
        assert_eq!(
            native.calls(),
            [NativeRoute::SessionQueue, NativeRoute::SessionSocket]
        );
    }

    #[tokio::test]
    async fn reconcile_builds_a_receipt_only_from_existing_proof_without_submitting() {
        use azami_message::{HandoffEvidence as Evidence, HandoffRequest, MessageFuture};

        struct EvidenceLookup(Option<Evidence>);

        impl HandoffAdapter for EvidenceLookup {
            fn submit<'a>(&'a self, _: HandoffRequest<'a>) -> MessageFuture<'a, HandoffOutcome> {
                panic!("receipt reconciliation must not submit input");
            }

            fn lookup_evidence<'a>(
                &'a self,
                key: HandoffKey<'a>,
                _: Instant,
            ) -> MessageFuture<'a, HandoffOutcome> {
                assert_eq!(key.correlation_key, "delivery");
                assert_eq!(key.destination, "destination");
                let result = self
                    .0
                    .clone()
                    .map_or(HandoffOutcome::Uncertain, HandoffOutcome::Confirmed);
                Box::pin(std::future::ready(result))
            }
        }

        let key = HandoffKey {
            correlation_key: "delivery",
            destination: "destination",
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        assert!(
            lookup_receipt(&EvidenceLookup(None), "original-command", key, deadline)
                .await
                .unwrap()
                .is_none()
        );
        let adapter = EvidenceLookup(Some(Evidence {
            source: "pane handoff".into(),
            reference: None,
            observed_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(12)),
        }));
        let request = lookup_receipt(&adapter, "original-command", key, deadline)
            .await
            .unwrap()
            .unwrap();
        let receipt = request.receipt.as_option().unwrap();
        assert_eq!(request.command_id, "original-command");
        assert_eq!(receipt.delivery_id, "delivery");
        assert_eq!(receipt.stage.as_known(), Some(ReceiptStage::Received));
        assert_eq!(receipt.source.as_known(), Some(ReceiptSource::Worker));
        assert_eq!(receipt.source_at.as_option().unwrap().seconds, 12);
    }

    #[tokio::test]
    async fn possible_input_requires_reconciliation_without_fallback() {
        let native = FakeRoute::new([SubmissionOutcome::Uncertain]);

        assert_eq!(
            deliver(&agent(), &native).await,
            DeliveryDisposition::Reconcile(NativeRoute::SessionQueue)
        );
        assert_eq!(native.calls(), [NativeRoute::SessionQueue]);
    }
}

/// Same-user receipt submission for installed agent hooks.
#[cfg(unix)]
pub mod hook_receipts {
    use std::{
        borrow::Cow,
        fs::{self, File, OpenOptions},
        io,
        os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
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
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::{UnixListener, UnixStream},
        time::timeout,
    };

    const MAX_REPORT_BYTES: usize = 8 * 1024;

    /// Resolve the per-user endpoint shared by the Worker and its hooks.
    ///
    /// # Errors
    /// Returns an error if the current user cannot be identified for the fallback.
    pub fn socket_path() -> io::Result<PathBuf> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR");
        socket_path_for(runtime.as_deref().map(Path::new), local_uid)
    }

    fn socket_path_for(
        runtime: Option<&Path>,
        user_id: impl FnOnce() -> io::Result<u32>,
    ) -> io::Result<PathBuf> {
        let directory = runtime
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join("azami-hooks"));
        let directory = match directory {
            Some(directory) => directory,
            // The Unix socket limit applies to the entire path. The OS temp
            // directory's short alias works even when TMPDIR or HOME is long.
            None => PathBuf::from("/tmp").join(format!("azami-{}-hooks", user_id()?)),
        };
        Ok(directory.join("receipt.sock"))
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

    fn local_uid() -> io::Result<u32> {
        let (local, _peer) = UnixStream::pair()?;
        peer_uid(&local)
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

    /// Forward a framed prompt observation to the same user's Worker, silently.
    pub async fn forward(path: &Path, session_id: &str, prompt: &str) {
        let Some(frame) = DeliveryFrame::parse(prompt) else {
            return;
        };
        if session_id.trim().is_empty() {
            return;
        }
        let report = HookReport {
            delivery_id: Cow::Borrowed(frame.delivery_id()),
            session_id: Cow::Borrowed(session_id),
            correlation_token: Cow::Borrowed(frame.correlation_token()),
        };
        let Ok(bytes) = serde_json::to_vec(&report) else {
            return;
        };
        if bytes.len() > MAX_REPORT_BYTES {
            return;
        }
        if let Ok(mut stream) = UnixStream::connect(path).await
            && local_uid()
                .ok()
                .is_some_and(|uid| is_same_user(&stream, uid))
        {
            let _ = stream.write_all(&bytes).await;
            let _ = stream.shutdown().await;
        }
    }

    fn is_same_user(stream: &UnixStream, uid: u32) -> bool {
        peer_uid(stream).is_ok_and(|peer| peer == uid)
    }

    /// An owner-only listener with one Worker process holding the endpoint.
    pub struct Listener {
        socket: UnixListener,
        path: PathBuf,
        uid: u32,
        _lock: File,
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let uid = local_uid()?;
            let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let parent = directory.parent().ok_or(io::ErrorKind::InvalidInput)?;
            fs::create_dir_all(parent)?;
            match fs::DirBuilder::new().mode(0o700).create(directory) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
            let metadata = fs::symlink_metadata(directory)?;
            if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }

            let lock = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(directory.join("receipt.lock"))?;
            lock.try_lock()?;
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
                _lock: lock,
            };
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            Ok(listener)
        }

        /// Receive complete local hook reports and submit their protocol evidence.
        pub async fn serve(
            self,
            read_budget: Duration,
            mut submit: impl AsyncFnMut(RecordDeliveryReceiptRequest),
        ) -> io::Result<()> {
            loop {
                let (stream, _) = self.socket.accept().await?;
                if !is_same_user(&stream, self.uid) {
                    continue;
                }
                if let Ok(Some(request)) = timeout(read_budget, read_report(stream)).await {
                    submit(request).await;
                }
            }
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    async fn read_report(stream: UnixStream) -> Option<RecordDeliveryReceiptRequest> {
        let mut bytes = Vec::new();
        stream
            .take((MAX_REPORT_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .await
            .ok()?;
        if bytes.len() > MAX_REPORT_BYTES {
            return None;
        }
        request_from_report(serde_json::from_slice(&bytes).ok()?)
    }

    fn request_from_report(report: HookReport<'_>) -> Option<RecordDeliveryReceiptRequest> {
        let frame = DeliveryFrame::new(&report.delivery_id, &report.correlation_token)?;
        if report.session_id.trim().is_empty() {
            return None;
        }
        let token_digest = Sha256::digest(frame.correlation_token().as_bytes());
        Some(RecordDeliveryReceiptRequest {
            command_id: format!("hook-turn-started:{}", frame.delivery_id()),
            receipt: DeliveryReceipt {
                delivery_id: frame.delivery_id().to_owned(),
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
            ..Default::default()
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        #[test]
        fn receipt_socket_uses_the_absolute_runtime_directory_or_a_short_user_path() {
            let explicit = socket_path_for(Some(Path::new("/runtime")), || {
                panic!("the configured runtime directory does not need a user ID")
            })
            .unwrap();
            assert_eq!(explicit, Path::new("/runtime/azami-hooks/receipt.sock"));

            for runtime in [None, Some(Path::new("")), Some(Path::new("relative"))] {
                let fallback = socket_path_for(runtime, || Ok(u32::MAX)).unwrap();
                assert_eq!(
                    fallback,
                    Path::new("/tmp/azami-4294967295-hooks/receipt.sock")
                );
                assert!(std::os::unix::net::SocketAddr::from_pathname(fallback).is_ok());
            }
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
        async fn owner_only_listener_forwards_framed_reports() {
            let root = std::env::temp_dir().join(format!(
                "azh-worker-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis()
            ));
            let path = root.join("hooks/receipt.sock");
            let listener = Listener::bind(&path).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
            assert!(Listener::bind(&path).is_err());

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
            fs::remove_file(root.join("hooks/receipt.lock")).unwrap();
            fs::remove_dir(root.join("hooks")).unwrap();
            fs::remove_dir(root).unwrap();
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
