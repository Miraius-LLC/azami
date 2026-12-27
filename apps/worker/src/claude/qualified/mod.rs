//! Claude's native identity, socket and continuation checks.

mod observation;

const VERIFIED_CLAUDE_VERSION: &str = "2.1.348";
const HOOK_OBSERVATION_INTERVAL: Duration = Duration::from_millis(50);

use super::ConversationBinding;
use crate::continuation::{ClaudeHookCaller, ClaudeTranscriptId, ForegroundClaudePrompt};
#[cfg(target_os = "macos")]
use azami_plugin::unix_process::macos_process_generation;
use azami_plugin::unix_process::{
    process_info, process_is_zombie, process_stamp, worker_effective_uid,
};
use azami_plugin::{
    HostFuture, HostUnavailable, ObservationSubscription, SessionId, Submission, SubmissionOutcome,
    TargetId, WorkerHost,
    worker::{
        NativeRouteRejection, NativeSessionIdentity, NativeSocket, ReceiptSessionMatch,
        TerminalHost, TerminalPeer,
    },
};
use std::{
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

struct TerminalClaude {
    terminal: Arc<dyn TerminalHost>,
    binding: ConversationBinding,
}

impl TerminalClaude {
    async fn resolve(&self, target: &TargetId) -> Result<ClaudeObservation, NativeRouteRejection> {
        self.resolve_for_observation(target, None).await
    }

    async fn resolve_for_observation(
        &self,
        target: &TargetId,
        pending: Option<&mut observation::PendingClaudeProbe>,
    ) -> Result<ClaudeObservation, NativeRouteRejection> {
        resolve_claude_at(
            self.terminal.as_ref(),
            self.binding,
            target,
            Path::new("/private/tmp/cc-socks"),
            claude_process_config,
            pending,
        )
        .await
    }
}

/// Worker-owned Claude qualification over a terminal provider.
pub(super) struct QualifiedHost {
    context: Arc<TerminalClaude>,
    provider: Arc<dyn WorkerHost>,
    launches: Arc<observation::ClaudeLaunches>,
}

impl QualifiedHost {
    /// Keep verified Claude history local to this Worker.
    pub fn new<T>(provider: Arc<T>, binding: ConversationBinding) -> Self
    where
        T: TerminalHost + WorkerHost + 'static,
    {
        Self {
            context: Arc::new(TerminalClaude {
                terminal: provider.clone(),
                binding,
            }),
            provider,
            launches: Arc::new(observation::ClaudeLaunches::new(binding)),
        }
    }

    pub(super) fn selection_qualifier(&self) -> Box<dyn azami_plugin::worker::PaneQualifier> {
        Box::new(observation::Qualification::new(
            Arc::clone(&self.context),
            None,
        ))
    }

    pub(super) async fn refresh_session_start(&self, target: &TargetId, session: &str) {
        if !self.launches.observes(target, session)
            && self
                .context
                .terminal
                .wait_for_session(target, "claude-code", session)
                .await
        {
            self.launches.refresh();
        }
    }
}

impl WorkerHost for QualifiedHost {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
        self.context
            .terminal
            .observe_qualified(Some(Box::new(observation::Qualification::new(
                Arc::clone(&self.context),
                Some(Arc::clone(&self.launches)),
            ))))
    }

    fn supports_owned_observations(&self) -> bool {
        self.context.terminal.supports_owned_observations()
    }

    fn member_binding_at<'a>(
        &'a self,
        target: &'a TargetId,
        expected: Option<&'a SessionId>,
    ) -> HostFuture<'a, Result<Option<SessionId>, HostUnavailable>> {
        Box::pin(async move {
            let mut pane = self.context.terminal.pane_at(target).await?;
            if let Some(pane) = &mut pane {
                observation::resolve_claude_pane(&self.context, pane, expected, None).await;
            }
            Ok(pane.and_then(|pane| pane.session.map(|session| session.id)))
        })
    }

    fn native_sessions(
        &self,
    ) -> HostFuture<'_, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async {
            let inventory = self.context.terminal.inventory(None).await?;
            let mut identities = inventory.sessions;
            identities.retain(|identity| identity.agent_label != "claude-code");
            for target in inventory.candidates {
                if target
                    .agent_label
                    .as_deref()
                    .is_some_and(|agent| agent != "claude-code")
                {
                    continue;
                }
                let target = target.target;
                if let Ok(observed) = self.context.resolve(&target).await
                    && !observed.continuity_only
                {
                    identities.push(observed.identity);
                }
            }
            Ok(identities)
        })
    }

    fn native_sessions_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Vec<NativeSessionIdentity>, HostUnavailable>> {
        Box::pin(async move {
            let inventory = self.context.terminal.inventory(Some(target)).await?;
            if inventory
                .sessions
                .iter()
                .any(|identity| identity.agent_label != "claude-code")
            {
                return Ok(inventory.sessions);
            }
            Ok(self
                .context
                .resolve(target)
                .await
                .ok()
                .filter(|observed| !observed.continuity_only)
                .map(|observed| observed.identity)
                .into_iter()
                .collect())
        })
    }

    fn is_foreground_process<'a>(
        &'a self,
        target: &'a TargetId,
        pid: u32,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        self.context.terminal.is_foreground_process(target, pid)
    }
    fn window_id_at<'a>(
        &'a self,
        target: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<String>, HostUnavailable>> {
        self.provider.window_id_at(target)
    }

    fn receipt_session_match<'a>(
        &'a self,
        session_id: &'a str,
        agent: Option<&'a str>,
    ) -> HostFuture<'a, Result<ReceiptSessionMatch, HostUnavailable>> {
        self.provider.receipt_session_match(session_id, agent)
    }

    fn native_session_is_foreground<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        self.provider.native_session_is_foreground(identity)
    }

    fn native_socket_for_window<'a>(
        &'a self,
        identity: &'a NativeSessionIdentity,
        window_id: &'a str,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, NativeRouteRejection>> {
        self.provider.native_socket_for_window(identity, window_id)
    }

    fn native_socket<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<Option<NativeSocket>, HostUnavailable>> {
        Box::pin(async move {
            match self.native_socket_diagnostic(target).await {
                Ok(socket) => Ok(Some(socket)),
                Err(
                    NativeRouteRejection::ObservationUnavailable
                    | NativeRouteRejection::PaneMismatch,
                ) => Err(HostUnavailable),
                Err(_) => Ok(None),
            }
        })
    }

    fn native_socket_diagnostic<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<NativeSocket, NativeRouteRejection>> {
        Box::pin(async move { self.context.resolve(target).await?.socket() })
    }

    fn native_socket_with_identity<'a>(
        &'a self,
        target: &'a azami_plugin::TargetId,
    ) -> HostFuture<'a, Result<(NativeSocket, NativeSessionIdentity), NativeRouteRejection>> {
        Box::pin(async move {
            let observed = self.context.resolve(target).await?;
            let identity = observed.identity.clone();
            Ok((observed.socket()?, identity))
        })
    }

    fn submit_to_window<'a>(
        &'a self,
        submission: Submission<'a>,
        window: &'a str,
    ) -> HostFuture<'a, SubmissionOutcome> {
        self.provider.submit_to_window(submission, window)
    }

    fn supports_first_input(&self) -> bool {
        self.provider.supports_first_input()
    }

    fn submit_first_input<'a>(
        &'a self,
        target: &'a TargetId,
        window_id: &'a str,
        body: &'a str,
        deadline: Instant,
    ) -> HostFuture<'a, SubmissionOutcome> {
        self.provider
            .submit_first_input(target, window_id, body, deadline)
    }

    fn submit<'a>(&'a self, submission: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
        self.context.terminal.submit(submission)
    }
}

impl QualifiedHost {
    pub(super) fn capture_claude_hook_caller<'a>(
        &'a self,
        session: &'a str,
        peer_pid: u32,
    ) -> HostFuture<'a, Result<Option<ClaudeHookCaller>, HostUnavailable>> {
        Box::pin(capture_hook_ancestry(peer_pid, session))
    }

    pub(super) fn record_claude_clear_end(&self, session: &str, caller: &ClaudeHookCaller) {
        self.launches.end_for_clear(session, &caller.ancestry);
    }

    pub(super) fn record_claude_clear<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<(), HostUnavailable>> {
        Box::pin(async move {
            loop {
                let sessions = self.native_sessions().await?;
                let mut matches = sessions.iter().filter(|identity| {
                    identity.agent_label == "claude-code" && identity.id == session
                });
                if let Some(identity) = matches.next() {
                    if matches.next().is_some() {
                        return Ok(());
                    }
                    if let Ok(observed) = self.context.resolve(&identity.target).await {
                        if let Some(prompt) =
                            observed.into_verified_prompt(&caller.ancestry, session)
                        {
                            self.launches.record_clear(observation::ClaudeLaunch {
                                target: prompt.identity.target,
                                binding: prompt.identity.binding,
                                process: (prompt.process_id, prompt.process_generation),
                                transcript: None,
                                terminal_peer: None,
                            });
                            self.launches.refresh();
                        }
                        return Ok(());
                    }
                }
                tokio::time::sleep(HOOK_OBSERVATION_INTERVAL).await;
            }
        })
    }

    pub(super) fn verify_foreground_claude_prompt<'a>(
        &'a self,
        session: &'a str,
        caller: &'a ClaudeHookCaller,
    ) -> HostFuture<'a, Result<Option<ForegroundClaudePrompt>, HostUnavailable>> {
        Box::pin(async move {
            loop {
                let sessions = self.native_sessions().await.unwrap_or_default();
                let mut matches = sessions.iter().filter(|identity| {
                    identity.agent_label == "claude-code" && identity.id == session
                });
                if let Some(identity) = matches.next() {
                    if matches.next().is_some() {
                        return Ok(None);
                    }
                    if let Ok(observed) = self.context.resolve(&identity.target).await
                        && !observed.continuity_only
                    {
                        let Some(mut prompt) =
                            observed.into_verified_prompt(&caller.ancestry, session)
                        else {
                            return Ok(None);
                        };
                        let history = self.launches.history();
                        let clear = self.launches.clear_anchor(&prompt);
                        if let Some((anchor, target)) = resolve_continuation_anchor(
                            self.context.binding,
                            &prompt,
                            &history,
                            clear,
                        )
                        .await?
                            && let Some(source) = anchor.transcript
                        {
                            prompt.anchor_target = anchor.target;
                            prompt.anchor_binding = anchor.binding;
                            prompt.anchor_process = anchor.process;
                            prompt.anchor_transcript = Some(source.id);
                            prompt.transcript = Some(target.id);
                            self.launches.refresh();
                            return Ok(Some(prompt));
                        }
                    }
                }
                // The Worker bounds this call. Retain the original ancestry
                // while the foreground identity and native registration settle.
                tokio::time::sleep(HOOK_OBSERVATION_INTERVAL).await;
            }
        })
    }

    pub(super) fn confirm_foreground_claude_prompt<'a>(
        &'a self,
        prompt: &'a ForegroundClaudePrompt,
    ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
        Box::pin(async move {
            let Ok(observed) = self.context.resolve(&prompt.identity.target).await else {
                return Ok(false);
            };
            self.launches.refresh();
            if observed.identity != prompt.identity
                || observed.generation() != (prompt.process_id, prompt.process_generation)
                || observed.continuity_only
                || observed.version.as_deref() != Some(VERIFIED_CLAUDE_VERSION)
            {
                return Ok(false);
            }
            let process = observed.generation();
            let session = prompt.identity.id.clone();
            let transcript =
                tokio::task::spawn_blocking(move || observed_claude_transcript(process, &session))
                    .await
                    .map_err(|_| HostUnavailable)?;
            Ok(transcript.is_some_and(|transcript| Some(transcript.id) == prompt.transcript))
        })
    }
}

/// A verified foreground conversation and the local generations that identify it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReconnectDestination {
    pub identity: NativeSessionIdentity,
    pub claude: (u32, NonZeroU64),
    pub terminal: TerminalPeer,
}

/// The local records for one older binding on the destination pane.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReconnectSource {
    Ended,
    Alive,
    Unknown,
    DifferentTerminal,
}

/// Caller evidence from the provider. Old evidence is only needed for a write.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ClaudeReconnect {
    pub destination: ReconnectDestination,
    pub sources: Vec<(SessionId, ReconnectSource)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReconnectRejection {
    Unsupported,
    CallerUnverified,
    HistoryIncomplete,
}

impl QualifiedHost {
    pub(crate) fn claude_reconnect(
        &self,
        peer_pid: u32,
        lookup: bool,
    ) -> HostFuture<'_, Result<ClaudeReconnect, ReconnectRejection>> {
        Box::pin(async move {
            let unverified = ReconnectRejection::CallerUnverified;
            let (caller, marker, uid) = tokio::task::spawn_blocking(move || {
                let uid = worker_effective_uid()?;
                let caller = capture_ancestry(peer_pid, uid)?;
                let marker = claude_process_environment(peer_pid, |entries| {
                    let mut markers =
                        entries.filter_map(|entry| entry.strip_prefix(b"CLAUDE_CODE_SESSION_ID="));
                    let first = markers.next().map(<[u8]>::to_vec);
                    markers.next().is_none().then_some(first)
                })??;
                Some((caller, marker, uid))
            })
            .await
            .map_err(|_| unverified)?
            .ok_or(unverified)?;
            let mut destination = None;
            let mut unsupported = false;
            for identity in self.native_sessions().await.map_err(|_| unverified)? {
                if identity.agent_label != "claude-code" {
                    if let Ok((foreground, Some(_))) = self
                        .context
                        .terminal
                        .stamped_foreground(&identity.target, uid)
                        .await
                        && foreground.iter().any(|process| {
                            caller.ancestry.iter().any(|(pid, start)| {
                                *pid == process.pid
                                    && process_stamp(*pid, uid)
                                        .is_some_and(|(current, _)| current == *start)
                            })
                        })
                    {
                        unsupported = true;
                    }
                    continue;
                }
                if let Ok(observed) = self.context.resolve(&identity.target).await
                    && !observed.continuity_only
                    && observed.identity == identity
                    && caller.ancestry.contains(&observed.generation())
                    && marker
                        .as_ref()
                        .is_none_or(|marker| *marker == identity.id.as_bytes())
                    && let Some(terminal_peer) = observed.terminal_peer()
                {
                    let candidate = ReconnectDestination {
                        claude: observed.generation(),
                        terminal: terminal_peer,
                        identity,
                    };
                    if destination.replace(candidate).is_some() {
                        return Err(unverified);
                    }
                }
            }
            let rejected = if unsupported {
                ReconnectRejection::Unsupported
            } else {
                unverified
            };
            let destination = destination.ok_or(rejected)?;
            let sources = if lookup {
                Vec::new()
            } else {
                self.launches.reconnect_sources(&destination)?
            };
            if process_stamp(peer_pid, destination.terminal.uid)
                .map(|(start, _)| (peer_pid, start))
                .as_ref()
                != caller.ancestry.first()
                || !self.confirm_claude_reconnect(&destination).await
            {
                return Err(unverified);
            }
            Ok(ClaudeReconnect {
                destination,
                sources,
            })
        })
    }

    pub(crate) fn confirm_claude_reconnect<'a>(
        &'a self,
        destination: &'a ReconnectDestination,
    ) -> HostFuture<'a, bool> {
        Box::pin(async move {
            self.context
                .resolve(&destination.identity.target)
                .await
                .is_ok_and(|observed| observed.matches_reconnect(destination))
        })
    }
}

fn claude_identity(
    binding: ConversationBinding,
    target: &TargetId,
    session: String,
) -> NativeSessionIdentity {
    NativeSessionIdentity {
        target: target.clone(),
        binding: (binding.encode)(&session),
        agent_label: "claude-code".into(),
        id: session,
    }
}

#[cfg(target_os = "linux")]
fn claude_socket(process_id: u32) -> Option<PathBuf> {
    use std::{collections::BTreeSet, fs, os::unix::fs::FileTypeExt};

    let descriptors = fs::read_dir(format!("/proc/{process_id}/fd")).ok()?;
    let inodes: BTreeSet<_> = descriptors
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .filter_map(|link| {
            let inode = link.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?;
            inode.parse::<u64>().ok()
        })
        .collect();
    let sockets = fs::read_to_string("/proc/net/unix").ok()?;
    let candidates: BTreeSet<_> = sockets
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let inode = fields.nth(6)?.parse().ok()?;
            let path = Path::new(fields.next()?);
            if fields.next().is_some() || !inodes.contains(&inode) || !path.is_absolute() {
                return None;
            }
            let directory = path.parent()?.file_name()?.to_str()?;
            let name = path.file_stem()?.to_str()?;
            let numeric =
                |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
            if !(directory == "cc-socks"
                || directory.strip_prefix("cc-socks-").is_some_and(numeric))
                || path.extension()?.to_str()? != "sock"
                || name.parse::<u32>().ok()? != process_id
                || !fs::symlink_metadata(path).ok()?.file_type().is_socket()
            {
                return None;
            }
            Some(path.to_path_buf())
        })
        .collect();
    if candidates.len() != 1 {
        return None;
    }
    candidates.into_iter().next()
}

fn claude_process_config(pid: u32) -> Option<PathBuf> {
    claude_process_environment(pid, |entries| claude_config_from_environment(entries))?
}

#[cfg(target_os = "linux")]
fn claude_process_environment<T>(
    pid: u32,
    read: impl FnOnce(&mut dyn Iterator<Item = &[u8]>) -> T,
) -> Option<T> {
    use std::io::Read as _;

    const MAX_ENV_BYTES: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(format!("/proc/{pid}/environ"))
        .ok()?
        .take(MAX_ENV_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_ENV_BYTES || bytes.last() != Some(&0) {
        return None;
    }
    Some(read(&mut bytes[..bytes.len() - 1].split(|byte| *byte == 0)))
}

#[cfg(target_os = "macos")]
fn claude_process_environment<T>(
    pid: u32,
    read: impl FnOnce(&mut dyn Iterator<Item = &[u8]>) -> T,
) -> Option<T> {
    use std::os::unix::ffi::OsStrExt as _;

    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
    );
    let process = system.process(pid)?;
    Some(read(
        &mut process.environ().iter().map(|entry| entry.as_bytes()),
    ))
}

fn claude_hook_session_marker<'a>(
    entries: impl IntoIterator<Item = &'a [u8]>,
    session: &str,
) -> bool {
    let mut markers = entries
        .into_iter()
        .filter_map(|entry| entry.strip_prefix(b"CLAUDE_CODE_SESSION_ID="));
    markers.next() == Some(session.as_bytes()) && markers.next().is_none()
}

async fn capture_hook_ancestry(
    peer_pid: u32,
    session: &str,
) -> Result<Option<ClaudeHookCaller>, HostUnavailable> {
    let session = session.to_owned();
    tokio::task::spawn_blocking(move || {
        let uid = worker_effective_uid()?;
        let (start, _) = process_stamp(peer_pid, uid)?;
        if claude_process_environment(peer_pid, |entries| {
            claude_hook_session_marker(entries, &session)
        }) != Some(true)
        {
            return None;
        }
        let caller = capture_ancestry(peer_pid, uid)?;
        (caller.ancestry.first() == Some(&(peer_pid, start))).then_some(caller)
    })
    .await
    .map_err(|_| HostUnavailable)
}

fn capture_ancestry(peer_pid: u32, uid: u32) -> Option<ClaudeHookCaller> {
    let (start, _) = process_stamp(peer_pid, uid)?;
    let mut pid = peer_pid;
    let mut ancestry = Vec::new();
    for _ in 0..8 {
        if pid <= 1 {
            break;
        }
        let Some((generation, parent)) = process_stamp(pid, uid) else {
            break;
        };
        ancestry.push((pid, generation));
        pid = parent;
    }
    (ancestry.first() == Some(&(peer_pid, start))
        && process_stamp(peer_pid, uid).map(|(generation, _)| generation) == Some(start))
    .then_some(ClaudeHookCaller { ancestry })
}

async fn resolve_continuation_anchor(
    binding: ConversationBinding,
    prompt: &ForegroundClaudePrompt,
    history: &[observation::ClaudeLaunch],
    clear: Option<observation::ClaudeLaunch>,
) -> Result<Option<(observation::ClaudeLaunch, ClaudeTranscript)>, HostUnavailable> {
    let prompt = prompt.clone();
    let history = history.to_vec();
    tokio::task::spawn_blocking(move || {
        let process = (prompt.process_id, prompt.process_generation);
        let config = claude_process_config(process.0)?;
        let path = claude_transcript(&config, &prompt.identity.id)?;
        let (target, mut destination) = ClaudeTranscript::open(path)?;
        let anchor = if let Some(clear) = clear {
            clear.transcript.as_ref()?.open_matching()?;
            clear
        } else {
            continuation_anchor(
                binding,
                &prompt,
                &history,
                &config,
                &target,
                &mut destination,
            )?
        };
        let uid = worker_effective_uid()?;
        (process_stamp(process.0, uid)?.0 == process.1).then_some((anchor, target))
    })
    .await
    .map_err(|_| HostUnavailable)
}

fn continuation_anchor(
    binding: ConversationBinding,
    prompt: &ForegroundClaudePrompt,
    history: &[observation::ClaudeLaunch],
    config: &Path,
    target: &ClaudeTranscript,
    destination: &mut std::fs::File,
) -> Option<observation::ClaudeLaunch> {
    use observation::ClaudeLaunch;

    let process = (prompt.process_id, prompt.process_generation);
    let uid = worker_effective_uid()?;
    let (start, _) = process_stamp(process.0, uid)?;
    if start != process.1 {
        return None;
    }
    let arguments = process_arguments(process.0)?;
    let mut launch_source = None;
    let mut fork = false;
    let mut arguments = arguments.iter().skip(1);
    while let Some(arg) = arguments.next() {
        if arg == "--fork-session" {
            fork = true;
        } else if arg == "--resume" || arg == "-r" {
            if launch_source.is_some() {
                return None;
            }
            launch_source = Some(arguments.next()?.to_str()?);
        } else if let Some(source) = arg.to_str()?.strip_prefix("--resume=")
            && launch_source.replace(source).is_some()
        {
            return None;
        }
    }
    let source = launch_source.filter(|source| {
        fork || *source == prompt.identity.id
            || Path::new(source).file_stem().and_then(|stem| stem.to_str())
                == Some(prompt.identity.id.as_str())
    });
    if fork && source.is_none() {
        return None;
    }
    let source = source.unwrap_or(prompt.identity.id.as_str());
    let source_path = Path::new(source);
    let source_id = if source_path.extension().is_some_and(|ext| ext == "jsonl") {
        source_path.file_stem()?.to_str()?
    } else {
        source
    };
    let mut sources = history
        .iter()
        .rev()
        .filter(|known| known.process != process && binding.matches(&known.binding, source_id));
    if let Some(anchor) = sources.next() {
        if sources.any(|other| other.target != anchor.target) {
            return None;
        }
        let captured = anchor.transcript.as_ref()?;
        if source_path.extension().is_some_and(|ext| ext == "jsonl")
            && source_path.canonicalize().ok()? != captured.path
        {
            return None;
        }
        if fork {
            if source_id == prompt.identity.id
                || claude_transcript(config, source_id)? != captured.path
            {
                return None;
            }
            let source = captured.open_matching()?;
            if !shares_transcript_ancestry(source, destination) {
                return None;
            }
        } else if source_id != prompt.identity.id || captured != target {
            return None;
        }
        if !fork
            && history.iter().any(|known| {
                known.process != process
                    && binding.matches(&known.binding, source_id)
                    && process_stamp(known.process.0, uid)
                        .is_some_and(|(generation, _)| generation == known.process.1)
            })
        {
            return None;
        }
        return (process_stamp(process.0, uid)?.0 == process.1).then(|| anchor.clone());
    }
    // This launch names a conversation, but it has no corroborated seat
    // candidate in this Worker. Its own verified binding can still be used.
    if fork && source_id != prompt.identity.id {
        return None;
    }
    Some(ClaudeLaunch {
        target: prompt.identity.target.clone(),
        binding: prompt.identity.binding.clone(),
        process,
        transcript: Some(target.clone()),
        terminal_peer: None,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ClaudeTranscript {
    path: PathBuf,
    id: ClaudeTranscriptId,
}

impl ClaudeTranscript {
    fn open(path: PathBuf) -> Option<(Self, std::fs::File)> {
        use rustix::fs::{Mode, OFlags, open};
        use std::os::unix::fs::MetadataExt as _;

        let file = std::fs::File::from(
            open(
                &path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .ok()?,
        );
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() {
            return None;
        }
        let created = metadata
            .created()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        let id = [
            metadata.dev(),
            metadata.ino(),
            created.as_secs(),
            u64::from(created.subsec_nanos()),
        ];
        Some((Self { path, id }, file))
    }

    pub(crate) fn open_matching(&self) -> Option<std::fs::File> {
        let (opened, file) = Self::open(self.path.clone())?;
        (opened.id == self.id).then_some(file)
    }
}

pub(crate) fn observed_claude_transcript(
    (pid, generation): (u32, std::num::NonZeroU64),
    session: &str,
) -> Option<ClaudeTranscript> {
    let uid = worker_effective_uid()?;
    if process_stamp(pid, uid)?.0 != generation {
        return None;
    }
    let config = claude_process_config(pid)?;
    let (transcript, _) = ClaudeTranscript::open(claude_transcript(&config, session)?)?;
    (process_stamp(pid, uid)?.0 == generation).then_some(transcript)
}

#[cfg(target_os = "linux")]
fn process_arguments(pid: u32) -> Option<Vec<std::ffi::OsString>> {
    use std::io::Read as _;
    use std::os::unix::ffi::OsStringExt as _;

    let mut bytes = Vec::new();
    let bound = 1024 * 1024;
    std::fs::File::open(format!("/proc/{pid}/cmdline"))
        .ok()?
        .take(bound + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > bound || bytes.pop() != Some(0) {
        return None;
    }
    Some(
        bytes
            .split(|byte| *byte == 0)
            .map(|arg| std::ffi::OsString::from_vec(arg.to_vec()))
            .collect(),
    )
}

#[cfg(target_os = "macos")]
fn process_arguments(pid: u32) -> Option<Vec<std::ffi::OsString>> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    let mut system = System::new().ok()?;
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    Some(system.process(pid)?.cmd().to_vec())
}

fn claude_transcript(config: &Path, session: &str) -> Option<PathBuf> {
    if session.len() != 36
        || !session
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return None;
    }
    let name = format!("{session}.jsonl");
    let mut transcript = None;
    for directory in std::fs::read_dir(config.join("projects")).ok()?.take(512) {
        let directory = directory.ok()?;
        if directory.file_type().ok()?.is_dir() {
            let candidate = directory.path().join(&name);
            if std::fs::symlink_metadata(&candidate).is_ok_and(|metadata| metadata.is_file())
                && transcript.replace(candidate.canonicalize().ok()?).is_some()
            {
                return None;
            }
        }
    }
    transcript
}

fn shares_transcript_ancestry(source: std::fs::File, destination: &mut std::fs::File) -> bool {
    use std::collections::HashSet;

    let mut ancestors = HashSet::new();
    if transcript_records(source, |record| {
        if let Some(id) = record.uuid {
            ancestors.insert(id);
        }
        false
    })
    .is_some()
        && !ancestors.is_empty()
    {
        return transcript_records(destination, |record| {
            record.parent_uuid.is_some_and(|id| ancestors.contains(&id))
                && record.uuid.is_some_and(|id| ancestors.contains(&id))
        })
        .unwrap_or(false);
    }
    false
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptRecord {
    uuid: Option<String>,
    parent_uuid: Option<String>,
}

fn transcript_records(
    file: impl std::io::Read,
    mut found: impl FnMut(TranscriptRecord) -> bool,
) -> Option<bool> {
    use std::io::{BufRead as _, BufReader};

    for line in BufReader::new(file.take(2 * 1024 * 1024)).split(b'\n') {
        if let Ok(record) = serde_json::from_slice::<TranscriptRecord>(&line.ok()?)
            && found(record)
        {
            return Some(true);
        }
    }
    Some(false)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LaunchState {
    Alive,
    Ended,
    Unknown,
}

pub(crate) fn launch_state((pid, start): (u32, std::num::NonZeroU64), uid: u32) -> LaunchState {
    if let Some(process) = process_info(pid).filter(|process| process.uid == uid) {
        return if process.generation == start && !process.exited {
            LaunchState::Alive
        } else {
            LaunchState::Ended
        };
    }
    let Some(signal_pid) = rustix::process::Pid::from_raw(i32::try_from(pid).ok().unwrap_or(0))
    else {
        return LaunchState::Unknown;
    };
    match rustix::process::test_kill_process(signal_pid) {
        Err(rustix::io::Errno::SRCH) => LaunchState::Ended,
        Ok(()) if process_is_zombie(pid, uid) => LaunchState::Ended,
        _ => LaunchState::Unknown,
    }
}

fn claude_config_from_environment<'a>(
    entries: impl IntoIterator<Item = &'a [u8]>,
) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    let mut config = None;
    let mut home = None;
    for entry in entries {
        let (slot, value) = if let Some(value) = entry.strip_prefix(b"CLAUDE_CONFIG_DIR=") {
            (&mut config, value)
        } else if let Some(value) = entry.strip_prefix(b"HOME=") {
            (&mut home, value)
        } else {
            continue;
        };
        if slot.replace(Path::new(OsStr::from_bytes(value))).is_some() {
            return None;
        }
    }
    if let Some(config) = config.filter(|path| !path.as_os_str().is_empty()) {
        return config.is_absolute().then(|| config.to_path_buf());
    }
    home.filter(|path| path.is_absolute())
        .map(|path| path.join(".claude"))
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeRegistration {
    pid: u32,
    session_id: String,
    messaging_socket_path: Option<PathBuf>,
    version: Option<String>,
}

fn read_claude_registration(
    config: &Path,
    pid: u32,
    uid: u32,
) -> Result<(ClaudeRegistration, std::time::SystemTime), NativeRouteRejection> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::fs::File;
    use std::io::Read as _;
    use std::os::unix::fs::MetadataExt as _;

    const MAX_RECORD_BYTES: u64 = 16 * 1024;
    let unavailable = NativeRouteRejection::ObservationUnavailable;
    let sessions = File::from(
        open(
            config.join("sessions"),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .map_err(|_| unavailable)?,
    );
    let directory = sessions.metadata().map_err(|_| unavailable)?;
    let record = File::from(
        openat(
            &sessions,
            format!("{pid}.json"),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| unavailable)?,
    );
    let metadata = record.metadata().map_err(|_| unavailable)?;
    let private_directory = directory.uid() == uid && directory.mode() & 0o077 == 0;
    if !metadata.is_file()
        || metadata.uid() != uid
        || (metadata.mode() & 0o022 != 0 && !private_directory)
    {
        return Err(unavailable);
    }
    let mut bytes = Vec::new();
    record
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(unavailable);
    }
    let registration: ClaudeRegistration =
        serde_json::from_slice(&bytes).map_err(|_| unavailable)?;
    if registration.pid != pid || registration.session_id.is_empty() {
        return Err(unavailable);
    }
    Ok((registration, metadata.modified().map_err(|_| unavailable)?))
}

fn verify_registered_socket(
    registration: &ClaudeRegistration,
    modified: std::time::SystemTime,
    socket: &Path,
    uid: u32,
) -> Result<(u64, u64), NativeRouteRejection> {
    use std::{
        fs,
        os::unix::fs::{FileTypeExt as _, MetadataExt as _},
    };

    let unavailable = NativeRouteRejection::ObservationUnavailable;
    let registered = registration
        .messaging_socket_path
        .as_ref()
        .ok_or(unavailable)?;
    let metadata = fs::symlink_metadata(socket).map_err(|_| unavailable)?;
    if !registered.is_absolute()
        || !metadata.file_type().is_socket()
        || metadata.uid() != uid
        || modified < metadata.modified().map_err(|_| unavailable)?
        || fs::canonicalize(registered).map_err(|_| unavailable)?
            != fs::canonicalize(socket).map_err(|_| unavailable)?
    {
        return Err(unavailable);
    }
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
fn verify_claude_registry(
    config: &Path,
    pid: u32,
    socket: &Path,
    expected_session: &str,
) -> Result<(), NativeRouteRejection> {
    use std::os::unix::fs::MetadataExt as _;
    let uid = std::fs::symlink_metadata(socket)
        .map_err(|_| NativeRouteRejection::ObservationUnavailable)?
        .uid();
    let (registration, modified) = read_claude_registration(config, pid, uid)?;
    verify_registered_socket(&registration, modified, socket, uid)?;
    if registration.session_id != expected_session {
        return Err(NativeRouteRejection::AgentSessionMismatch);
    }
    Ok(())
}

#[derive(PartialEq)]
struct ClaudeForeground {
    terminal_peer: Option<TerminalPeer>,
    pid: u32,
    generation: std::num::NonZeroU64,
    path: Option<PathBuf>,
}

impl ClaudeForeground {
    fn confirm(mut self, mut latest: Self) -> Result<Self, NativeRouteRejection> {
        if latest.terminal_peer != self.terminal_peer {
            // Delivery can still use the verified Claude socket. Reconnect
            // has no terminal generation when the foreground reads disagree.
            self.terminal_peer = None;
            latest.terminal_peer = None;
        }
        if self == latest {
            Ok(self)
        } else {
            Err(NativeRouteRejection::ForegroundChanged)
        }
    }
}

pub(crate) struct ClaudeObservation {
    pub(crate) identity: NativeSessionIdentity,
    foreground: ClaudeForeground,
    pub(crate) continuity_only: bool,
    version: Option<String>,
}

impl ClaudeObservation {
    pub(crate) fn generation(&self) -> (u32, std::num::NonZeroU64) {
        (self.foreground.pid, self.foreground.generation)
    }

    pub(crate) fn terminal_peer(&self) -> Option<TerminalPeer> {
        self.foreground.terminal_peer
    }

    fn matches_reconnect(&self, destination: &ReconnectDestination) -> bool {
        !self.continuity_only
            && self.generation() == destination.claude
            && self.identity == destination.identity
            && self.terminal_peer() == Some(destination.terminal)
    }

    fn into_verified_prompt(
        self,
        ancestry: &[(u32, std::num::NonZeroU64)],
        session: &str,
    ) -> Option<ForegroundClaudePrompt> {
        (!self.continuity_only
            && self.identity.id == session
            && ancestry.contains(&self.generation())
            && self.version.as_deref() == Some(VERIFIED_CLAUDE_VERSION))
        .then_some(ForegroundClaudePrompt {
            anchor_target: self.identity.target.clone(),
            anchor_binding: self.identity.binding.clone(),
            anchor_process: self.generation(),
            anchor_transcript: None,
            transcript: None,
            identity: self.identity,
            process_id: self.foreground.pid,
            process_generation: self.foreground.generation,
        })
    }

    fn socket(self) -> Result<NativeSocket, NativeRouteRejection> {
        if self.continuity_only {
            return Err(NativeRouteRejection::SocketMissing);
        }
        Ok(NativeSocket {
            path: self
                .foreground
                .path
                .ok_or(NativeRouteRejection::SocketMissing)?,
            process_id: self.foreground.pid,
            process_generation: self.foreground.generation,
            #[cfg(target_os = "macos")]
            identity: self.identity,
        })
    }
}

async fn resolve_claude_at(
    terminal: &dyn TerminalHost,
    binding: ConversationBinding,
    target: &azami_plugin::TargetId,
    root: &Path,
    process_config: impl FnOnce(u32) -> Option<PathBuf> + Send + 'static,
    pending: Option<&mut observation::PendingClaudeProbe>,
) -> Result<ClaudeObservation, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    use tokio::net::UnixStream;

    #[cfg(target_os = "macos")]
    let uid = worker_effective_uid().ok_or(Rejection::WorkerIdentityUnavailable)?;
    #[cfg(target_os = "linux")]
    let uid = UnixStream::pair()
        .and_then(|(stream, _)| stream.peer_cred())
        .map_err(|_| Rejection::WorkerIdentityUnavailable)?
        .uid();

    let mut standalone = observation::PendingClaudeProbe::default();
    let pending = pending.unwrap_or(&mut standalone);
    let foreground = move || claude_foreground(terminal, target, root, uid);
    let observed = recheck_foreground(&mut pending.recheck_deadline, foreground).await?;
    let pid = observed.pid;
    let (config, registration, modified) = tokio::task::spawn_blocking(move || {
        let config = process_config(pid).ok_or(Rejection::ObservationUnavailable)?;
        let (registration, modified) = read_claude_registration(&config, pid, uid)?;
        Ok::<_, Rejection>((config, registration, modified))
    })
    .await
    .map_err(|_| Rejection::ObservationUnavailable)??;
    let path = observed.path.clone().or_else(|| {
        registration
            .messaging_socket_path
            .clone()
            .filter(|path| std::fs::symlink_metadata(path).is_ok())
    });
    let identity = claude_identity(binding, target, registration.session_id.clone());
    pending.record(
        identity.binding.clone(),
        (observed.pid, observed.generation),
        observed.terminal_peer,
    );
    let mut socket_file = None;
    let peer = if let Some(path) = &path {
        socket_file = Some(verify_registered_socket(
            &registration,
            modified,
            path,
            uid,
        )?);
        match UnixStream::connect(path).await {
            Ok(stream) => {
                verify_claude_peer(&stream, pid, uid)?;
                Some(stream)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) =>
            {
                None
            }
            Err(_) => return Err(Rejection::SocketConnectFailed),
        }
    } else {
        None
    };
    let mut observed =
        observed.confirm(recheck_foreground(&mut pending.recheck_deadline, foreground).await?)?;
    observed.path.clone_from(&path);
    let confirmed = tokio::task::spawn_blocking(move || {
        let (confirmed, modified) = read_claude_registration(&config, pid, uid)?;
        if confirmed != registration {
            return Err(Rejection::ForegroundChanged);
        }
        if let Some(path) = path.as_deref()
            && Some(verify_registered_socket(&confirmed, modified, path, uid)?) != socket_file
        {
            return Err(Rejection::SocketChanged);
        }
        Ok(confirmed)
    })
    .await
    .map_err(|_| Rejection::ObservationUnavailable)??;
    if let Some(stream) = &peer {
        verify_claude_peer(stream, pid, uid)?;
    }
    Ok(ClaudeObservation {
        identity,
        foreground: observed,
        continuity_only: peer.is_none(),
        version: confirmed.version,
    })
}

async fn recheck_foreground<F: Future<Output = Result<ClaudeForeground, NativeRouteRejection>>>(
    budget: &mut Option<tokio::time::Instant>,
    read: impl Fn() -> F,
) -> Result<ClaudeForeground, NativeRouteRejection> {
    use tokio::time::{Instant, sleep_until, timeout_at};

    let mut result = read().await;
    while matches!(result, Err(NativeRouteRejection::ForegroundMultiple)) {
        let now = Instant::now();
        let deadline = *budget.get_or_insert(now + Duration::from_millis(25));
        let retry = now + Duration::from_millis(4);
        if retry >= deadline {
            break;
        }
        result = timeout_at(deadline, async {
            sleep_until(retry).await;
            read().await
        })
        .await
        .unwrap_or(result);
    }
    result
}

fn verify_claude_peer(
    stream: &tokio::net::UnixStream,
    pid: u32,
    uid: u32,
) -> Result<(), NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    let unavailable = Rejection::PeerIdentityUnavailable;
    #[cfg(target_os = "macos")]
    let (peer_uid, peer_pid) = {
        use nix::sys::socket::{getsockopt, sockopt::LocalPeerPid};
        let (uid, _) = nix::unistd::getpeereid(stream).map_err(|_| unavailable)?;
        (
            uid.as_raw(),
            getsockopt(stream, LocalPeerPid).map_err(|_| unavailable)?,
        )
    };
    #[cfg(target_os = "linux")]
    let (peer_uid, peer_pid) = {
        let peer = stream.peer_cred().map_err(|_| unavailable)?;
        (peer.uid(), peer.pid().ok_or(unavailable)?)
    };
    if peer_uid != uid {
        return Err(Rejection::PeerUidMismatch);
    }
    if u32::try_from(peer_pid).ok() != Some(pid) {
        return Err(Rejection::PeerPidMismatch);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[cfg(test)]
fn parent_process(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(") ")?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

#[cfg(test)]
fn claude_hook_matches(peer: u32, id: &str) -> Option<bool> {
    claude_hook_registration(peer).map(|registration| registration.session_id == id)
}

#[cfg(test)]
fn claude_hook_registration(mut peer: u32) -> Option<ClaudeRegistration> {
    let uid = worker_effective_uid()?;
    for _ in 0..8 {
        if peer <= 1 {
            break;
        }
        if let Some(config) = claude_process_config(peer)
            && let Ok((registration, _)) = read_claude_registration(&config, peer, uid)
        {
            return Some(registration);
        }
        peer = parent_process(peer)?;
    }
    None
}

#[cfg(target_os = "macos")]
#[cfg(test)]
fn parent_process(pid: u32) -> Option<u32> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};
    Some(proc_pidinfo::<ProcBSDInfo>(Pid(pid)).ok()??.pbi_ppid.0)
}

#[cfg(target_os = "linux")]
async fn claude_foreground(
    terminal: &dyn TerminalHost,
    target: &azami_plugin::TargetId,
    _root: &Path,
    uid: u32,
) -> Result<ClaudeForeground, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;
    use std::os::unix::fs::MetadataExt as _;
    let (processes, terminal_peer) = terminal.stamped_foreground(target, uid).await?;
    let mut candidates = processes
        .into_iter()
        .filter(|process| process.name == "claude" && process.pid != 0);
    let pid = candidates
        .next()
        .ok_or(Rejection::ForegroundIdentityMismatch)?
        .pid;
    if candidates.next().is_some() {
        return Err(Rejection::ForegroundMultiple);
    }
    let dir = PathBuf::from(format!("/proc/{pid}"));
    if std::fs::metadata(&dir)
        .map_err(|_| Rejection::ProcessUnavailable)?
        .uid()
        != uid
    {
        return Err(Rejection::ProcessUidMismatch);
    }
    let (generation, _) = process_stamp(pid, uid).ok_or(Rejection::ProcessUnavailable)?;
    Ok(ClaudeForeground {
        terminal_peer,
        pid,
        generation,
        path: claude_socket(pid),
    })
}

#[cfg(target_os = "macos")]
async fn claude_foreground(
    terminal: &dyn TerminalHost,
    target: &azami_plugin::TargetId,
    root: &Path,
    uid: u32,
) -> Result<ClaudeForeground, NativeRouteRejection> {
    use NativeRouteRejection as Rejection;

    let (processes, terminal_peer) = terminal.stamped_foreground(target, uid).await?;
    if processes.is_empty() {
        return Err(Rejection::ForegroundEmpty);
    }
    let mut candidate = None;
    for agent in processes.into_iter().filter(|process| process.pid != 0) {
        let path = match private_macos_socket_path(root, agent.pid, uid) {
            Ok(path) => Some(path),
            Err(Rejection::SocketMissing) if agent.name == "claude" => None,
            Err(Rejection::SocketMissing) => continue,
            Err(error) => return Err(error),
        };
        if candidate.replace((agent, path)).is_some() {
            return Err(Rejection::ForegroundMultiple);
        }
    }
    let (agent, path) = candidate.ok_or(Rejection::SocketMissing)?;
    let generation = macos_process_identity(agent.pid, &agent.name, uid)?;
    Ok(ClaudeForeground {
        terminal_peer,
        pid: agent.pid,
        generation,
        path,
    })
}

#[cfg(target_os = "macos")]
fn bsd_process_name(name: &[std::ffi::c_char; 16]) -> Option<String> {
    let bytes = name.map(|byte| byte.to_ne_bytes()[0]);
    std::ffi::CStr::from_bytes_until_nul(&bytes)
        .ok()?
        .to_str()
        .ok()
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn macos_process_identity(
    pid: u32,
    name: &str,
    uid: u32,
) -> Result<std::num::NonZeroU64, NativeRouteRejection> {
    use proc_pidinfo::{Pid, ProcBSDInfo, proc_pidinfo};

    let unavailable = NativeRouteRejection::ProcessUnavailable;
    if pid == 0 || i32::try_from(pid).is_err() {
        return Err(unavailable);
    }
    let info = proc_pidinfo::<ProcBSDInfo>(Pid(pid))
        .map_err(|_| unavailable)?
        .ok_or(unavailable)?;
    if name.is_empty()
        || info.pbi_pid.0 != pid
        || bsd_process_name(&info.pbi_comm).as_deref() != Some(name)
    {
        return Err(NativeRouteRejection::ForegroundIdentityMismatch);
    }
    if info.pbi_uid != uid {
        return Err(NativeRouteRejection::ProcessUidMismatch);
    }
    macos_process_generation(info.pbi_start_tvsec, info.pbi_start_tvusec).ok_or(unavailable)
}

#[cfg(target_os = "macos")]
fn private_macos_socket_path(
    root: &Path,
    pid: u32,
    uid: u32,
) -> Result<PathBuf, NativeRouteRejection> {
    use std::{
        fs,
        io::ErrorKind,
        os::unix::fs::{FileTypeExt, MetadataExt},
    };

    if pid == 0 {
        return Err(NativeRouteRejection::ProcessUnavailable);
    }
    let metadata = |path: &Path| {
        fs::symlink_metadata(path).map_err(|err| match err.kind() {
            ErrorKind::NotFound => NativeRouteRejection::SocketMissing,
            _ => NativeRouteRejection::SocketMetadataUnavailable,
        })
    };
    let directory = metadata(root)?;
    if !directory.is_dir() || directory.uid() != uid || directory.mode() & 0o077 != 0 {
        return Err(NativeRouteRejection::SocketPermissions);
    }
    let path = root.join(format!("{pid}.sock"));
    let entry = metadata(&path)?;
    if !entry.file_type().is_socket() || entry.uid() != uid || entry.mode() & 0o077 != 0 {
        return Err(NativeRouteRejection::SocketPermissions);
    }
    Ok(path)
}

#[cfg(test)]
const TEST_BINDING: ConversationBinding = ConversationBinding {
    encode: |session| SessionId(format!("terminal:{session}")),
    decode: |binding| binding.0.strip_prefix("terminal:").map(str::to_owned),
};

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;
    #[cfg(target_os = "macos")]
    use std::time::Duration;

    use azami_plugin::TargetId;

    use super::*;

    #[test]
    fn reconnect_drops_peer_evidence_when_terminal_changes_between_foreground_reads() {
        let foreground = |terminal_pid| ClaudeForeground {
            terminal_peer: Some(TerminalPeer {
                uid: 42,
                pid: terminal_pid,
                start: NonZeroU64::MIN,
            }),
            pid: 100,
            generation: NonZeroU64::MIN,
            path: None,
        };
        assert!(
            foreground(1)
                .confirm(foreground(1))
                .unwrap()
                .terminal_peer
                .is_some()
        );
        assert!(
            foreground(1)
                .confirm(foreground(2))
                .unwrap()
                .terminal_peer
                .is_none()
        );
    }

    #[test]
    fn reconnect_exit_requires_a_live_generation_or_positive_absence() {
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let (birth, _) = process_stamp(pid, uid).unwrap();
        assert_eq!(launch_state((pid, birth), uid), LaunchState::Alive);
        let reused = NonZeroU64::new(birth.get().checked_add(1).unwrap()).unwrap();
        assert_eq!(launch_state((pid, reused), uid), LaunchState::Ended);
        assert_eq!(launch_state((pid, birth), uid ^ 1), LaunchState::Unknown);
    }

    #[test]
    fn reconnect_treats_an_unreaped_child_as_ended() {
        use rustix::process::{Pid, WaitId, WaitIdOptions, test_kill_process, waitid};

        let mut child = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let pid = child.id();
        let uid = worker_effective_uid().unwrap();
        let (birth, _) = process_stamp(pid, uid).unwrap();
        let raw = Pid::from_raw(i32::try_from(pid).unwrap()).unwrap();
        child.kill().unwrap();
        let exited = waitid(
            WaitId::Pid(raw),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )
        .unwrap()
        .is_some();
        let pid_exists = test_kill_process(raw).is_ok();
        let state = launch_state((pid, birth), uid);
        let other_owner = launch_state((pid, birth), uid ^ 1);
        child.wait().unwrap();
        assert!(exited);
        assert!(pid_exists);
        assert_eq!(state, LaunchState::Ended);
        assert_eq!(other_owner, LaunchState::Unknown);
    }

    #[test]
    fn reconnect_recheck_refuses_a_conversation_switch_in_the_same_process() {
        let target = TargetId("pane".into());
        let start = NonZeroU64::MIN;
        let observed = |session: &str| ClaudeObservation {
            identity: claude_identity(TEST_BINDING, &target, session.into()),
            foreground: ClaudeForeground {
                terminal_peer: Some(TerminalPeer {
                    uid: 42,
                    pid: 10,
                    start,
                }),
                pid: 20,
                generation: start,
                path: None,
            },
            continuity_only: false,
            version: None,
        };
        let first = observed("first");
        let destination = ReconnectDestination {
            identity: first.identity.clone(),
            claude: first.generation(),
            terminal: TerminalPeer {
                uid: 42,
                pid: 10,
                start,
            },
        };
        assert!(first.matches_reconnect(&destination));
        assert!(!observed("second").matches_reconnect(&destination));
    }

    #[test]
    fn use_requires_the_qualified_live_foreground_runtime() {
        let observation = |version: Option<&str>, continuity_only| ClaudeObservation {
            identity: claude_identity(TEST_BINDING, &TargetId("pane".into()), "new".into()),
            foreground: ClaudeForeground {
                terminal_peer: None,
                pid: 42,
                generation: NonZeroU64::new(5).unwrap(),
                path: None,
            },
            continuity_only,
            version: version.map(str::to_owned),
        };
        let qualified = Some(VERIFIED_CLAUDE_VERSION);
        let caller = [(42, NonZeroU64::new(5).unwrap())];
        let replaced = [(42, NonZeroU64::new(6).unwrap())];
        let verified = observation(qualified, false)
            .into_verified_prompt(&caller, "new")
            .unwrap();
        assert_eq!(verified.process_generation.get(), 5);
        for candidate in [
            observation(None, false).into_verified_prompt(&caller, "new"),
            observation(Some("2.1.351"), false).into_verified_prompt(&caller, "new"),
            observation(qualified, true).into_verified_prompt(&caller, "new"),
            observation(qualified, false).into_verified_prompt(&replaced, "new"),
            observation(qualified, false).into_verified_prompt(&caller, "old"),
        ] {
            assert_eq!(candidate, None);
        }
    }

    #[test]
    fn unrelated_in_process_resume_only_offers_its_own_binding() {
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let (generation, _) = process_stamp(pid, uid).unwrap();
        let target = TargetId("pane".into());
        let original = observation::ClaudeLaunch {
            target: target.clone(),
            binding: claude_identity(TEST_BINDING, &target, "old-conversation".into()).binding,
            process: (pid, generation),
            transcript: None,
            terminal_peer: None,
        };
        let identity = claude_identity(TEST_BINDING, &target, "unrelated-conversation".into());
        let prompt = ForegroundClaudePrompt {
            anchor_target: target,
            anchor_binding: identity.binding.clone(),
            anchor_process: (pid, generation),
            anchor_transcript: None,
            transcript: None,
            process_id: pid,
            process_generation: generation,
            identity,
        };
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unrelated.jsonl");
        std::fs::write(&path, "{}\n").unwrap();
        let (target, mut file) = ClaudeTranscript::open(path).unwrap();
        let candidate = continuation_anchor(
            TEST_BINDING,
            &prompt,
            std::slice::from_ref(&original),
            directory.path(),
            &target,
            &mut file,
        )
        .unwrap();
        assert_eq!(candidate.binding, prompt.identity.binding);
        assert_ne!(candidate.binding, original.binding);
    }

    #[test]
    fn fork_requires_shared_records_after_its_transcript_appears() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.jsonl");
        let fork = directory.path().join("fork.jsonl");
        let ancestry = concat!(
            "{\"uuid\":\"first\",\"parentUuid\":null}\n",
            "{\"uuid\":\"second\",\"parentUuid\":\"first\"}\n",
        );
        std::fs::write(&source, ancestry).unwrap();
        let (captured, _) = ClaudeTranscript::open(source.clone()).unwrap();
        assert!(ClaudeTranscript::open(fork.clone()).is_none());
        let check = || {
            let mut destination = ClaudeTranscript::open(fork.clone()).unwrap().1;
            shares_transcript_ancestry(captured.open_matching().unwrap(), &mut destination)
        };
        std::fs::write(&fork, "{\"uuid\":\"other\",\"parentUuid\":\"first\"}\n").unwrap();
        assert!(!check());
        std::fs::write(&fork, ancestry).unwrap();
        assert!(check());

        // A rename-replacement after the identity check cannot change the bytes
        // read from the validated descriptor. A later resume rejects the new file.
        let opened = captured.open_matching().unwrap();
        let replacement = directory.path().join("replacement.jsonl");
        std::fs::write(&replacement, "{}\n").unwrap();
        std::fs::rename(&replacement, &source).unwrap();
        let mut destination = ClaudeTranscript::open(fork).unwrap().1;
        assert!(shares_transcript_ancestry(opened, &mut destination));
        assert!(captured.open_matching().is_none());
    }

    const CLAUDE_FIXTURE_CHILD: &str = "AZAMI_TEST_HERDR_CLAUDE_CHILD";

    #[test]
    fn claude_fixture_child() {
        use std::io::Write as _;

        if std::env::var_os(CLAUDE_FIXTURE_CHILD).is_some() {
            println!("Claude fixture ready");
            std::io::stdout().flush().unwrap();
            // Keep the child (and its environment) available until the parent
            // closes the pipe after checking it.
            assert_eq!(std::io::stdin().read_line(&mut String::new()).unwrap(), 0);
        }
    }

    fn spawn_claude_fixture(config: &Path) -> std::process::Child {
        use std::io::{BufRead as _, BufReader};
        use std::process::{Command, Stdio};

        // macOS SIP can hide the environment of a system shell from sysctl.
        // Use this user-built executable to exercise the real process lookup.
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "claude::qualified::tests::claude_fixture_child",
                "--nocapture",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .env_clear()
            .env(CLAUDE_FIXTURE_CHILD, "1")
            .env("CLAUDE_CONFIG_DIR", config)
            .env("CLAUDE_CODE_SESSION_ID", "old-session")
            .spawn()
            .unwrap();
        assert!(
            BufReader::new(child.stdout.as_mut().unwrap())
                .lines()
                .any(|line| line.unwrap() == "Claude fixture ready")
        );
        child
    }

    #[test]
    fn reads_the_target_process_config_directory() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let config = dir.path().join("Claude test config");
        let mut child = spawn_claude_fixture(&config);
        let result = claude_process_config(child.id());
        let marker_matches = |session| {
            claude_process_environment(child.id(), |entries| {
                claude_hook_session_marker(entries, session)
            })
        };
        let matching = marker_matches("old-session");
        let different = marker_matches("new-session");
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        assert_eq!(matching, Some(true));
        assert_eq!(different, Some(false));
        assert_eq!(result, Some(config));
    }

    #[test]
    fn requires_a_matching_claude_registry_entry() {
        use std::{
            fs,
            os::unix::{fs::PermissionsExt, net::UnixListener},
        };

        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let pid = 42;
        let path = dir.path().join("42.sock");
        let wrong_path = dir.path().join("43.sock");
        let _listener = UnixListener::bind(&path).unwrap();
        let _other_listener = UnixListener::bind(&wrong_path).unwrap();
        let entries = dir.path().join("sessions");
        fs::create_dir(&entries).unwrap();
        fs::set_permissions(&entries, fs::Permissions::from_mode(0o700)).unwrap();
        let record = entries.join("42.json");

        assert_eq!(
            verify_claude_registry(dir.path(), pid, &path, "bound"),
            Err(NativeRouteRejection::ObservationUnavailable)
        );
        for (registered_pid, registered_path, session, expected) in [
            (pid, &path, "bound", Ok(())),
            (
                pid,
                &path,
                "replacement",
                Err(NativeRouteRejection::AgentSessionMismatch),
            ),
            (
                43,
                &path,
                "bound",
                Err(NativeRouteRejection::ObservationUnavailable),
            ),
            (
                pid,
                &wrong_path,
                "bound",
                Err(NativeRouteRejection::ObservationUnavailable),
            ),
        ] {
            fs::write(
                &record,
                serde_json::json!({
                    "pid": registered_pid,
                    "sessionId": session,
                    "messagingSocketPath": registered_path,
                })
                .to_string(),
            )
            .unwrap();
            assert_eq!(
                verify_claude_registry(dir.path(), pid, &path, "bound"),
                expected
            );
        }
    }

    #[test]
    fn accepts_umask_002_registration_only_in_a_private_directory() {
        use std::{
            fs,
            os::unix::{fs::PermissionsExt, net::UnixListener},
        };

        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("42.sock");
        let _listener = UnixListener::bind(&socket).unwrap();
        let sessions = dir.path().join("sessions");
        fs::create_dir(&sessions).unwrap();
        let record = sessions.join("42.json");
        fs::write(
            &record,
            serde_json::json!({"pid": 42, "sessionId": "bound", "messagingSocketPath": socket})
                .to_string(),
        )
        .unwrap();
        fs::set_permissions(&record, fs::Permissions::from_mode(0o664)).unwrap();

        fs::set_permissions(&sessions, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            verify_claude_registry(dir.path(), 42, &socket, "bound"),
            Ok(())
        );
        fs::set_permissions(&sessions, fs::Permissions::from_mode(0o770)).unwrap();
        assert_eq!(
            verify_claude_registry(dir.path(), 42, &socket, "bound"),
            Err(NativeRouteRejection::ObservationUnavailable),
        );
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_accepts_a_unique_session_among_seven_other_processes() {
        for change_helpers in [false, true] {
            assert!(
                macos_foreground_fixture(&[0o600], change_helpers, &["native-session"], false)
                    .await
                    .is_ok()
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_rechecks_a_transient_claude_child() {
        for ambiguous_read in [0, 1] {
            let observed = macos_recheck_fixture(
                &[0o600],
                false,
                &["native-session"],
                false,
                Some(ambiguous_read),
                false,
            )
            .await
            .unwrap();
            assert_eq!(observed.identity.id, "native-session");
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_rejects_a_session_change_during_foreground_confirmation() {
        assert_eq!(
            macos_recheck_fixture(&[0o600], false, &["native-session"], false, Some(1), true).await,
            Err(NativeRouteRejection::ForegroundChanged),
        );
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_distinguishes_missing_and_multiple_candidates() {
        for (modes, reason) in [
            (&[][..], NativeRouteRejection::SocketMissing),
            (
                &[0o600, 0o600][..],
                NativeRouteRejection::ForegroundMultiple,
            ),
        ] {
            assert_eq!(
                macos_foreground_fixture(modes, false, &["native-session"], false).await,
                Err(reason)
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_rejects_invalid_permissions_alongside_a_valid_candidate() {
        assert_eq!(
            macos_foreground_fixture(&[0o600, 0o660], false, &["native-session"], false).await,
            Err(NativeRouteRejection::SocketPermissions)
        );
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_uses_the_registry_when_terminal_is_stale() {
        let socket = macos_foreground_fixture(&[0o600], false, &["replacement-session"], false)
            .await
            .unwrap();
        assert_eq!(socket.identity.id, "replacement-session");
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_reconciliation_returns_to_a_without_lifecycle_hints() {
        let socket = macos_foreground_fixture(&[0o600], false, &["A", "B", "A"], false)
            .await
            .unwrap();
        assert_eq!(socket.identity.id, "A");
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_socket_outage_preserves_only_the_matching_registration() {
        macos_foreground_fixture(&[0o600], false, &["A"], true)
            .await
            .unwrap();
    }

    #[cfg(target_os = "macos")]
    struct FixtureTerminal {
        observations: std::sync::atomic::AtomicUsize,
        pid: u32,
        name: String,
        change_helpers: bool,
        ambiguous_read: Option<usize>,
        registration_to_change: Option<PathBuf>,
    }

    #[cfg(target_os = "macos")]
    impl TerminalHost for FixtureTerminal {
        fn supports_owned_observations(&self) -> bool {
            false
        }

        fn is_foreground_process<'a>(
            &'a self,
            _: &'a TargetId,
            _: u32,
        ) -> HostFuture<'a, Result<bool, HostUnavailable>> {
            panic!("the native fixture uses the stamped process list")
        }

        fn submit<'a>(&'a self, _: Submission<'a>) -> HostFuture<'a, SubmissionOutcome> {
            panic!("the native fixture must not submit")
        }

        fn observe_qualified(
            &self,
            _: Option<Box<dyn azami_plugin::worker::PaneQualifier>>,
        ) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>> {
            panic!("native foreground fixture must not subscribe")
        }

        fn pane_at<'a>(
            &'a self,
            _: &'a TargetId,
        ) -> HostFuture<'a, Result<Option<azami_plugin::PaneObservation>, HostUnavailable>>
        {
            panic!("native foreground fixture must not read a pane snapshot")
        }

        fn inventory<'a>(
            &'a self,
            _: Option<&'a TargetId>,
        ) -> HostFuture<'a, Result<azami_plugin::worker::TerminalInventory, HostUnavailable>>
        {
            panic!("native foreground fixture must not read a terminal inventory")
        }

        fn stamped_foreground<'a>(
            &'a self,
            target: &'a TargetId,
            uid: u32,
        ) -> HostFuture<'a, Result<azami_plugin::worker::StampedForeground, NativeRouteRejection>>
        {
            use azami_plugin::worker::TerminalProcess;
            use std::sync::atomic::Ordering;
            assert_eq!(target.0, "pane");
            let observation = self.observations.fetch_add(1, Ordering::Relaxed);
            if self
                .ambiguous_read
                .is_some_and(|read| observation == read + 1)
                && let Some(path) = &self.registration_to_change
            {
                let mut registration: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
                registration["sessionId"] = "replacement-session".into();
                std::fs::write(path, registration.to_string()).unwrap();
            }
            let helpers = if self.ambiguous_read == Some(observation) {
                &["claude"][..]
            } else if self.change_helpers && observation > 0 {
                &["node", "rust-analyzer"][..]
            } else {
                &[
                    "caffeinate",
                    "node",
                    "node",
                    "node",
                    "node",
                    "sh",
                    "rust-analyzer",
                ][..]
            };
            let mut processes = vec![TerminalProcess {
                pid: self.pid,
                name: self.name.clone(),
            }];
            processes.extend(
                helpers
                    .iter()
                    .enumerate()
                    .map(|(index, name)| TerminalProcess {
                        pid: self.pid + 1 + u32::try_from(index).unwrap(),
                        name: (*name).into(),
                    }),
            );
            let (start, _) = process_stamp(self.pid, uid).unwrap();
            Box::pin(std::future::ready(Ok((
                processes,
                Some(TerminalPeer {
                    uid,
                    pid: self.pid,
                    start,
                }),
            ))))
        }
    }

    #[cfg(target_os = "macos")]
    async fn macos_foreground_fixture(
        socket_modes: &[u32],
        change_helpers: bool,
        registrations: &[&str],
        close_socket: bool,
    ) -> Result<NativeSocket, NativeRouteRejection> {
        macos_recheck_fixture(
            socket_modes,
            change_helpers,
            registrations,
            close_socket,
            None,
            false,
        )
        .await
    }

    #[cfg(target_os = "macos")]
    async fn macos_recheck_fixture(
        socket_modes: &[u32],
        change_helpers: bool,
        registrations: &[&str],
        close_socket: bool,
        ambiguous_read: Option<usize>,
        change_session: bool,
    ) -> Result<NativeSocket, NativeRouteRejection> {
        use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};
        use std::{fs, os::unix::fs::PermissionsExt};
        use tokio::net::UnixListener;

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let root = directory.path().join("cc-socks");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let pid = std::process::id();
        let path = root.join(format!("{pid}.sock"));
        let registry = directory.path().join("sessions");
        fs::create_dir(&registry).unwrap();
        fs::set_permissions(&registry, fs::Permissions::from_mode(0o700)).unwrap();
        let extra_pid = pid + 1;
        let mut sockets = [pid, extra_pid]
            .into_iter()
            .zip(socket_modes.iter().copied())
            .map(|(id, mode)| {
                let path = root.join(format!("{id}.sock"));
                let listener = UnixListener::bind(&path).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                listener
            })
            .collect::<Vec<_>>();
        let outage_path = close_socket.then(|| {
            use nix::sys::socket::{AddressFamily, SockFlag, SockType, UnixAddr, bind, socket};
            use std::os::fd::AsRawFd as _;

            // A forked child may still hold the listening descriptor. Bind a
            // socket that never listens before writing the registration, so
            // replacing the path guarantees refusal even with inherited FDs.
            let path = root.join("outage.sock");
            let socket = socket(
                AddressFamily::Unix,
                SockType::Stream,
                SockFlag::empty(),
                None,
            )
            .unwrap();
            bind(socket.as_raw_fd(), &UnixAddr::new(&path).unwrap()).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            path
        });
        let agent_info = proc_pidinfo_self::<ProcBSDInfo>().unwrap().unwrap();
        let target = TargetId("pane".into());
        let terminal = FixtureTerminal {
            observations: std::sync::atomic::AtomicUsize::new(0),
            pid,
            name: bsd_process_name(&agent_info.pbi_comm).unwrap(),
            change_helpers,
            ambiguous_read,
            registration_to_change: change_session.then(|| registry.join(format!("{pid}.json"))),
        };
        let selected = tokio::time::timeout(Duration::from_secs(4), async {
            async {
                let mut selected = None;
                for registered_session in registrations {
                    fs::write(
                        registry.join(format!("{pid}.json")),
                        serde_json::json!({
                            "pid": pid,
                            "sessionId": registered_session,
                            "messagingSocketPath": path,
                        })
                        .to_string(),
                    )
                    .unwrap();

                    let config = directory.path().to_path_buf();
                    let seen = resolve_claude_at(
                        &terminal,
                        TEST_BINDING,
                        &target,
                        &root,
                        move |_| Some(config),
                        None,
                    )
                    .await?
                    .socket()?;
                    assert_eq!(&seen.identity.id, registered_session);
                    if let Some(prior) = &selected {
                        let prior: &NativeSocket = prior;
                        assert_eq!(seen.process_generation, prior.process_generation);
                        assert_eq!(seen.path, prior.path);
                    }
                    selected = Some(seen);
                }
                let selected = selected.expect("fixture has a registration");
                if let Some(outage_path) = outage_path {
                    fs::rename(outage_path, &path).unwrap();
                    sockets.clear();
                    let config = directory.path().to_path_buf();
                    let observed = resolve_claude_at(
                        &terminal,
                        TEST_BINDING,
                        &target,
                        &root,
                        move |_| Some(config),
                        None,
                    )
                    .await?;
                    assert_eq!(observed.identity, selected.identity);
                    assert_eq!(observed.generation().1, selected.process_generation);
                    assert!(observed.continuity_only);
                    assert_eq!(observed.socket(), Err(NativeRouteRejection::SocketMissing));
                }
                Ok::<_, NativeRouteRejection>(selected)
            }
            .await
        })
        .await
        .unwrap()?;
        drop(sockets);
        assert_eq!(selected.process_id, pid);
        assert_eq!(selected.path, path);
        Ok(selected)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_socket_requires_private_owned_directory_and_socket() {
        use std::{
            fs,
            os::unix::{fs::PermissionsExt, net::UnixListener},
        };

        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let root = temp.path().join("cc-socks");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let pid = std::process::id();
        let uid = worker_effective_uid().unwrap();
        let path = root.join(format!("{pid}.sock"));
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(NativeRouteRejection::SocketMissing)
        );
        let listener = UnixListener::bind(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(private_macos_socket_path(&root, pid, uid), Ok(path.clone()));
        assert_eq!(
            private_macos_socket_path(&root, pid, uid ^ 1),
            Err(NativeRouteRejection::SocketPermissions)
        );
        assert_eq!(
            private_macos_socket_path(&root, 0, uid),
            Err(NativeRouteRejection::ProcessUnavailable)
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(NativeRouteRejection::SocketPermissions)
        );
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        drop(listener);
        fs::remove_file(&path).unwrap();
        let decoy = temp.path().join("decoy.sock");
        let _decoy = UnixListener::bind(&decoy).unwrap();
        std::os::unix::fs::symlink(&decoy, &path).unwrap();
        assert_eq!(
            private_macos_socket_path(&root, pid, uid),
            Err(NativeRouteRejection::SocketPermissions)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_generation_comes_from_the_named_process_owned_by_the_worker() {
        use proc_pidinfo::{ProcBSDInfo, proc_pidinfo_self};

        let info = proc_pidinfo_self::<ProcBSDInfo>().unwrap().unwrap();
        let pid = std::process::id();
        let name = bsd_process_name(&info.pbi_comm).unwrap();
        let generation = macos_process_identity(pid, &name, info.pbi_uid).unwrap();
        assert_eq!(
            macos_process_identity(pid, &name, info.pbi_uid),
            Ok(generation)
        );
        assert_eq!(
            macos_process_identity(pid, &name, info.pbi_uid ^ 1),
            Err(NativeRouteRejection::ProcessUidMismatch)
        );
        assert_eq!(
            macos_process_identity(pid, "different-name", info.pbi_uid),
            Err(NativeRouteRejection::ForegroundIdentityMismatch)
        );
        assert_eq!(
            macos_process_identity(0, &name, info.pbi_uid),
            Err(NativeRouteRejection::ProcessUnavailable)
        );
    }

    #[test]
    fn a_prompt_hook_registration_remains_verifiable_after_the_socket_is_gone() {
        use std::os::unix::fs::PermissionsExt as _;

        let directory = tempfile::tempdir_in("/tmp").unwrap();
        let sessions = directory.path().join("sessions");
        std::fs::create_dir(&sessions).unwrap();
        std::fs::set_permissions(&sessions, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut child = spawn_claude_fixture(directory.path());
        let socket = directory.path().join("delivery.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        std::fs::write(
        sessions.join(format!("{}.json", child.id())),
            serde_json::json!({"pid":child.id(),"sessionId":"observed","messagingSocketPath":socket})
                .to_string(),
        )
        .unwrap();
        drop(listener);
        std::fs::remove_file(&socket).unwrap();
        let accepted = claude_hook_matches(child.id(), "observed");
        let wrong_session = claude_hook_matches(child.id(), "unrelated");
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        assert_eq!(accepted, Some(true));
        assert_eq!(wrong_session, Some(false));
    }
}
