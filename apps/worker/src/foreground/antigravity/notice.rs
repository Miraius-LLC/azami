//! Consume a body only for the exact invocation of an admitted notice.

use std::{
    collections::{HashMap, hash_map::Entry},
    io::{Read as _, Seek as _, SeekFrom},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use azami_agent_runtime::agy::NoticeInvocation;
use tokio::{io::AsyncWriteExt as _, net::UnixStream, sync::watch};

use super::{
    SharedReceiver, for_window, observation_time, process_info, role, shared, worker_effective_uid,
};
use crate::native_input::NoticeSender;

struct PendingNotice {
    receiver: SharedReceiver,
    notice: String,
    response: Mutex<Option<serde_json::Value>>,
    deadline: Instant,
    observed_deadline: Option<Duration>,
    /// A missed status callback cannot hold the reservation beyond this time.
    release_after: Instant,
    cancelled: watch::Receiver<bool>,
    reference: String,
    history: PathBuf,
    history_cursor: Option<HistoryCursor>,
    previous_status: u64,
    worker: Mutex<Option<azami_client::ConnectedWorker>>,
    admission: Option<NoticeAdmission>,
    sender: Mutex<Option<NoticeSender>>,
    releasable_invocation: AtomicU64,
    held_delivery: AtomicBool,
}

/// The exact Task input this notice was admitted for.
#[derive(Clone)]
struct NoticeAdmission {
    node: String,
    generation: String,
    delivery_id: String,
    event_id: String,
}

static PENDING: LazyLock<Mutex<HashMap<String, Arc<PendingNotice>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The live Server connection. An expired notice may outlive the one that admitted it.
static CONNECTED: LazyLock<watch::Sender<Option<azami_client::ConnectedWorker>>> =
    LazyLock::new(|| watch::channel(None).0);

pub(crate) struct NoticeReservation(Arc<PendingNotice>);

pub(crate) enum NoticeReservationError {
    Unavailable,
    ReceiverBusy,
}

/// A body no hook took, with the process that could still submit its notice.
struct UntakenNotice {
    /// Messages keep their outcome, so only a Task names its admission.
    admission: Option<NoticeAdmission>,
    sender: Option<NoticeSender>,
    release_after: Instant,
}

impl PendingNotice {
    /// Take the body only if no hook has. A sender whose notice already started
    /// its turn is left to finish.
    fn withdraw(&self) -> Option<UntakenNotice> {
        self.response
            .lock()
            .expect("pending notice reply")
            .take()
            .map(|_| UntakenNotice {
                admission: self.admission.clone(),
                sender: self.take_sender(),
                release_after: self.release_after,
            })
    }

    fn take_sender(&self) -> Option<NoticeSender> {
        self.sender.lock().expect("pending notice sender").take()
    }
}

impl UntakenNotice {
    /// Stop the notice before reporting that its Task was not submitted.
    async fn settle(self) {
        if let Some(sender) = self.sender {
            sender.close().await;
        }
        if let Some(admission) = self.admission {
            report_unclaimed(admission, self.release_after).await;
        }
    }
}

impl NoticeReservation {
    pub(crate) fn notice(&self) -> &str {
        &self.0.notice
    }

    pub(crate) fn sent_by(self, sender: NoticeSender) {
        *self.0.sender.lock().expect("pending notice sender") = Some(sender);
    }

    pub(crate) fn abort(self) {
        PENDING
            .lock()
            .expect("pending notice")
            .retain(|_, pending| !Arc::ptr_eq(pending, &self.0));
    }
}

fn notice_response(
    body: &str,
    guidance: &str,
    identity: Option<&str>,
    reference: &str,
) -> serde_json::Value {
    let marker = azami_message::DeliveryFrame::append_reference("", reference);
    let inject = |body: &str| {
        serde_json::json!({
            "injectSteps": [
                {"systemMessage": {"systemMessage": marker.trim_start()}},
                {"userMessage": body},
                {"systemMessage": {"systemMessage": "Azami needs to verify your seat. Use Antigravity's normal approval process to run Azami commands outside the terminal sandbox. If Antigravity asks for approval, wait for the user's decision."}},
            ],
        })
    };
    let fits = |response: &serde_json::Value| {
        serde_json::to_vec(response).is_ok_and(|encoded| {
            encoded.len() <= crate::hook_receipts::ANTIGRAVITY_HOOK_RESPONSE_LIMIT
        })
    };
    let mut response = inject(body);
    if let Some(identity) = identity {
        let steps = response["injectSteps"]
            .as_array_mut()
            .expect("injection steps");
        steps.insert(
            2,
            serde_json::json!({"systemMessage": {"systemMessage":identity}}),
        );
        if !fits(&response) {
            response = inject(body);
        }
    }
    if !fits(&response) {
        response = inject(&azami_message::DeliveryFrame::append_reference(
            guidance, reference,
        ));
        if !fits(&response) {
            response = inject(&azami_message::DeliveryFrame::append_reference(
                "Find the work with `azami task list --json`. For a Report, pass its full Task ID to `azami task read`.",
                reference,
            ));
        }
    }
    response
}

fn prune_pending_notices(
    status_directory: &Path,
    uid: u32,
    receiver: &SharedReceiver,
    conversation: &str,
) {
    let released = prune_notices(&PENDING, |id, pending| {
        let previous = &pending.receiver;
        let daemon_live = previous.connection.as_ref().is_some_and(|connection| {
            shared::Process::read(connection.daemon.pid, uid) == Some(connection.daemon)
        });
        let receiver_live =
            shared::Process::read(previous.receiver.pid, uid) == Some(previous.receiver);
        if !daemon_live || !receiver_live {
            return false;
        }
        let expired = !notice_live(pending.deadline, *pending.cancelled.borrow());
        let invocation = pending.releasable_invocation.load(Ordering::Acquire);
        if id != conversation {
            return true;
        }
        let idle_after_expiry = |status: &super::StoredStatus| {
            status
                .observed_at
                .zip(pending.observed_deadline)
                .is_some_and(|(idle, deadline)| idle > deadline)
        };
        if expired
            && receiver.receiver != previous.receiver
            && super::read_status(status_directory, receiver.receiver, uid).is_some_and(|status| {
                status.idle
                    && status.conversation_id.as_deref() == Some(id)
                    && idle_after_expiry(&status)
            })
        {
            // The verified receiving window moved. It can replace an expired
            // reservation without granting its old hook a body or a Receipt.
            return false;
        }
        let idle = super::read_status(status_directory, previous.receiver, uid)
            .filter(|status| status.idle && status.conversation_id.as_deref() == Some(id));
        let Some(idle) = idle else {
            return true;
        };
        if pending.release_after <= Instant::now() {
            // The receiver reads as idle, but no callback followed this notice.
            // Waiting for one would hold new work forever. The expired body
            // stays unavailable to a late hook.
            return false;
        }
        if idle.callback_started.get() <= invocation.max(pending.previous_status) {
            return true;
        }
        if invocation != 0 {
            return false;
        }
        if !expired {
            return true;
        }
        // Fresh idle after expiry releases the reservation even if history
        // is unavailable. It grants no start Receipt.
        !idle_after_expiry(&idle)
            && !tail(&pending.history, pending.history_cursor).is_some_and(|history| {
                inspect_history(&history, &pending.notice, &pending.reference, None).finished
            })
    });
    // Dropping a reservation also ends the timer that reports its untaken body.
    for pending in released {
        if let Some(untaken) = pending.withdraw() {
            tokio::spawn(crate::diagnostics::inherit_sink(untaken.settle()));
        }
    }
}

pub(super) fn blocks_observation(
    status_directory: &Path,
    receiver: &SharedReceiver,
    uid: u32,
) -> bool {
    let Some(conversation) = receiver.conversation.as_deref() else {
        return false;
    };
    if !PENDING
        .lock()
        .expect("pending notice")
        .contains_key(conversation)
    {
        return false;
    }
    prune_pending_notices(status_directory, uid, receiver, conversation);
    PENDING
        .lock()
        .expect("pending notice")
        .get(conversation)
        .is_some_and(|pending| {
            pending.releasable_invocation.load(Ordering::Acquire) != 0
                || pending.held_delivery.load(Ordering::Acquire)
        })
}

/// Keep the receiver reported as busy until the reservation that refused new
/// work ends, so its release reaches the Server as an idle observation.
pub(super) fn held_by_reservation(receiver: &SharedReceiver) -> bool {
    let Some(conversation) = receiver.conversation.as_deref() else {
        return false;
    };
    PENDING
        .lock()
        .expect("pending notice")
        .get(conversation)
        .is_some_and(|pending| {
            pending.held_delivery.store(true, Ordering::Release);
            true
        })
}

pub(crate) fn reserve_notice(
    receiver: SharedReceiver,
    notice: String,
    (body, guidance, identity): (&str, &str, Option<&str>),
    reference: &str,
    deadline: Instant,
    cancelled: watch::Receiver<bool>,
    (worker, unclaimed_deferral): (&azami_client::ConnectedWorker, Option<(String, String)>),
) -> Result<NoticeReservation, NoticeReservationError> {
    use NoticeReservationError::{ReceiverBusy, Unavailable};

    let remaining = deadline.saturating_duration_since(Instant::now());
    let observed_deadline = observation_time().and_then(|now| now.checked_add(remaining));
    let conversation = receiver.conversation.clone().ok_or(Unavailable)?;
    let history = history_path(&conversation).ok_or(Unavailable)?;
    let response = notice_response(body, guidance, identity, reference);
    let uid = worker_effective_uid().ok_or(Unavailable)?;
    let status_directory = super::scope().ok_or(Unavailable)?;
    prune_pending_notices(&status_directory, uid, &receiver, &conversation);
    let history_cursor = open_history(&history)
        .and_then(|file| file.metadata().ok())
        .map(|info| HistoryCursor {
            device: info.dev(),
            inode: info.ino(),
            offset: info.len(),
        });
    let status =
        super::read_status(&status_directory, receiver.receiver, uid).ok_or(Unavailable)?;
    if status.conversation_id.as_deref() != Some(conversation.as_str())
        || !notice_live(deadline, *cancelled.borrow())
    {
        return Err(Unavailable);
    }
    if !status.idle {
        return Err(ReceiverBusy);
    }
    let previous_status = status.callback_started.get();
    let pending = Arc::new(PendingNotice {
        receiver,
        notice,
        response: Mutex::new(Some(response)),
        deadline,
        observed_deadline,
        // One more lease lets a late callback release the notice first, so two
        // queued notices do not share a turn.
        release_after: deadline + remaining,
        cancelled,
        reference: reference.to_owned(),
        history,
        history_cursor,
        previous_status,
        worker: Mutex::new(Some(worker.clone())),
        admission: unclaimed_deferral.map(|(delivery_id, event_id)| NoticeAdmission {
            node: worker.node_id().to_owned(),
            generation: worker.generation().to_owned(),
            delivery_id,
            event_id,
        }),
        sender: Mutex::new(None),
        releasable_invocation: AtomicU64::new(0),
        held_delivery: AtomicBool::new(false),
    });
    let mut notices = PENDING.lock().expect("pending notice");
    match notices.entry(conversation) {
        Entry::Occupied(existing) => {
            existing.get().held_delivery.store(true, Ordering::Release);
            return Err(ReceiverBusy);
        }
        Entry::Vacant(entry) => {
            entry.insert(Arc::clone(&pending));
        }
    }
    drop(notices);
    let expires = Arc::downgrade(&pending);
    tokio::spawn(crate::diagnostics::inherit_sink(async move {
        tokio::time::sleep_until(deadline.into()).await;
        if let Some(pending) = expires.upgrade() {
            if let Some(untaken) = pending.withdraw() {
                if untaken.admission.is_some() {
                    pending.held_delivery.store(true, Ordering::Release);
                }
                drop(pending);
                untaken.settle().await;
            }
        }
    }));
    Ok(NoticeReservation(pending))
}

/// Report an untaken Task body on whichever connection is live. The body's
/// owner is this process, so a new connection does not change the fact. Waits
/// double between attempts and end one lease after the notice expired.
async fn report_unclaimed(admission: NoticeAdmission, until: Instant) {
    let NoticeAdmission {
        node,
        generation,
        delivery_id,
        event_id,
    } = admission;
    let mut connected = CONNECTED.subscribe();
    let mut delay = Duration::from_millis(250);
    let mut failure = None;
    let report = async {
        loop {
            let worker = connected
                .wait_for(|worker| {
                    worker
                        .as_ref()
                        .is_some_and(|worker| worker.node_id() == node)
                })
                .await
                .ok()
                .and_then(|worker| worker.clone());
            let Some(worker) = worker else { return };
            let sent = crate::delivery::report_unclaimed_shared_notice(
                worker,
                delivery_id.clone(),
                event_id.clone(),
                generation.clone(),
            );
            // A half-open connection can hold its reply for the whole report
            // time. The event ID is fixed, so a later connection can repeat it.
            let outcome = tokio::select! {
                outcome = sent => outcome,
                _ = connected.changed() => continue,
            };
            match outcome {
                Ok(Some(_)) => return,
                Ok(None) => {
                    emit_unreported(&delivery_id, "the Server refused it");
                    return;
                }
                Err(error) => failure = Some(error),
            }
            tokio::time::sleep(delay).await;
            delay = delay.saturating_mul(2).min(Duration::from_secs(8));
        }
    };
    if tokio::time::timeout_at(until.into(), report).await.is_err() {
        let reason = failure.map_or("no Server connection", |error| error.code());
        emit_unreported(&delivery_id, reason);
    }
}

/// Withdraw untaken Task bodies before this process stops, and report them on
/// the connection that is still open. Taking a body excludes its hook, so a
/// hook that already took one keeps its outcome. Messages are left alone.
pub(crate) async fn withdraw_unclaimed_notices(
    worker: &azami_client::ConnectedWorker,
    stopped: Instant,
) {
    let Some(until) = stop_report_deadline(stopped, Instant::now()) else {
        return;
    };
    let withdrawn: Vec<_> = PENDING
        .lock()
        .expect("pending notice")
        .values()
        .filter_map(|pending| {
            withdraw_response(
                &pending.response,
                pending.admission.as_ref(),
                worker.node_id(),
            )
            .map(|admission| (admission, pending.take_sender()))
        })
        .collect();
    report_withdrawn(worker, withdrawn, until).await;
}

/// Managed Workers have eight seconds to stop. Report for at most two of them,
/// and leave the last one for the process to exit.
fn stop_report_deadline(stopped: Instant, now: Instant) -> Option<Instant> {
    let until = (now + Duration::from_secs(2)).min(stopped + Duration::from_secs(7));
    (until > now).then_some(until)
}

async fn report_withdrawn(
    worker: &azami_client::ConnectedWorker,
    withdrawn: Vec<(NoticeAdmission, Option<NoticeSender>)>,
    until: Instant,
) {
    futures_util::future::join_all(withdrawn.into_iter().map(async |(admission, sender)| {
        let report = async {
            if let Some(sender) = sender {
                sender.close().await;
            }
            crate::delivery::report_withdrawn_shared_notice(
                worker,
                &admission.delivery_id,
                &admission.event_id,
                &admission.generation,
            )
            .await
        };
        let reason = match tokio::time::timeout_at(until.into(), report).await {
            Ok(Ok(Some(_))) => return,
            Ok(Ok(None)) => "the Server refused it",
            Ok(Err(error)) => error.code(),
            Err(_) => "the Worker had to stop",
        };
        emit_unreported(&admission.delivery_id, reason);
    }))
    .await;
}

/// Take a Task body only if no hook has, and return the admission it belonged to.
fn withdraw_response(
    response: &Mutex<Option<serde_json::Value>>,
    admission: Option<&NoticeAdmission>,
    node: &str,
) -> Option<NoticeAdmission> {
    let admission = admission.filter(|admission| admission.node == node)?;
    response
        .lock()
        .expect("pending notice reply")
        .take()
        .map(|_| admission.clone())
}

fn emit_unreported(delivery_id: &str, reason: &str) {
    crate::diagnostics::emit(
        crate::diagnostics::Priority::Routine,
        format_args!("Could not report that Delivery {delivery_id} was not submitted: {reason}"),
    );
}

/// Let expired notices report on a newly verified Server connection.
pub(crate) fn connect_notice_worker(worker: &azami_client::ConnectedWorker) {
    CONNECTED.send_replace(Some(worker.clone()));
}

/// Stop confirmations that can no longer write on this connection generation.
pub(crate) fn retire_notice_worker(worker: &azami_client::ConnectedWorker) {
    CONNECTED.send_if_modified(|current| {
        current
            .take_if(|current| {
                current.node_id() == worker.node_id() && current.generation() == worker.generation()
            })
            .is_some()
    });
    let notices = PENDING.lock().expect("pending notice");
    for pending in notices.values() {
        let mut owner = pending.worker.lock().expect("pending notice Worker");
        if owner.as_ref().is_some_and(|owner| {
            owner.node_id() == worker.node_id() && owner.generation() == worker.generation()
        }) {
            owner.take();
        }
    }
}

fn notice_live(deadline: Instant, cancelled: bool) -> bool {
    deadline > Instant::now() && !cancelled
}

/// Remove the notices that no longer hold their conversation, and return them.
fn prune_notices<T>(
    notices: &Mutex<HashMap<String, Arc<T>>>,
    keep: impl Fn(&str, &T) -> bool,
) -> Vec<Arc<T>> {
    let mut observed: Vec<_> = notices
        .lock()
        .expect("pending notice")
        .iter()
        .map(|(id, pending)| (id.clone(), Arc::clone(pending)))
        .collect();
    observed.retain(|(id, pending)| !keep(id, pending));
    let mut notices = notices.lock().expect("pending notice");
    observed.retain(|(id, pending)| {
        notices
            .get(id)
            .is_some_and(|current| Arc::ptr_eq(current, pending))
            && notices.remove(id).is_some()
    });
    observed.into_iter().map(|(_, pending)| pending).collect()
}

/// Return the already offered body to the authenticated daemon hook at most once.
pub async fn reply_to_invocation(
    invocation: NoticeInvocation,
    mut peer: UnixStream,
    expires: std::time::Duration,
) {
    let Some(pid) = crate::hook_receipts::local_caller_pid(&peer) else {
        return;
    };
    let Some(response) = take_response(invocation, pid, expires).await else {
        return;
    };
    if let Some(deadline) = crate::hook_receipts::antigravity_hook_deadline(expires) {
        let _ = tokio::time::timeout_at(deadline, write_response(&mut peer, response)).await;
    }
}

/// Write the scoped result on the waiting hook connection.
pub async fn write_response(peer: &mut UnixStream, response: serde_json::Value) {
    let Ok(response) = serde_json::to_vec(&response) else {
        return;
    };
    let _ = tokio::time::timeout(
        crate::hook_receipts::HOOK_RECEIPT_BUDGET,
        peer.write_all(&response),
    )
    .await;
}

/// Consume the response after checking the lifetime of an authenticated local peer.
pub async fn take_response(
    invocation: NoticeInvocation,
    pid: u32,
    expires: std::time::Duration,
) -> Option<serde_json::Value> {
    let conversation = invocation.conversation_id();
    let pending = PENDING.lock().ok()?.get(conversation).cloned();
    if invocation.is_later() {
        // Only an active confirmation on the original connection owns this turn.
        if !pending.as_ref().is_some_and(|pending| {
            pending.notice == invocation.notice()
                && pending
                    .response
                    .lock()
                    .expect("pending notice reply")
                    .is_none()
                && notice_live(pending.deadline, *pending.cancelled.borrow())
                && pending
                    .worker
                    .lock()
                    .expect("pending notice Worker")
                    .is_some()
        }) {
            let deadline = crate::hook_receipts::antigravity_hook_deadline(expires)?;
            let _ =
                tokio::time::timeout_at(deadline, recover_later_start(&invocation, pid, deadline))
                    .await;
        }
        return None;
    }
    let pending = pending?;
    let caller = shared::Process::read(pid, worker_effective_uid()?)?;
    let daemon = pending.receiver.connection.as_ref()?.daemon;
    if !invocation.matches(pending.receiver.conversation.as_deref()?, &pending.notice)
        || !hook_from_daemon(caller, daemon)
        || for_window(&pending.receiver.target).await.as_ref() != Some(&pending.receiver)
        || !hook_from_daemon(caller, daemon)
    {
        return None;
    }
    let notices = PENDING.lock().ok()?;
    if !Arc::ptr_eq(notices.get(conversation)?, &pending) {
        return None;
    }
    let response = take_live_response(
        &pending.response,
        pending.deadline,
        &pending.cancelled,
        expires,
    )?;
    let body = Arc::<str>::from(response["injectSteps"][1]["userMessage"].as_str()?);
    drop(notices);
    tokio::spawn(confirm_history(pending, body, caller.generation.get()));
    Some(response)
}

fn take_live_response(
    response: &Mutex<Option<serde_json::Value>>,
    deadline: Instant,
    cancelled: &watch::Receiver<bool>,
    expires: Duration,
) -> Option<serde_json::Value> {
    let mut response = response.lock().ok()?;
    let cancellation = cancelled.borrow();
    crate::hook_receipts::antigravity_hook_deadline(expires)?;
    if !notice_live(deadline, *cancellation) {
        return None;
    }
    response.take()
}

fn history_path(conversation: &str) -> Option<PathBuf> {
    if conversation.len() != 36
        || !conversation
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return None;
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    home.is_absolute().then(|| {
        home.join(".gemini/antigravity-cli/brain")
            .join(conversation)
            .join(".system_generated/logs/transcript.jsonl")
    })
}

#[derive(Clone, Copy)]
struct HistoryCursor {
    device: u64,
    inode: u64,
    offset: u64,
}

fn open_history(path: &Path) -> Option<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.uid() != worker_effective_uid()? {
        return None;
    }
    Some(file)
}

fn tail(path: &Path, cursor: Option<HistoryCursor>) -> Option<String> {
    const LIMIT: u64 = 256 * 1024;
    let mut file = open_history(path)?;
    let info = file.metadata().ok()?;
    let after = match cursor {
        Some(cursor)
            if cursor.device == info.dev()
                && cursor.inode == info.ino()
                && cursor.offset <= info.len() =>
        {
            cursor.offset
        }
        Some(_) => return None,
        None => 0,
    };
    let offset = after.max(info.len().saturating_sub(LIMIT));
    let mut previous = *b"\n";
    if offset != 0 {
        file.seek(SeekFrom::Start(offset - 1)).ok()?;
        file.read_exact(&mut previous).ok()?;
    }
    let mut bytes = Vec::new();
    file.take(LIMIT).read_to_end(&mut bytes).ok()?;
    let at_line_boundary = previous[0] == b'\n';
    let mut lines = bytes.as_slice();
    if !at_line_boundary {
        lines = &lines[lines.iter().position(|byte| *byte == b'\n')? + 1..];
    }
    if !lines.is_empty() {
        lines = &lines[..lines.iter().rposition(|byte| *byte == b'\n')?];
    }
    String::from_utf8(lines.to_vec()).ok()
}

pub(crate) enum ExistingNotice {
    Started,
    Unconfirmed,
    NotObserved,
}

/// Recover the original Receipt from the verified conversation without input.
pub(crate) async fn reconcile_original_notice(
    receiver: &SharedReceiver,
    notice: String,
    reference: &str,
    deadline: Instant,
    worker: &azami_client::ConnectedWorker,
    cancelled: &watch::Receiver<bool>,
) -> ExistingNotice {
    let Some(conversation) = receiver.conversation.as_deref() else {
        return ExistingNotice::NotObserved;
    };
    let deadline = deadline.into();
    let Ok(Some(proof)) = tokio::time::timeout_at(
        deadline,
        original_notice_proof(conversation, notice, reference),
    )
    .await
    else {
        return ExistingNotice::NotObserved;
    };
    if !proof.saw_notice {
        return ExistingNotice::NotObserved;
    }
    if proof.started
        && let Some(request) = crate::hook_receipts::antigravity_start(conversation, reference)
        && matches!(
            tokio::time::timeout_at(deadline, for_window(&receiver.target)).await,
            Ok(Some(current)) if &current == receiver
        )
        && !*cancelled.borrow()
        && matches!(
            tokio::time::timeout_at(deadline, worker.record_delivery_receipt(request)).await,
            Ok(Ok(_))
        )
    {
        return ExistingNotice::Started;
    }
    ExistingNotice::Unconfirmed
}

pub(crate) fn recovery_notice(notice: &str) -> Option<&str> {
    let (kind, reference) = notice.strip_suffix(").")?.split_once(" (delivery ")?;
    if !matches!(kind, "Azami Task" | "Azami Report") {
        return None;
    }
    azami_formation::ShortReference::parse(reference)?;
    Some(reference)
}

async fn recover_later_start(
    invocation: &NoticeInvocation,
    pid: u32,
    deadline: tokio::time::Instant,
) -> Option<()> {
    let reference = recovery_notice(invocation.notice())?;
    let conversation = invocation.conversation_id();
    let caller = shared::Process::read(pid, worker_effective_uid()?)?;
    let receiver = super::receivers()
        .await
        .into_iter()
        .map(|(receiver, _)| receiver)
        .find(|receiver| receiver.conversation.as_deref() == Some(conversation))?;
    let daemon = receiver.connection.as_ref()?.daemon;
    if !hook_from_daemon(caller, daemon) {
        return None;
    }
    let proof =
        original_notice_proof(conversation, invocation.notice().to_owned(), reference).await?;
    if !proof.started || !hook_from_daemon(caller, daemon) {
        return None;
    }
    crate::hook_receipts::forward_shared_receipt(&receiver, reference, deadline)
        .await
        .ok()
}

async fn original_notice_proof(
    conversation: &str,
    notice: String,
    reference: &str,
) -> Option<HistoryProof> {
    let history = history_path(conversation)?;
    let reference = reference.to_owned();
    tokio::task::spawn_blocking(move || {
        let read = tail(&history, None)?;
        Some(inspect_history(&read, &notice, &reference, None))
    })
    .await
    .ok()?
}

async fn confirm_history(pending: Arc<PendingNotice>, body: Arc<str>, invocation: u64) {
    use crate::hook_receipts::{HookForwardFailure, forward_shared_receipt};

    let mut interval = tokio::time::interval(std::time::Duration::from_millis(200));
    while notice_live(pending.deadline, *pending.cancelled.borrow())
        && tokio::time::timeout_at(pending.deadline.into(), interval.tick())
            .await
            .is_ok()
    {
        if pending
            .worker
            .lock()
            .expect("pending notice Worker")
            .is_none()
        {
            return;
        }
        let observation = Arc::clone(&pending);
        let body = body.clone();
        let proof = tokio::task::spawn_blocking(move || {
            tail(&observation.history, observation.history_cursor).map(|history| {
                inspect_history(
                    &history,
                    &observation.notice,
                    &observation.reference,
                    Some(&body),
                )
            })
        })
        .await;
        let Ok(Some(proof)) = proof else {
            continue;
        };
        if proof.finished {
            // A completed notice turn can release the conversation even when
            // the hook response was lost. Completion alone proves no receipt.
            pending
                .releasable_invocation
                .store(invocation, Ordering::Release);
        }
        if proof.started
            && for_window(&pending.receiver.target).await.as_ref() == Some(&pending.receiver)
            && !*pending.cancelled.borrow()
        {
            // The acknowledgement means the Receipt survives delivery Worker replacement.
            match forward_shared_receipt(
                &pending.receiver,
                &pending.reference,
                pending.deadline.into(),
            )
            .await
            {
                Ok(()) => {
                    pending
                        .releasable_invocation
                        .store(invocation, Ordering::Release);
                    return;
                }
                Err(HookForwardFailure::SessionMismatch) => return,
                Err(_) => {}
            }
        }
    }
}

fn hook_from_daemon(caller: shared::Process, daemon: shared::Process) -> bool {
    let Some(uid) = worker_effective_uid() else {
        return false;
    };
    if shared::Process::read(caller.pid, uid) != Some(caller) {
        return false;
    }
    let mut pid = caller.pid;
    for _ in 0..8 {
        let Some(info) = process_info(pid).filter(|info| info.uid == uid && !info.exited) else {
            return false;
        };
        if pid == daemon.pid {
            return info.generation == daemon.generation && role(pid) == Some(true);
        }
        if pid <= 1 || role(pid).is_some() {
            return false;
        }
        pid = info.parent;
    }
    false
}

#[derive(Default)]
struct HistoryProof {
    started: bool,
    finished: bool,
    saw_notice: bool,
}

/// Inspect only the exact notice in the independently verified conversation.
fn inspect_history(
    history: &str,
    notice: &str,
    reference: &str,
    body: Option<&str>,
) -> HistoryProof {
    let marker = azami_message::DeliveryFrame::append_reference("", reference);
    let mut proof = HistoryProof::default();
    let mut selected = false;
    let mut annotated = false;
    for line in history.lines() {
        let Ok(row) = serde_json::from_str::<serde_json::Value>(line) else {
            selected = false;
            annotated = false;
            continue;
        };
        let Some(kind) = row["type"].as_str().filter(|kind| !kind.is_empty()) else {
            selected = false;
            annotated = false;
            continue;
        };
        let Some(content) = row["content"].as_str() else {
            if kind == "USER_INPUT" {
                selected = false;
                annotated = false;
            }
            continue;
        };
        match kind {
            "USER_INPUT" => {
                let input = user_request_text(content).unwrap_or(content);
                if annotated
                    && match body {
                        Some(expected) => matches_body(input, expected),
                        None => azami_message::DeliveryFrame::reference(input) == Some(reference),
                    }
                {
                    proof.started = true;
                } else {
                    selected = input == notice;
                    proof.saw_notice |= selected;
                }
                annotated = false;
            }
            "SYSTEM_MESSAGE" if selected && matches_annotation(content, marker.trim_start()) => {
                annotated = true;
            }
            "PLANNER_RESPONSE" => {
                proof.finished |= selected;
                selected = false;
                annotated = false;
            }
            _ => {}
        }
    }
    proof
}

fn user_request_text(content: &str) -> Option<&str> {
    let (input, context) = content
        .trim_start()
        .strip_prefix("<USER_REQUEST>\n")?
        .rsplit_once("\n</USER_REQUEST>")?;
    let context = context.trim();
    if context.is_empty() {
        return Some(input);
    }
    // Context is recorded outside the request. It cannot supply body evidence.
    let (_, settings) = context
        .strip_prefix("<ADDITIONAL_METADATA>")?
        .split_once("</ADDITIONAL_METADATA>")?;
    let settings = settings.trim();
    (settings.is_empty()
        || settings
            .strip_prefix("<USER_SETTINGS_CHANGE>")
            .and_then(|change| change.strip_suffix("</USER_SETTINGS_CHANGE>"))
            .is_some())
    .then_some(input)
}

fn matches_annotation(content: &str, marker: &str) -> bool {
    content == marker
        || content
            .trim_end()
            .strip_suffix("\n</SYSTEM_MESSAGE>")
            .and_then(|wrapped| wrapped.rsplit_once("<SYSTEM_MESSAGE>\n"))
            .is_some_and(|(preamble, input)| {
                let input = input
                    .strip_prefix(
                        "The following system message was injected by a PreInvocation hook:\n",
                    )
                    .unwrap_or(input);
                (preamble.is_empty() || preamble.ends_with('\n')) && input == marker
            })
}

fn matches_body(observed: &str, expected: &str) -> bool {
    if observed == expected {
        return true;
    }
    let Some((head, omitted)) = observed.split_once("<truncated ") else {
        return false;
    };
    let Some((bytes, tail)) = omitted.split_once(" bytes>") else {
        return false;
    };
    let Ok(bytes) = bytes.parse::<usize>() else {
        return false;
    };
    !head.is_empty()
        && !tail.is_empty()
        && expected
            .strip_prefix(head)
            .and_then(|rest| rest.strip_suffix(tail))
            .is_some_and(|middle| middle.len() == bytes && bytes > 0)
}

/// Hold an admitted Task body that no hook has taken.
#[cfg(test)]
pub(crate) fn hold_untaken_task(worker: &azami_client::ConnectedWorker, delivery_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    let receiver = SharedReceiver {
        target: azami_plugin::TargetId("window".into()),
        conversation: Some("conversation".into()),
        receiver: shared::Process {
            pid: std::process::id(),
            generation: std::num::NonZeroU64::MIN,
        },
        connection: None,
        fresh_window: false,
    };
    let pending = PendingNotice {
        receiver,
        notice: String::new(),
        response: Mutex::new(Some(serde_json::json!({}))),
        deadline,
        observed_deadline: None,
        release_after: deadline,
        cancelled: watch::channel(false).1,
        reference: String::new(),
        history: PathBuf::new(),
        history_cursor: None,
        previous_status: 0,
        worker: Mutex::new(None),
        admission: Some(NoticeAdmission {
            node: worker.node_id().to_owned(),
            generation: worker.generation().to_owned(),
            delivery_id: delivery_id.to_owned(),
            event_id: "event:admission".into(),
        }),
        sender: Mutex::new(None),
        releasable_invocation: AtomicU64::new(0),
        held_delivery: AtomicBool::new(false),
    };
    PENDING
        .lock()
        .expect("pending notice")
        .insert("conversation".into(), Arc::new(pending));
}

#[cfg(test)]
mod tests {
    use super::{
        HistoryCursor, NoticeAdmission, inspect_history, report_withdrawn, stop_report_deadline,
        tail, take_live_response, withdraw_response,
    };
    use serde_json::json;
    use std::{
        io::Write as _,
        os::unix::fs::MetadataExt as _,
        sync::Mutex,
        time::{Duration, Instant},
    };
    use tokio::sync::watch;

    #[test]
    fn stopping_withdraws_only_an_untaken_task_body() {
        let admission = NoticeAdmission {
            node: "node".into(),
            generation: "generation".into(),
            delivery_id: "delivery:task".into(),
            event_id: "event:admission".into(),
        };
        let untaken = || Mutex::new(Some(serde_json::json!({})));
        let (_cancel, cancelled) = watch::channel(false);
        let taken_by_hook = |response: &Mutex<Option<serde_json::Value>>| {
            take_live_response(
                response,
                Instant::now() + Duration::from_secs(8),
                &cancelled,
                azami_client::suspend_aware_now().unwrap()
                    + crate::hook_receipts::HOOK_RECEIPT_BUDGET,
            )
        };

        let task = untaken();
        let withdrawn = withdraw_response(&task, Some(&admission), "node").unwrap();
        assert_eq!(withdrawn.delivery_id, "delivery:task");
        assert!(taken_by_hook(&task).is_none(), "a late hook got the body");
        assert!(withdraw_response(&task, Some(&admission), "node").is_none());

        let started = untaken();
        assert!(taken_by_hook(&started).is_some());
        assert!(withdraw_response(&started, Some(&admission), "node").is_none());

        let message = untaken();
        assert!(withdraw_response(&message, None, "node").is_none());
        let other_node = untaken();
        assert!(withdraw_response(&other_node, Some(&admission), "other").is_none());
        for response in [message, other_node] {
            assert!(taken_by_hook(&response).is_some());
        }
    }

    #[test]
    fn a_stop_report_ends_within_the_time_allowed_to_stop() {
        let stopped = Instant::now();
        let after = |millis| stopped + Duration::from_millis(millis);
        for (delivery_ended, until) in [
            (0, Some(2_000)),
            (5_000, Some(7_000)),
            (6_500, Some(7_000)),
            (7_000, None),
            (20_000, None),
        ] {
            assert_eq!(
                stop_report_deadline(stopped, after(delivery_ended)),
                until.map(after),
                "delivery ended {delivery_ended} ms after the stop request"
            );
        }
    }

    #[tokio::test]
    async fn a_server_that_never_answers_cannot_delay_the_stop() {
        let (worker, server) = crate::delivery::tests::connect_fixture_worker_with_reply_gate(
            vec![(
                "/azami.v1.WorkerService/ReportDeliveryDeferral",
                "200 OK",
                "application/proto",
                Vec::new(),
            )],
            crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
            |_| Duration::ZERO,
            "generation",
            |index| async move {
                if index > 0 {
                    std::future::pending::<()>().await;
                }
            },
            20_000,
        )
        .await;
        let admission = NoticeAdmission {
            node: "node".into(),
            generation: "generation".into(),
            delivery_id: "delivery:task".into(),
            event_id: "event:admission".into(),
        };
        let started = Instant::now();
        report_withdrawn(
            &worker,
            vec![(admission, None)],
            started + Duration::from_millis(200),
        )
        .await;
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(200) && elapsed < Duration::from_secs(2),
            "the report held the stop for {elapsed:?}"
        );
        server.abort();
    }

    #[tokio::test]
    async fn a_new_connection_reports_what_a_silent_one_holds() {
        let path = "/azami.v1.WorkerService/ReportDeliveryDeferral";
        let asked = std::sync::Arc::new(tokio::sync::Notify::new());
        let connect = async |generation, silent: bool| {
            let asked = asked.clone();
            crate::delivery::tests::connect_fixture_worker_with_reply_gate(
                vec![(
                    path,
                    "200 OK",
                    "application/proto",
                    b"\x0a\x08deferred".to_vec(),
                )],
                crate::delivery::tests::FIXTURE_DELIVERY_CAPABILITIES,
                |_| Duration::ZERO,
                generation,
                move |index| {
                    let asked = asked.clone();
                    async move {
                        if silent && index > 0 {
                            asked.notify_one();
                            std::future::pending::<()>().await;
                        }
                    }
                },
                20_000,
            )
            .await
        };
        let (silent, held) = connect("first", true).await;
        let (live, answered) = connect("second", false).await;
        let admission = NoticeAdmission {
            node: "node".into(),
            generation: "first".into(),
            delivery_id: "delivery:task".into(),
            event_id: "event:admission".into(),
        };
        super::connect_notice_worker(&silent);
        let until = Instant::now() + Duration::from_secs(5);
        let report = tokio::spawn(super::report_unclaimed(admission, until));
        tokio::time::timeout_at(until.into(), asked.notified())
            .await
            .expect("the silent connection gets the first report");
        super::connect_notice_worker(&live);
        let bodies = tokio::time::timeout_at(until.into(), answered)
            .await
            .expect("the new connection gets the report")
            .unwrap();
        assert!(bodies[0].windows(13).any(|part| part == b"delivery:task"));
        report.await.unwrap();
        held.abort();
    }

    #[test]
    fn a_late_hook_cannot_take_an_expired_or_cancelled_response() {
        let body = json!({"injectSteps": [{"userMessage": "Reserved body"}]});
        let response = Mutex::new(Some(body.clone()));
        let (control, cancelled) = watch::channel(false);
        let now = Instant::now();
        let budget = crate::hook_receipts::HOOK_RECEIPT_BUDGET;
        let live_hook = || azami_client::suspend_aware_now().unwrap() + budget;
        let expired_hook = azami_client::suspend_aware_now().unwrap();
        let deadline = now + budget;
        let take =
            |deadline, expires| super::take_live_response(&response, deadline, &cancelled, expires);

        assert_eq!(take(now, live_hook()), None, "expired reservation");
        assert_eq!(take(deadline, expired_hook), None, "expired hook");

        // Cancellation leaves the reservation and its response present until
        // cleanup. The authenticated handler still must return no body.
        control.send_replace(true);
        assert_eq!(take(deadline, live_hook()), None, "cancelled reservation");
        assert_eq!(*response.lock().unwrap(), Some(body));

        let (control, live) = watch::channel(false);
        let deadline = Instant::now() + budget;
        assert!(super::take_live_response(&response, deadline, &live, live_hook()).is_some());
        assert!(super::take_live_response(&response, deadline, &live, live_hook()).is_none());
        drop(control);
    }

    #[test]
    fn a_notice_check_leaves_the_map_unlocked_and_preserves_a_new_reservation() {
        let original = std::sync::Arc::new(1);
        let replacement = std::sync::Arc::new(1);
        let notices = std::sync::Mutex::new(std::collections::HashMap::from([
            ("replaced".to_owned(), original.clone()),
            ("expired".to_owned(), original),
        ]));
        let removed = super::prune_notices(&notices, |id, pending| {
            assert_eq!(*pending, 1);
            let mut current = notices.try_lock().expect("notice checks hold no map lock");
            if id == "replaced" {
                current.insert(id.to_owned(), replacement.clone());
            }
            false
        });
        assert_eq!(removed.len(), 1, "only the unchanged reservation ended");
        let current = notices.into_inner().unwrap();
        assert!(!current.contains_key("expired"));
        assert!(std::sync::Arc::ptr_eq(&current["replaced"], &replacement));
    }

    #[test]
    fn a_notice_and_annotation_alone_do_not_confirm_delivery() {
        let notice = "Azami Message 1234abcd.";
        let reference = "1bcdef12";
        let body = "Beginning. Private middle. End.";
        let marker = azami_message::DeliveryFrame::append_reference("", reference);
        let input = json!({"type":"USER_INPUT","content":notice});
        let marker = json!({"type":"SYSTEM_MESSAGE","content":marker.trim_start()});
        let delivered = json!({"type":"USER_INPUT","content":body});
        let clipped = json!({"type":"USER_INPUT","content":"Beginning. <truncated 15 bytes> End."});
        let intervening = json!({"type":"PLANNER_RESPONSE","content":"A separate turn"});
        let recorded_in_history =
            |history: &str| inspect_history(history, notice, reference, Some(body)).started;
        assert!(!recorded_in_history(&format!("{input}\n{marker}")));
        assert!(!recorded_in_history(&format!("{input}\n{delivered}")));
        let lost = format!("{input}\n{marker}\n{intervening}\n{delivered}");
        assert!(!recorded_in_history(&lost));
        assert!(inspect_history(&lost, notice, reference, Some(body)).finished);
        assert!(recorded_in_history(&format!(
            "{input}\n{marker}\n{delivered}"
        )));
        assert!(recorded_in_history(&format!(
            "{input}\n{marker}\n{clipped}"
        )));
    }

    #[test]
    fn history_confirms_the_exact_delivery_inside_provider_envelopes() {
        let notice = "Azami Message message:message-write-1234abcd.";
        let reference = "1bcdef12";
        let body = azami_message::DeliveryFrame::append_reference("Message body.", reference);
        let marker = azami_message::DeliveryFrame::append_reference("", reference);
        let request = |text, suffix| {
            json!({"type":"USER_INPUT","content":format!(
                "<USER_REQUEST>\n{text}\n</USER_REQUEST>\n\n{suffix}"
            )})
        };
        let metadata = "<ADDITIONAL_METADATA>\nTerminal context.\n</ADDITIONAL_METADATA>";
        let input = request(
            notice,
            format!(
                "{metadata}\n<USER_SETTINGS_CHANGE>\nSettings context.\n</USER_SETTINGS_CHANGE>"
            ),
        );
        let delivered = request(body.as_str(), metadata.into());
        let system = |text: &str| {
            json!({"type":"SYSTEM_MESSAGE","content":format!(
                "Hook provided a <SYSTEM_MESSAGE> block.\n<SYSTEM_MESSAGE>\n{text}\n</SYSTEM_MESSAGE>"
            )})
        };
        let annotation = system(&format!(
            "The following system message was injected by a PreInvocation hook:\n{}",
            marker.trim_start()
        ));
        let history = format!("{input}\n{annotation}\n{delivered}");
        assert!(inspect_history(&history, notice, reference, Some(&body)).started);
        assert!(inspect_history(&history, notice, reference, None).started);

        let unstructured_marker = json!({"type":"SYSTEM_MESSAGE","content":format!(
            "A mention of the marker:\n{}", marker.trim_start()
        )});
        let wrong_annotation = format!("{input}\n{unstructured_marker}\n{delivered}");
        assert!(!inspect_history(&wrong_annotation, notice, reference, Some(&body)).started);
        let different_header = system(&format!(
            "An unrelated system message:\n{}",
            marker.trim_start()
        ));
        assert!(
            !inspect_history(
                &format!("{input}\n{different_header}\n{delivered}"),
                notice,
                reference,
                Some(&body)
            )
            .started
        );
        let wrong_body = request(
            "Different body.",
            format!("<ADDITIONAL_METADATA>\n{body}\n</ADDITIONAL_METADATA>"),
        );
        let wrong_history = format!("{input}\n{annotation}\n{wrong_body}");
        assert!(!inspect_history(&wrong_history, notice, reference, Some(&body)).started);
        assert!(!inspect_history(&wrong_history, notice, reference, None).started);
        let arbitrary_suffix = request(body.as_str(), "Unknown suffix.".into());
        let wrong_history = format!("{input}\n{annotation}\n{arbitrary_suffix}");
        assert!(!inspect_history(&wrong_history, notice, reference, Some(&body)).started);
    }

    #[test]
    fn history_reads_a_bounded_suffix_after_the_original_position() {
        let mut history = tempfile::NamedTempFile::new().unwrap();
        let old_line = "{\"type\":\"PLANNER_RESPONSE\",\"content\":\"An earlier turn.\"}\n";
        let earlier = old_line.repeat(100_000);
        history.write_all(earlier.as_bytes()).unwrap();
        let metadata = history.as_file().metadata().unwrap();
        let cursor = HistoryCursor {
            device: metadata.dev(),
            inode: metadata.ino(),
            offset: metadata.len(),
        };

        let empty = tail(history.path(), Some(cursor)).unwrap();
        assert!(empty.is_empty());
        history.write_all(old_line.as_bytes()).unwrap();
        let suffix = tail(history.path(), Some(cursor)).unwrap();
        assert_eq!(suffix, old_line.trim_end());
        println!(
            "history before cursor: {} bytes; suffix read: {} bytes",
            cursor.offset,
            old_line.len()
        );

        let broken =
            format!("{{\"type\":\"USER_INPUT\",\"content\":\"notice\"}}\ninvalid json\n{old_line}");
        assert!(!inspect_history(&broken, "notice", "abcd1234", None).finished);
        history.write_all(b"{\"type\":\"USER_IN").unwrap();
        assert_eq!(
            tail(history.path(), Some(cursor)).unwrap(),
            old_line.trim_end()
        );
        history.write_all(b"PUT\"}\n").unwrap();
        history.write_all(earlier.as_bytes()).unwrap();
        let bounded = tail(history.path(), Some(cursor)).unwrap();
        assert!(bounded.len() <= 256 * 1024);
        assert!(bounded.lines().all(|line| line == old_line.trim_end()));
    }

    #[test]
    fn inline_and_reference_notices_explain_the_provider_approval_flow() {
        use crate::hook_receipts::ANTIGRAVITY_HOOK_RESPONSE_LIMIT;
        let oversized = "x".repeat(ANTIGRAVITY_HOOK_RESPONSE_LIMIT);
        for body in ["Task instructions", oversized.as_str()] {
            let response = super::notice_response(body, "Read the Task.", None, "abcd1234");
            let steps = response["injectSteps"].as_array().unwrap();
            let guidance = steps.last().unwrap()["systemMessage"]["systemMessage"]
                .as_str()
                .unwrap();
            assert!(
                guidance.contains("outside the terminal sandbox"),
                "{response}"
            );
            assert!(guidance.contains("approval"), "{response}");
            let expected = if body == oversized {
                azami_message::DeliveryFrame::append_reference("Read the Task.", "abcd1234")
            } else {
                body.to_owned()
            };
            assert_eq!(steps[1]["userMessage"], expected);
        }
    }

    #[test]
    fn restart_proof_accepts_a_full_task_when_its_identity_does_not_fit() {
        use crate::hook_receipts::ANTIGRAVITY_HOOK_RESPONSE_LIMIT as LIMIT;
        use azami_message::DeliveryFrame;

        let notice = "Azami Task (delivery abcd1234).";
        let reference = "abcd1234";
        let guidance = "Find the Task with azami task list.";
        let identity = Some("Task identity annotation");
        let empty = DeliveryFrame::append_reference("", reference);
        let baseline = super::notice_response(&empty, guidance, None, reference);
        let payload_bytes = LIMIT - serde_json::to_vec(&baseline).unwrap().len();
        let body = DeliveryFrame::append_reference(&"x".repeat(payload_bytes), reference);
        let short = super::notice_response(&empty, guidance, identity, reference);
        assert_eq!(short["injectSteps"].as_array().unwrap().len(), 4);

        let response = super::notice_response(&body, guidance, identity, reference);
        assert_eq!(serde_json::to_vec(&response).unwrap().len(), LIMIT);
        let steps = response["injectSteps"].as_array().unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1]["userMessage"], body);
        let notice_row = json!({"type":"USER_INPUT","content":notice});
        let marker =
            json!({"type":"SYSTEM_MESSAGE","content":steps[0]["systemMessage"]["systemMessage"]});
        let input = json!({"type":"USER_INPUT","content":steps[1]["userMessage"]});
        let history = format!("{notice_row}\n{marker}\n{input}");
        assert!(inspect_history(&history, notice, reference, Some(&body)).started);
        assert!(inspect_history(&history, notice, reference, None).started);
    }

    #[test]
    fn restart_proof_uses_the_original_notice_and_reference_in_one_turn() {
        let notice = "Azami Task (delivery abcd1234).";
        let reference = "abcd1234";
        let frame =
            |body, reference| azami_message::DeliveryFrame::append_reference(body, reference);
        let notice_row = json!({"type":"USER_INPUT","content":notice});
        let marker = json!({"type":"SYSTEM_MESSAGE","content":frame("", reference).trim_start()});
        let guidance = frame("Find the Task with azami task list.", reference);
        let body = json!({"type":"USER_INPUT","content":guidance});
        let unrelated = json!({"type":"USER_INPUT","content":frame("Another Task", "1234abcd")});
        let ended = json!({"type":"PLANNER_RESPONSE","content":"Done."});
        let proof = |text: &str| inspect_history(text, notice, reference, None);
        let delivered = format!("{notice_row}\n{marker}\n{body}");
        assert!(inspect_history(&delivered, notice, reference, Some(&guidance)).started);
        assert!(proof(&delivered).started);
        for input in [
            format!("{notice_row}\n{marker}"),
            format!("{marker}\n{body}"),
            format!("{notice_row}\n{body}"),
            format!("{notice_row}\n{marker}\n{unrelated}"),
            format!("{notice_row}\n{marker}\n{ended}\n{body}"),
        ] {
            assert!(!proof(&input).started);
        }
    }
}
