//! Volatile, generation-bound ingress for body-free Claude prompt use.

use std::{
    future::Future,
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use azami_client::{
    ClaimContinuationSeatRequest, ConnectedWorker, ContinuationBinding,
    claim_continuation_seat_request::Action, suspend_aware_now,
};
use azami_plugin::{
    HostFuture, HostUnavailable, SessionId, TargetId, worker::NativeSessionIdentity,
};
use serde::{Deserialize, Serialize};
use tokio::{
    net::UnixStream,
    sync::Semaphore,
    time::{Instant, sleep, timeout_at},
};

use crate::{
    claude::{ClaudeHost, LocalClaudeStart},
    diagnostics::{Priority, emit, inherit_sink},
    hook_receipts::{HOOK_RECEIPT_BUDGET, HookClear, HookUseReport, acknowledge_use},
};

type HintKey = (String, String, String);

/// Independent best-effort work for session observation hints.
#[derive(Default)]
pub struct SessionStartHints(Arc<std::sync::Mutex<std::collections::BTreeSet<HintKey>>>);

impl SessionStartHints {
    /// Run a local startup observation without holding the managed control link.
    pub fn schedule_local(
        &self,
        generation: String,
        provider: Arc<ClaudeHost>,
        observation: LocalClaudeStart,
    ) {
        self.schedule(
            generation,
            format!("{}:{}", observation.pid, observation.start),
            observation.session.clone(),
            move |_, _| async move {
                provider.refresh_local_terminal(observation).await;
            },
        );
    }

    /// Run at most one observation for a generation, target and session at a time.
    pub fn schedule<F: Future<Output = ()> + Send + 'static>(
        &self,
        generation: String,
        target: String,
        session: String,
        refresh: impl FnOnce(String, String) -> F + Send + 'static,
    ) -> bool {
        let key = (generation, target.clone(), session.clone());
        {
            let mut active = self.0.lock().expect("session start hints");
            if active.len() >= 8 || !active.insert(key.clone()) {
                return false;
            }
        }
        let pending = PendingHint {
            active: Arc::clone(&self.0),
            key,
        };
        tokio::spawn(async move {
            let _pending = pending;
            refresh(target, session).await;
        });
        true
    }
}

struct PendingHint {
    active: Arc<std::sync::Mutex<std::collections::BTreeSet<HintKey>>>,
    key: HintKey,
}

impl Drop for PendingHint {
    fn drop(&mut self) {
        self.active
            .lock()
            .expect("session start hints")
            .remove(&self.key);
    }
}

const MAX_PENDING: usize = 8;
const OBSERVATION_WINDOW: Duration = Duration::from_secs(2);
const REVISION_POLL: Duration = Duration::from_millis(50);

/// Trusted local process identities captured while a prompt hook was connected.
pub(crate) struct ClaudeHookCaller {
    pub ancestry: Vec<(u32, NonZeroU64)>,
}

/// Device, inode, creation seconds and nanoseconds for an open transcript.
pub(crate) type ClaudeTranscriptId = [u64; 4];

/// Live foreground identity and process start marker for a verified use hook.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ForegroundClaudePrompt {
    pub identity: NativeSessionIdentity,
    pub anchor_target: TargetId,
    pub anchor_binding: SessionId,
    pub anchor_process: (u32, NonZeroU64),
    pub anchor_transcript: Option<ClaudeTranscriptId>,
    pub transcript: Option<ClaudeTranscriptId>,
    pub process_id: u32,
    pub process_generation: NonZeroU64,
}

pub(crate) trait ContinuationHost: Send + Sync {
    /// Capture the session marker and process ancestry while the hook is connected.
    fn capture_claude_hook_caller<'a>(
        &'a self,
        _session: &'a str,
        _peer_pid: u32,
    ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(None)))
    }

    /// Record which observed session the caller is leaving through Claude's clear hook.
    fn record_claude_clear_end(&self, _session: &str, _caller: &ClaudeHookCaller) {}

    fn observe_session_start<'a>(
        &'a self,
        _target: &'a str,
        _session: &'a str,
    ) -> HostFuture<'a, ()> {
        Box::pin(std::future::ready(()))
    }

    /// Record a positive SessionStart transition without treating it as prompt use.
    fn record_claude_clear<'a>(
        &'a self,
        _session: &'a str,
        _caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<(), HostUnavailable>> {
        Box::pin(std::future::ready(Ok(())))
    }

    /// Verify the captured hook with the foreground runtime and its lineage.
    /// The caller bounds this observation window.
    fn verify_foreground_claude_prompt<'a>(
        &'a self,
        _session: &'a str,
        _caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
        Box::pin(std::future::ready(Ok(None)))
    }
}

pub struct ContinuationIngress {
    order: AtomicI64,
    pending: Arc<Semaphore>,
    hints: SessionStartHints,
}

impl Default for ContinuationIngress {
    fn default() -> Self {
        Self {
            order: AtomicI64::new(0),
            pending: Arc::new(Semaphore::new(MAX_PENDING)),
            hints: SessionStartHints::default(),
        }
    }
}

impl ContinuationIngress {
    /// Take the order and generation at ingress, before observation can wait.
    ///
    /// The acknowledgement confirms only that the kernel caller was captured.
    /// A changed or expired process or connection must send a fresh prompt.
    pub fn receive<
        F: Future<Output = ()> + Send + 'static,
        L: Future<Output = ()> + Send + 'static,
    >(
        &self,
        report: HookUseReport,
        mut peer: UnixStream,
        provider: Arc<ClaudeHost>,
        generation: String,
        observe_local: impl FnOnce(LocalClaudeStart) -> L + Send + 'static,
        submit: impl FnOnce(VerifiedContinuationUse, Instant) -> F + Send + 'static,
    ) {
        if report.observation_only() && report.target().is_none() {
            if let Some(pid) = report.peer_pid(&peer) {
                let deadline = Instant::now() + HOOK_RECEIPT_BUDGET;
                self.hints.schedule(
                    generation,
                    pid.to_string(),
                    report.session_id().to_owned(),
                    move |_, session| async move {
                        let observation =
                            timeout_at(deadline, LocalClaudeStart::capture(session, pid)).await;
                        acknowledge_use(&mut peer).await;
                        drop(peer);
                        if let Ok(Some(observation)) = observation {
                            observe_local(observation).await;
                        }
                    },
                );
            }
            return;
        }
        self.receive_with(report, peer, provider, generation, submit);
    }

    fn receive_with<F: Future<Output = ()> + Send + 'static>(
        &self,
        report: HookUseReport,
        mut peer: UnixStream,
        provider: Arc<impl ContinuationHost + 'static>,
        generation: String,
        submit: impl FnOnce(VerifiedContinuationUse, Instant) -> F + Send + 'static,
    ) {
        if let Some((target, session)) = report.session_start_hint(&peer) {
            self.hints.schedule(
                generation,
                target.to_owned(),
                session.to_owned(),
                move |target, session| async move {
                    provider.observe_session_start(&target, &session).await;
                },
            );
            tokio::spawn(async move { acknowledge_use(&mut peer).await });
            return;
        }
        let Some(pid) = report.peer_pid(&peer) else {
            return;
        };
        let Ok(permit) = Arc::clone(&self.pending).try_acquire_owned() else {
            report_discard(report.prompt_id(), "ingress_full");
            return;
        };
        let Ok(previous) = self
            .order
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |order| {
                order.checked_add(1)
            })
        else {
            return;
        };
        let deadline = Instant::now() + OBSERVATION_WINDOW;
        let Some(expires) = suspend_aware_now().and_then(|now| now.checked_add(OBSERVATION_WINDOW))
        else {
            return;
        };
        let Some(prompt_expires_at_ms) = SystemTime::now()
            .checked_add(OBSERVATION_WINDOW)
            .and_then(|deadline| deadline.duration_since(UNIX_EPOCH).ok())
            .and_then(|deadline| i64::try_from(deadline.as_millis()).ok())
        else {
            return;
        };
        tokio::spawn(inherit_sink(async move {
            let _permit = permit;
            let caller = timeout_at(
                deadline,
                provider.capture_claude_hook_caller(report.session_id(), pid),
            )
            .await;
            if caller.is_err() {
                report_discard(report.prompt_id(), "caller_capture_expired");
            }
            let Ok(Ok(Some(caller))) = caller else {
                return;
            };
            if let Some(clear) = report.clear() {
                match clear {
                    HookClear::Observed => {}
                    HookClear::End => {
                        provider.record_claude_clear_end(report.session_id(), &caller)
                    }
                    HookClear::Start => {
                        if timeout_at(
                            deadline,
                            provider.record_claude_clear(report.session_id(), &caller),
                        )
                        .await
                        .is_err()
                        {
                            report_discard(report.prompt_id(), "clear_observation_expired");
                            return;
                        }
                    }
                }
                acknowledge_use(&mut peer).await;
                return;
            }
            acknowledge_use(&mut peer).await;
            drop(peer);
            let proof = timeout_at(
                deadline,
                provider.verify_foreground_claude_prompt(report.session_id(), &caller),
            )
            .await;
            if proof.is_err() {
                report_discard(report.prompt_id(), "foreground_evidence_expired");
            }
            let Ok(Ok(Some(proof))) = proof else {
                return;
            };
            let Some((source_transcript, target_transcript)) =
                proof.anchor_transcript.zip(proof.transcript)
            else {
                return;
            };
            let evidence = VerifiedContinuationUse {
                generation,
                order: previous + 1,
                prompt: report.prompt_id().into(),
                expires,
                prompt_expires_at_ms,
                source_process: proof.anchor_process,
                source_transcript,
                target_transcript,
                source_pane: proof.anchor_target.0,
                source_binding: proof.anchor_binding.0,
                target_pane: proof.identity.target.0,
                target_binding: proof.identity.binding.0,
                target_session: proof.identity.id,
                target_pid: proof.process_id,
                target_process: proof.process_generation,
            };
            submit(evidence, deadline).await;
        }));
    }
}

/// Describe evidence that could not be used without logging the prompt body.
pub fn report_discard(prompt_id: &str, reason: &'static str) {
    emit(
        Priority::Cause,
        format_args!(
            "{}",
            serde_json::json!({
                "event": "continuation_evidence_discarded",
                "prompt_id": prompt_id,
                "reason": reason,
            })
        ),
    );
}

/// Only verified provider identities are relayed to an authenticated delivery child.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifiedContinuationUse {
    pub generation: String,
    order: i64,
    prompt: String,
    expires: Duration,
    prompt_expires_at_ms: i64,
    source_process: (u32, NonZeroU64),
    source_transcript: ClaudeTranscriptId,
    target_transcript: ClaudeTranscriptId,
    source_pane: String,
    source_binding: String,
    target_pane: String,
    target_binding: String,
    target_session: String,
    target_pid: u32,
    target_process: NonZeroU64,
}

impl VerifiedContinuationUse {
    /// The local prompt ID used to diagnose continuation evidence.
    pub fn prompt_id(&self) -> &str {
        &self.prompt
    }

    /// Wait for the managed relay only while this observation is fresh.
    pub async fn relay_until(self, sender: &tokio::sync::mpsc::Sender<Self>, deadline: Instant) {
        let prompt = self.prompt.clone();
        match timeout_at(deadline, sender.send(self)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => report_discard(&prompt, "relay_closed"),
            Err(_) => report_discard(&prompt, "relay_wait_expired"),
        }
    }

    /// Compare the observed revision and local launch on this generation.
    /// A possibly committed action is reconciled through the read-only operation.
    pub async fn submit(self, worker: &ConnectedWorker, provider: &ClaudeHost) {
        if !worker.supports_continuations() || worker.generation() != self.generation {
            return;
        }
        let Some(remaining) = suspend_aware_now().and_then(|now| self.expires.checked_sub(now))
        else {
            report_discard(&self.prompt, "relay_evidence_expired");
            return;
        };
        let prompt = self.prompt.clone();
        let deadline = Instant::now() + remaining.min(OBSERVATION_WINDOW);
        let proof = ForegroundClaudePrompt {
            identity: NativeSessionIdentity {
                target: TargetId(self.target_pane),
                binding: SessionId(self.target_binding),
                agent_label: "claude-code".into(),
                id: self.target_session,
            },
            anchor_target: TargetId(self.source_pane),
            anchor_binding: SessionId(self.source_binding),
            anchor_process: self.source_process,
            anchor_transcript: Some(self.source_transcript),
            transcript: Some(self.target_transcript),
            process_id: self.target_pid,
            process_generation: self.target_process,
        };
        let prepared = timeout_at(deadline, async {
            if !provider
                .confirm_foreground_claude_prompt(&proof)
                .await
                .unwrap_or(false)
            {
                return None;
            }
            let mut request = ClaimContinuationSeatRequest {
                action: Action::Observe.into(),
                prompt_id: self.prompt,
                use_order: self.order,
                prompt_expires_at_ms: self.prompt_expires_at_ms,
                anchor_launch: crate::host::foreground_launch(proof.anchor_process)?,
                anchor_transcript: transcript_token(self.source_transcript),
                destination_transcript: transcript_token(self.target_transcript),
                foreground_launch: crate::host::foreground_launch((
                    proof.process_id,
                    proof.process_generation,
                ))?,
                anchor: ContinuationBinding {
                    pane_id: proof.anchor_target.0.clone(),
                    session_id: proof.anchor_binding.0.clone(),
                    ..Default::default()
                }
                .into(),
                destination: ContinuationBinding {
                    pane_id: proof.identity.target.0.clone(),
                    session_id: proof.identity.binding.0.clone(),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            };
            loop {
                let observed = worker.claim_continuation_seat(request.clone()).await.ok()?;
                if !observed.destination_revision.is_empty() {
                    if !provider
                        .confirm_foreground_claude_prompt(&proof)
                        .await
                        .unwrap_or(false)
                    {
                        return None;
                    }
                    request.action = Action::Commit.into();
                    request.destination_revision = observed.destination_revision;
                    request.scope_revision = observed.scope_revision;
                    return Some(request);
                }
                sleep(REVISION_POLL).await;
            }
        })
        .await;
        if prepared.is_err() {
            report_discard(&prompt, "seat_observation_expired");
        }
        let Ok(Some(mut request)) = prepared else {
            return;
        };
        if worker
            .claim_continuation_seat(request.clone())
            .await
            .is_err()
        {
            request.action = Action::Lookup.into();
            let _ = worker.claim_continuation_seat(request).await;
        }
    }
}

fn transcript_token(identity: ClaudeTranscriptId) -> String {
    use sha2::{Digest as _, Sha256};

    let mut digest = Sha256::new();
    for part in identity {
        digest.update(part.to_be_bytes());
    }
    hex::encode(digest.finalize())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn session_start_hints_coalesce_only_the_same_generation_target_and_session() {
        let hints = SessionStartHints::default();
        let (started, mut calls) = tokio::sync::mpsc::channel(8);
        let (release, hold) = tokio::sync::watch::channel(false);
        let schedule = |generation: &str, target: &str, session: &str| {
            let started = started.clone();
            let mut hold = hold.clone();
            hints.schedule(
                generation.into(),
                target.into(),
                session.into(),
                |target, session| async move {
                    started.send((target, session)).await.unwrap();
                    hold.wait_for(|released| *released).await.unwrap();
                },
            )
        };
        assert!(schedule("g1", "A", "current"));
        assert!(!schedule("g1", "A", "current"));
        assert!(schedule("g2", "A", "current"));
        assert!(schedule("g1", "B", "current"));
        assert!(schedule("g1", "A", "other"));
        tokio::time::timeout(Duration::from_secs(3), async {
            for _ in 0..4 {
                calls.recv().await.unwrap();
            }
            assert!(calls.try_recv().is_err());
        })
        .await
        .unwrap();
        release.send_replace(true);
    }

    use super::*;
    use tokio::{
        io::AsyncReadExt as _,
        sync::{Notify, mpsc},
    };

    struct Host {
        delayed: Notify,
        observed: Option<mpsc::Sender<(String, String)>>,
    }

    impl ContinuationHost for Host {
        fn observe_session_start<'a>(
            &'a self,
            target: &'a str,
            session: &'a str,
        ) -> HostFuture<'a, ()> {
            Box::pin(async move {
                self.observed
                    .as_ref()
                    .unwrap()
                    .send((target.into(), session.into()))
                    .await
                    .unwrap();
                self.delayed.notified().await;
            })
        }

        fn capture_claude_hook_caller<'a>(
            &'a self,
            _: &'a str,
            peer_pid: u32,
        ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
            Box::pin(async move {
                assert_eq!(peer_pid, std::process::id());
                Ok(Some(ClaudeHookCaller {
                    ancestry: Vec::new(),
                }))
            })
        }

        fn verify_foreground_claude_prompt<'a>(
            &'a self,
            session: &'a str,
            _: &'a ClaudeHookCaller,
        ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
            Box::pin(async move {
                if session.starts_with('1') {
                    self.delayed.notified().await;
                }
                Ok(Some(ForegroundClaudePrompt {
                    identity: NativeSessionIdentity {
                        target: TargetId("target".into()),
                        binding: SessionId(session.into()),
                        agent_label: "claude-code".into(),
                        id: session.into(),
                    },
                    anchor_target: TargetId("source".into()),
                    anchor_binding: SessionId("seated".into()),
                    anchor_process: (std::process::id(), NonZeroU64::MIN),
                    anchor_transcript: Some([1, 2, 3, 4]),
                    transcript: Some([5, 6, 7, 8]),
                    process_id: std::process::id(),
                    process_generation: NonZeroU64::MIN,
                }))
            })
        }
    }

    #[tokio::test]
    async fn pending_session_start_does_not_hold_a_continuation_slot() {
        let (observed, mut observations) = mpsc::channel(1);
        let host = Arc::new(Host {
            delayed: Notify::new(),
            observed: Some(observed),
        });
        let (peer, mut hook) = UnixStream::pair().unwrap();
        let session = "10000000-0000-4000-8000-000000000000";
        let ingress = ContinuationIngress::default();
        ingress.receive_with(
            HookUseReport::from_session_start_hint(session.into(), "target".into()).unwrap(),
            peer,
            host.clone(),
            "generation".into(),
            |_, _| async { panic!("a session start cannot submit continuation use") },
        );
        timeout_at(Instant::now() + Duration::from_secs(3), async {
            let mut ack = [0; 6];
            hook.read_exact(&mut ack).await.unwrap();
            assert_eq!(&ack, b"heard\n");
            assert_eq!(
                observations.recv().await,
                Some(("target".into(), session.into()))
            );
            assert_eq!(ingress.pending.available_permits(), MAX_PENDING);
            let (peer, mut prompt) = UnixStream::pair().unwrap();
            let (submit, submitted) = tokio::sync::oneshot::channel();
            ingress.receive_with(
                HookUseReport::from_prompt(
                    "20000000-0000-4000-8000-000000000000",
                    "20000000-0000-4000-8000-000000000001".into(),
                    "fixture prompt",
                )
                .unwrap(),
                peer,
                host.clone(),
                "generation".into(),
                move |use_event, _| async move {
                    submit.send(use_event).unwrap();
                },
            );
            prompt.read_exact(&mut ack).await.unwrap();
            assert_eq!(&ack, b"heard\n");
            assert_eq!(submitted.await.unwrap().order, 1);
            host.delayed.notify_one();
        })
        .await
        .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn delayed_verification_retains_ingress_order_and_expires() {
        let host = Arc::new(Host {
            delayed: Notify::new(),
            observed: None,
        });
        let queue = ContinuationIngress::default();
        let (sender, mut verified) = mpsc::channel(3);
        for (session, prompt) in [
            (
                "10000000-0000-4000-8000-000000000000",
                "20000000-0000-4000-8000-000000000001",
            ),
            (
                "20000000-0000-4000-8000-000000000000",
                "20000000-0000-4000-8000-000000000002",
            ),
        ] {
            let report =
                HookUseReport::from_prompt(session, prompt.into(), "fixture prompt").unwrap();
            let (peer, mut hook) = UnixStream::pair().unwrap();
            let sender = sender.clone();
            queue.receive_with(
                report,
                peer,
                host.clone(),
                "generation".into(),
                move |use_event, _| async move { sender.send(use_event).await.unwrap() },
            );
            let mut ack = [0; 6];
            hook.read_exact(&mut ack).await.unwrap();
            assert_eq!(&ack, b"heard\n");
        }
        let second = verified.recv().await.unwrap();
        assert_eq!(second.order, 2);
        host.delayed.notify_one();
        let first = verified.recv().await.unwrap();
        assert_eq!(first.order, 1);
        assert_eq!(first.generation, "generation");
        assert!(first.prompt.ends_with("000001"));

        let report = HookUseReport::from_prompt(
            "10000000-0000-4000-8000-000000000000",
            "20000000-0000-4000-8000-000000000003".into(),
            "fixture prompt",
        )
        .unwrap();
        let (peer, mut hook) = UnixStream::pair().unwrap();
        queue.receive_with(
            report,
            peer,
            host.clone(),
            "expired-generation".into(),
            move |use_event, _| async move { sender.send(use_event).await.unwrap() },
        );
        let mut ack = [0; 6];
        hook.read_exact(&mut ack).await.unwrap();
        tokio::time::advance(OBSERVATION_WINDOW + Duration::from_millis(1)).await;
        assert!(
            verified.recv().await.is_none(),
            "expired evidence cannot be forwarded"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn continuation_evidence_waits_for_relay_capacity_until_its_original_deadline() {
        let queue = ContinuationIngress::default();
        let host = Arc::new(Host {
            delayed: Notify::new(),
            observed: None,
        });
        let (sender, mut receiver) = mpsc::channel(1);
        for (suffix, free_capacity) in [("1", true), ("2", false)] {
            let reserved = sender.reserve().await.unwrap();
            let prompt = format!("20000000-0000-4000-8000-00000000000{suffix}");
            let report = HookUseReport::from_prompt(
                "20000000-0000-4000-8000-000000000000",
                prompt.clone(),
                "fixture prompt",
            )
            .unwrap();
            let (peer, mut hook) = UnixStream::pair().unwrap();
            let (diagnostics, mut logged) = mpsc::unbounded_channel::<String>();
            let (waiting, blocked) = tokio::sync::oneshot::channel();
            crate::diagnostics::with_sink(
                move |_, line| {
                    let _ = diagnostics.send(line);
                },
                async {
                    let sender = sender.clone();
                    queue.receive_with(
                        report,
                        peer,
                        host.clone(),
                        "generation".into(),
                        |evidence, deadline| async move {
                            waiting.send(()).unwrap();
                            evidence.relay_until(&sender, deadline).await;
                        },
                    );
                    let mut ack = [0; 6];
                    hook.read_exact(&mut ack).await.unwrap();
                    assert_eq!(&ack, b"heard\n");
                    blocked.await.unwrap();
                    assert!(receiver.try_recv().is_err());
                    assert!(logged.try_recv().is_err());
                    if free_capacity {
                        drop(reserved);
                        let evidence = receiver.recv().await.unwrap();
                        assert_eq!(evidence.prompt_id(), prompt);
                        assert_eq!(evidence.generation, "generation");
                    } else {
                        tokio::time::advance(OBSERVATION_WINDOW + Duration::from_millis(1)).await;
                        let line = logged.recv().await.unwrap();
                        assert!(line.contains("relay_wait_expired"));
                        assert!(line.contains(&prompt));
                        drop(reserved);
                        assert!(receiver.try_recv().is_err());
                    }
                },
            )
            .await;
        }
    }

    #[tokio::test]
    async fn a_saturated_ingress_identifies_the_unacknowledged_prompt() {
        const PROMPT: &str = "20000000-0000-4000-8000-000000000001";
        let queue = ContinuationIngress::default();
        let _permits = queue.pending.try_acquire_many(MAX_PENDING as u32).unwrap();
        let report = HookUseReport::from_prompt(
            "20000000-0000-4000-8000-000000000000",
            PROMPT.into(),
            "fixture prompt",
        )
        .unwrap();
        let (peer, mut hook) = UnixStream::pair().unwrap();
        let (diagnostics, mut logged) = mpsc::unbounded_channel::<String>();
        crate::diagnostics::with_sink(
            move |_, line| {
                let _ = diagnostics.send(line);
            },
            async {
                queue.receive_with(
                    report,
                    peer,
                    Arc::new(Host {
                        delayed: Notify::new(),
                        observed: None,
                    }),
                    "generation".into(),
                    |_, _| async { panic!("no capacity to verify") },
                );
                let mut ack = [0; 6];
                assert_eq!(hook.read(&mut ack).await.unwrap(), 0);
                let line = logged.try_recv().unwrap();
                assert!(line.contains("ingress_full"));
                assert!(line.contains(PROMPT));
            },
        )
        .await;
    }
}
