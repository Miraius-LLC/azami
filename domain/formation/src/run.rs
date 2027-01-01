use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{FormationDefinition, MemberId, Role, RoleId, Task, TaskId};

mod cancellation;
use cancellation::CancellationNotice;
pub use cancellation::CancellationNoticeSummary;
#[cfg(any(test, feature = "test-fixtures"))]
pub use cancellation::{
    begin_cancellation_summary_projection_count, count_cancellation_summary_projections,
    take_cancellation_summary_projection_count,
};
mod recovery;
mod seating;
pub use recovery::{
    DeliveryRecoveryOutcome, DeliveryRecoveryProof, DeliveryRecoverySummary, TaskDeliveryFailure,
    WindowTaskOrder, WindowTaskProbe, WindowTaskProbeKind,
};

pub use seating::{SeatBinding, SeatingActor, SeatingChange, SeatingError, SeatingPlanError};

/// Identifier of one execution of a Formation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RunId(pub String);

/// The validated definition and version facts captured at Run start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStart {
    pub definition: FormationDefinition,
    pub definition_digest: String,
    pub azami_version: String,
    pub policy_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enrolled_create: Option<EnrolledCreate>,
}

/// Verified origin of an enrolled Team creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrolledCreate {
    pub node_id: String,
    pub pane_id: String,
    pub intent_digest: [u8; 32],
}

/// Identifier of a report within a Run.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReportId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Progress,
    Result,
}

/// Report metadata retained independently of the report body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub id: ReportId,
    pub kind: ReportKind,
    pub by: MemberId,
}

/// Stable identifier of one Delivery, also used by its registration Event.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeliveryId(pub String);

/// The stage supported by a Worker receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryReceiptStage {
    Received,
    TurnStarted,
}

/// The component that observed a receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryReceiptSource {
    Worker,
    AgentHook,
    OwnedProvider,
}

/// Correlation evidence for an agent hook. The plaintext token stays local.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryHookEvidence {
    pub session_id: String,
    pub token_digest: [u8; 32],
}

/// Evidence recorded when binding a Delivery to its receiving session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryBindEvidence {
    NativeHook {
        session_id: String,
        token_digest: [u8; 32],
        native_session_id: Option<String>,
    },
    Owned {
        session_id: String,
        revision_digest: [u8; 32],
    },
}

impl DeliveryBindEvidence {
    #[must_use]
    pub fn native(hook: DeliveryHookEvidence, native_session_id: Option<String>) -> Self {
        Self::NativeHook {
            session_id: hook.session_id,
            token_digest: hook.token_digest,
            native_session_id,
        }
    }

    #[must_use]
    pub fn session_id(&self) -> &str {
        match self {
            Self::NativeHook { session_id, .. } | Self::Owned { session_id, .. } => session_id,
        }
    }

    #[must_use]
    pub const fn route(&self) -> DeliveryRoute {
        match self {
            Self::NativeHook { .. } => DeliveryRoute::Native,
            Self::Owned { .. } => DeliveryRoute::Owned,
        }
    }

    fn permits_new_input(&self) -> bool {
        match self {
            Self::NativeHook {
                native_session_id, ..
            } => native_session_id.is_some(),
            Self::Owned { .. } => true,
        }
    }
}

/// The route established by a verified offer or a recorded Bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryRoute {
    Native,
    Owned,
}

/// Correlation from a verified owned provider connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedDeliveryEvidence {
    pub session_id: String,
    pub bind_event_id: String,
    pub admission_event_id: String,
    pub admission_generation: String,
    pub turn_id: String,
}

/// A recorded receipt. Both timestamps use Unix milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryReceiptRecord {
    pub event_id: String,
    pub occurred_at: i64,
    pub source_at: Option<i64>,
    pub stage: DeliveryReceiptStage,
    pub source: DeliveryReceiptSource,
    pub after_run_end: bool,
}

/// Why an offered Delivery remains pending before input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryDeferralReason {
    WorkerUnavailable,
    BindingChanged,
    NoEligibleNativeRoute,
    WorkerAtCapacity,
    ObservationUnavailable,
    PayloadTooLarge,
    WorkerCancellationUnsupported,
    WorkerOffline,
    WorkerMaintenance,
    WorkerIncompatible,
    WorkerQueueFull,
    NativeExecutableMissing,
    NativeAgentUnsupported,
    NativeSocketMissing,
    CodexThreadMissing,
    AwaitingFirstTurn,
}

impl DeliveryDeferralReason {
    /// Base reason understood by older readers and used for recovery decisions.
    pub const fn without_detail(self) -> Self {
        match self {
            Self::WorkerOffline
            | Self::WorkerMaintenance
            | Self::WorkerIncompatible
            | Self::WorkerQueueFull => Self::WorkerUnavailable,
            Self::NativeExecutableMissing
            | Self::NativeAgentUnsupported
            | Self::NativeSocketMissing
            | Self::CodexThreadMissing
            | Self::AwaitingFirstTurn => Self::NoEligibleNativeRoute,
            other => other,
        }
    }

    pub fn has_detail(self) -> bool {
        self.without_detail() != self
    }
}

/// A verified native route selected before the sole input attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryNativeRoute {
    SessionQueue,
    SessionSocket,
    Owned,
}

impl DeliveryNativeRoute {
    #[must_use]
    pub const fn delivery_route(self) -> DeliveryRoute {
        match self {
            Self::SessionQueue | Self::SessionSocket => DeliveryRoute::Native,
            Self::Owned => DeliveryRoute::Owned,
        }
    }
}

/// The Worker established that the selected route sent no input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryNonSubmissionReason {
    DeadlineExpired,
    SessionMismatch,
    RejectedBeforeInput,
    Unavailable,
    /// The notice asked the agent to fetch its body, and its deadline passed first.
    NoticeExpired,
}

/// Durable details for a verified non-submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeliveryNonSubmission {
    pub route: DeliveryNativeRoute,
    pub reason: DeliveryNonSubmissionReason,
}

/// A report of no input, tied to its original admission when one exists.
#[derive(Debug, Clone, Copy)]
pub struct DeliveryNonSubmissionReport<'a> {
    pub admission_event_id: Option<&'a str>,
    /// The admitting generation, when reported on a later connection.
    pub admission_generation: Option<&'a str>,
    pub details: DeliveryNonSubmission,
}

/// The live offer generation and saved binding required for admission.
pub struct DeliveryInputBinding<'a> {
    pub generation: &'a str,
    pub expected_session_id: &'a str,
    pub bind_event_id: &'a str,
}

/// Facts persisted when the only native input attempt is admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryInputAdmission {
    pub generation: String,
    pub expected_session_id: String,
    pub bind_event_id: String,
    pub abandon_after_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeliveryState {
    registered_at: usize,
    task: Option<TaskId>,
    task_generation: usize,
    deferred: Option<DeliveryDeferralReason>,
    predecessor: Option<DeliveryId>,
    successor: Option<DeliveryId>,
    non_submission: Option<(String, DeliveryNonSubmission)>,
    recovery_outcome: Option<DeliveryRecoveryOutcome>,
    offered_generation: Option<String>,
    fenced_generations: HashSet<String>,
    destination: SeatBinding,
    retired: bool,
    bound: Option<DeliveryBindEvidence>,
    input: Option<DeliveryInputAdmission>,
    input_abandoned: bool,
    notice_retry: Option<(u32, i64, bool)>,
    receipts: Vec<DeliveryReceiptRecord>,
}

impl DeliveryState {
    fn new(task: Option<TaskId>, task_generation: usize, destination: SeatBinding) -> Self {
        Self {
            registered_at: 0,
            task,
            task_generation,
            deferred: None,
            predecessor: None,
            successor: None,
            non_submission: None,
            recovery_outcome: None,
            offered_generation: None,
            fenced_generations: HashSet::new(),
            destination,
            retired: false,
            bound: None,
            input: None,
            input_abandoned: false,
            notice_retry: None,
            receipts: Vec::new(),
        }
    }
    fn input_unresolved(&self) -> bool {
        self.input.is_some()
            && self.deferred.is_none()
            && !self.input_abandoned
            && self.receipts.is_empty()
    }
}

/// The domain facts from a lifecycle Event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEvent {
    pub run: RunId,
    pub transition: RunTransition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunTransition {
    // Start facts occur once per Team. Keep them out of every Event slot.
    Start(Box<RunStart>),
    StartWithSeating {
        start: Box<RunStart>,
        operator_id: String,
        communication_tag: Option<String>,
        source_run: Option<RunId>,
        seats: usize,
        name: Option<crate::TeamName>,
    },
    TeamRenamed {
        operator_id: String,
        previous: Option<crate::TeamName>,
        name: crate::TeamName,
        placement_event_id: Option<String>,
    },
    RolesAdded {
        roles: Vec<RoleId>,
        intent_digest: [u8; 32],
        actor_binding: Option<SeatBinding>,
    },
    SeatingPlanApplied {
        entries: usize,
    },
    End,
    ChangeSeat(SeatingChange),
    MemberSessionAttached {
        member: MemberId,
        window_id: String,
        session_id: String,
    },
    MemberRebound {
        member: MemberId,
        previous_placement: String,
        coordinator_placement: String,
        destination: SeatBinding,
        binding_revision: String,
        administrator_recovery: bool,
    },
    SeatingHandover {
        task: TaskId,
        successor: MemberId,
        by: Option<MemberId>,
    },
    /// A new Member may take over an occupied Role.
    SeatMember {
        member: MemberId,
        role: RoleId,
    },
    IssueTask {
        by: MemberId,
        task: Task,
    },
    /// Transfers open work to the new occupant of the assignee's Role.
    HandoverTask {
        by: MemberId,
        task: TaskId,
        successor: MemberId,
    },
    AcknowledgeTask {
        by: MemberId,
        task: TaskId,
    },
    RecordReport {
        task: TaskId,
        report: Report,
    },
    RetryMessageNotice {
        delivery: DeliveryId,
        generation: String,
        attempt: u32,
        retry_at_ms: i64,
        codex_thread_missing: bool,
    },
    RegisterMessageNotice {
        delivery: DeliveryId,
        member: MemberId,
        destination: SeatBinding,
    },
    RegisterCancellationNotice {
        delivery: DeliveryId,
        task: TaskId,
        member: MemberId,
        destination: Option<SeatBinding>,
    },
    RegisterDelivery {
        delivery: DeliveryId,
        task: TaskId,
        destination: SeatBinding,
    },
    RegisterDeliverySuccessor {
        delivery: DeliveryId,
        predecessor: DeliveryId,
    },
    RebindMessageNotice {
        delivery: DeliveryId,
        predecessor: DeliveryId,
        destination: SeatBinding,
        source_pane: Option<String>,
    },
    RegisterReboundDelivery {
        delivery: DeliveryId,
        predecessor: DeliveryId,
        destination: SeatBinding,
        before_admission: bool,
    },
    RecordDeliveryRecovery {
        delivery: DeliveryId,
        outcome: DeliveryRecoveryOutcome,
    },
    ReserveDeliveryOffer {
        delivery: DeliveryId,
        generation: String,
    },
    ReserveFencedDeliveryOffer {
        delivery: DeliveryId,
        generation: String,
        previous_generation: Option<String>,
    },
    DeferDelivery {
        delivery: DeliveryId,
        generation: Option<String>,
        reason: DeliveryDeferralReason,
    },
    BindDeliverySession {
        delivery: DeliveryId,
        evidence: DeliveryBindEvidence,
    },
    RecordDeliveryReceipt {
        delivery: DeliveryId,
        receipt: DeliveryReceiptRecord,
        hook_evidence: Option<DeliveryHookEvidence>,
        owned_evidence: Option<OwnedDeliveryEvidence>,
    },
    AdmitDeliveryInput {
        delivery: DeliveryId,
        admission: DeliveryInputAdmission,
    },
    ConfirmDeliveryNoInput {
        delivery: DeliveryId,
        generation: String,
        admission_event_id: Option<String>,
        details: DeliveryNonSubmission,
    },
    AbandonDeliveryInput {
        delivery: DeliveryId,
        reason: String,
        checked_at_ms: i64,
    },
    /// Terminates an Task without accepting a Result Report.
    CancelTask {
        task: TaskId,
        reason: String,
    },
    /// Records the coordinator's acceptance of the result.
    CloseTask {
        by: MemberId,
        task: TaskId,
    },
    /// A private Message was recorded in the correspondence stream.
    RecordMessage {
        by: MemberId,
    },
    /// An Operator recorded a private Message addressed to this Team.
    RecordOperatorMessage {
        operator_id: String,
    },
}

impl RunTransition {
    /// The acting Member recorded by the transition, if it names one.
    pub fn acting_member(&self) -> Option<&MemberId> {
        match self {
            Self::IssueTask { by, .. }
            | Self::HandoverTask { by, .. }
            | Self::AcknowledgeTask { by, .. }
            | Self::CloseTask { by, .. }
            | Self::RecordMessage { by } => Some(by),
            Self::RecordReport { report, .. } => Some(&report.by),
            Self::SeatingHandover { by, .. } => by.as_ref(),
            Self::Start(_)
            | Self::StartWithSeating { .. }
            | Self::TeamRenamed { .. }
            | Self::RolesAdded { .. }
            | Self::SeatingPlanApplied { .. }
            | Self::End
            | Self::ChangeSeat(_)
            | Self::SeatMember { .. }
            | Self::RegisterCancellationNotice { .. }
            | Self::RegisterMessageNotice { .. }
            | Self::RecordOperatorMessage { .. }
            | Self::RetryMessageNotice { .. }
            | Self::RegisterDeliverySuccessor { .. }
            | Self::RebindMessageNotice { .. }
            | Self::RegisterReboundDelivery { .. }
            | Self::MemberRebound { .. }
            | Self::MemberSessionAttached { .. }
            | Self::RecordDeliveryRecovery { .. }
            | Self::RegisterDelivery { .. }
            | Self::ReserveDeliveryOffer { .. }
            | Self::ReserveFencedDeliveryOffer { .. }
            | Self::DeferDelivery { .. }
            | Self::BindDeliverySession { .. }
            | Self::RecordDeliveryReceipt { .. }
            | Self::AdmitDeliveryInput { .. }
            | Self::ConfirmDeliveryNoInput { .. }
            | Self::AbandonDeliveryInput { .. }
            | Self::CancelTask { .. } => None,
        }
    }
}

/// Current state and retained report metadata for one Task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskState {
    task: Task,
    generation: usize,
    acknowledged: bool,
    closed: bool,
    canceled: bool,
    cancellation_reason: Option<String>,
    reports: Vec<Report>,
    current_report_start: usize,
    current_result: bool,
}

impl TaskState {
    pub fn task(&self) -> &Task {
        &self.task
    }

    pub fn is_acknowledged(&self) -> bool {
        self.acknowledged
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled
    }

    /// The recorded reason, if supplied.
    pub fn cancellation_reason(&self) -> Option<&str> {
        self.cancellation_reason.as_deref()
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn reports(&self) -> &[Report] {
        &self.reports
    }

    pub fn has_current_result(&self) -> bool {
        self.current_result
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TransitionError {
    #[error("The seating events do not form a complete valid plan.")]
    InvalidSeatingBatch,
    #[error("The event belongs to another Run.")]
    WrongRun,
    #[error("The Team rename does not match its recorded name or owner.")]
    InvalidTeamRename,
    #[error("The Message sender does not own the Team.")]
    InvalidMessageSender,
    #[error("The Run has already started.")]
    AlreadyStarted,
    #[error("The Run has ended.")]
    RunEnded,
    #[error("The Run has open Assignments.")]
    RunHasOpenTasks,
    #[error(
        "The Formation definition needs a nonblank ID, distinct nonblank Role IDs, and a defined coordinator Role."
    )]
    InvalidFormation,
    #[error("The Role is not defined in the Formation.")]
    UnknownRole,
    #[error("The Member has already been seated in this Run.")]
    DuplicateMember,
    #[error("The target Member does not currently occupy a Role in this Run.")]
    MemberNotSeated,
    #[error("Only the current coordinator can perform this transition.")]
    CoordinatorRequired,
    #[error("The Assignment needs a summary and nonblank acceptance criteria.")]
    InvalidTask,
    #[error("The Assignment identifier already exists in this Run.")]
    DuplicateTask,
    #[error("The Assignment does not exist in this Run.")]
    UnknownTask,
    #[error("Only the currently seated assignee can perform this transition.")]
    AssigneeRequired,
    #[error("The successor must be the new occupant of the assigned Member's Role.")]
    SuccessorRequired,
    #[error("The Assignment has already been acknowledged.")]
    AlreadyAcknowledged,
    #[error("The Assignment is closed.")]
    TaskClosed,
    #[error("A supplied cancellation reason must contain text.")]
    CancellationReasonRequired,
    #[error("The report identifier already exists in this Run.")]
    DuplicateReport,
    #[error("The Delivery does not exist in this Run.")]
    UnknownDelivery,
    #[error("The Delivery identifier already exists in this Run.")]
    DuplicateDelivery,
    #[error("The Delivery destination does not match the current assignment seat.")]
    InvalidDeliveryDestination,
    #[error("The Delivery is already bound to hook evidence.")]
    DeliveryAlreadyBound,
    #[error("The Delivery already has a receipt or a deferral.")]
    DeliveryOutcomeRecorded,
    #[error("The Delivery offer does not belong to this Worker generation.")]
    DeliveryOfferGenerationMismatch,
    #[error("The receipt stage or source does not match its Delivery evidence.")]
    InvalidReceiptEvidence,
    #[error("This receipt stage has already been recorded for the Delivery.")]
    DuplicateReceipt,
    #[error("The Delivery already has an input admission.")]
    DeliveryInputAlreadyAdmitted,
    #[error("A Delivery has admitted input with an unresolved outcome.")]
    DeliveryInputUnresolved { delivery: DeliveryId },
    #[error("The Delivery has no unresolved input admission.")]
    DeliveryInputNotUnresolved,
    #[error("The input admission has not expired.")]
    DeliveryInputLeaseActive { abandon_after_ms: i64 },
    #[error("An unknown input outcome needs a reason.")]
    DeliveryInputReasonRequired,
    #[error("The coordinator needs a result report before closing the Assignment.")]
    ResultRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReplayError {
    #[error("Invalid seating plan at event index {index}: {source}")]
    InvalidSeatingPlan {
        index: usize,
        #[source]
        source: SeatingPlanError,
    },
    #[error("Run history must begin with a start event.")]
    MissingStart,
    #[error("Invalid Run event at index {index}: {source}")]
    InvalidEvent {
        index: usize,
        #[source]
        source: TransitionError,
    },
}

/// The current state derived from the ordered lifecycle Events of a Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    id: RunId,
    start: RunStart,
    added_roles: Vec<Role>,
    operator_id: Option<String>,
    name: Option<crate::TeamName>,
    communication_tag: Option<String>,
    ended: bool,
    member_roles: HashMap<MemberId, RoleId>,
    occupants: HashMap<RoleId, MemberId>,
    seat_bindings: HashMap<MemberId, SeatBinding>,
    tasks: HashMap<TaskId, TaskState>,
    report_ids: HashSet<ReportId>,
    deliveries: HashMap<DeliveryId, DeliveryState>,
    cancellation_notices: HashMap<DeliveryId, CancellationNotice>,
    message_notices: HashMap<DeliveryId, MemberId>,
    event_count: usize,
    last_seating_change: usize,
    last_open_work_change: HashMap<MemberId, usize>,
}

impl Run {
    pub fn start(id: RunId, start: RunStart) -> Result<Self, TransitionError> {
        if !start.definition.is_valid() {
            return Err(TransitionError::InvalidFormation);
        }

        Ok(Self {
            id,
            start,
            added_roles: Vec::new(),
            operator_id: None,
            name: None,
            communication_tag: None,
            ended: false,
            member_roles: HashMap::new(),
            occupants: HashMap::new(),
            seat_bindings: HashMap::new(),
            tasks: HashMap::new(),
            report_ids: HashSet::new(),
            deliveries: HashMap::new(),
            cancellation_notices: HashMap::new(),
            message_notices: HashMap::new(),
            event_count: 1,
            last_seating_change: 0,
            last_open_work_change: HashMap::new(),
        })
    }

    pub fn id(&self) -> &RunId {
        &self.id
    }

    pub fn start_facts(&self) -> &RunStart {
        &self.start
    }

    /// Roles in original definition order, then in committed addition order.
    pub fn effective_roles(&self) -> impl Iterator<Item = &Role> + Clone {
        self.start.definition.roles.iter().chain(&self.added_roles)
    }

    /// Roles introduced after the immutable Formation snapshot.
    pub fn added_roles(&self) -> &[Role] {
        &self.added_roles
    }

    pub fn operator_id(&self) -> Option<&str> {
        self.operator_id.as_deref()
    }

    pub fn name(&self) -> Option<&crate::TeamName> {
        self.name.as_ref()
    }

    /// Whether a recorded termination closed the Run.
    #[must_use]
    pub fn is_ended(&self) -> bool {
        self.ended
    }

    pub fn communication_tag(&self) -> Option<&str> {
        self.communication_tag.as_deref()
    }

    /// Returns the Member's recorded Role, including after a takeover.
    pub fn member_role(&self, member: &MemberId) -> Option<&RoleId> {
        self.member_roles.get(member)
    }

    /// Returns the Member currently seated in the Role.
    pub fn occupant(&self, role: &RoleId) -> Option<&MemberId> {
        self.occupants.get(role)
    }

    pub fn has_open_tasks(&self) -> bool {
        self.tasks.values().any(|state| !state.is_closed())
    }

    /// Check the work that would prevent the Team from closing.
    ///
    /// # Errors
    /// Returns an unresolved input or unfinished Task.
    pub fn close_readiness(&self) -> Result<(), TransitionError> {
        self.require_no_unresolved_input(None)?;
        if self.has_open_tasks() {
            return Err(TransitionError::RunHasOpenTasks);
        }
        Ok(())
    }

    pub fn task(&self, task: &TaskId) -> Option<&TaskState> {
        self.tasks.get(task)
    }

    /// Open Tasks with a Result from their current assignment.
    pub fn tasks_ready_to_close(&self) -> impl Iterator<Item = &Task> {
        self.tasks
            .values()
            .filter(|state| !state.is_closed() && state.has_current_result())
            .map(TaskState::task)
    }

    /// Whether admitted Delivery input still blocks closure.
    pub fn has_unresolved_delivery_input(&self, delivery: &DeliveryId) -> bool {
        self.deliveries
            .get(delivery)
            .is_some_and(DeliveryState::input_unresolved)
    }

    /// The receipt evidence retained for a Delivery.
    pub fn delivery_receipts(&self, delivery: &DeliveryId) -> &[DeliveryReceiptRecord] {
        self.deliveries
            .get(delivery)
            .map_or(&[], |state| state.receipts.as_slice())
    }

    /// Whether the ledger contains evidence recorded after this Run ended.
    pub fn has_late_delivery_receipts(&self) -> bool {
        self.ended
            && self
                .deliveries
                .values()
                .any(|state| state.receipts.iter().any(|receipt| receipt.after_run_end))
    }

    /// Reconstructs a Run from its Events in ledger order.
    ///
    /// An invalid history returns the first failing position as a zero-based
    /// index. An empty history or one without an initial start is rejected.
    pub fn replay(events: &[RunEvent]) -> Result<Self, ReplayError> {
        let first = events.first().ok_or(ReplayError::MissingStart)?;
        let invalid = |index, source| ReplayError::InvalidEvent { index, source };
        let start = match &first.transition {
            RunTransition::Start(start) | RunTransition::StartWithSeating { start, .. } => start,
            _ => return Err(ReplayError::MissingStart),
        };
        let mut run = Self::start(first.run.clone(), start.as_ref().clone())
            .map_err(|source| invalid(0, source))?;
        let mut index = 1;
        if let RunTransition::StartWithSeating {
            operator_id,
            communication_tag,
            seats,
            name,
            ..
        } = &first.transition
        {
            run.operator_id = Some(operator_id.clone());
            run.name = name.clone();
            run.communication_tag = communication_tag.clone();
            index = run.replay_seating_batch(events, index, *seats, true, 0)?;
        }

        run.replay_from(events, index)?;
        Ok(run)
    }

    /// Apply the next complete transactions in a previously validated history.
    /// Discard the projection on error. Error positions are relative to the suffix.
    ///
    /// # Errors
    /// Rejects invalid lifecycle Events and incomplete seating batches.
    pub fn replay_suffix(&mut self, events: &[RunEvent]) -> Result<(), ReplayError> {
        self.replay_from(events, 0)
    }

    fn replay_from(&mut self, events: &[RunEvent], mut index: usize) -> Result<(), ReplayError> {
        let invalid = |index, source| ReplayError::InvalidEvent { index, source };
        let preceding = self.event_count - index;
        while let Some(event) = events.get(index) {
            if event.run != self.id {
                return Err(invalid(index, TransitionError::WrongRun));
            }
            if let RunTransition::RolesAdded { roles, .. } = &event.transition {
                let error = || invalid(index, TransitionError::InvalidSeatingBatch);
                let mut seen = HashSet::new();
                if self.ended
                    || roles.is_empty()
                    || roles.iter().any(|id| {
                        id.0.trim().is_empty()
                            || id.0.chars().any(char::is_control)
                            || !seen.insert(id)
                            || self.effective_roles().any(|role| role.id == *id)
                    })
                {
                    return Err(error());
                }
                let count = roles.len();
                if !matches!(events.get(index + 1), Some(header) if header.run == self.id
                    && header.transition == (RunTransition::SeatingPlanApplied { entries: count }))
                {
                    return Err(error());
                }
                let first = index + 2;
                let seats = events.get(first..first + count).ok_or_else(error)?;
                if !roles.iter().zip(seats).all(|(id, seat)| {
                    matches!(&seat.transition, RunTransition::ChangeSeat(SeatingChange::Add { role, .. }) if role == id)
                }) {
                    return Err(error());
                }
                self.added_roles
                    .extend(roles.iter().cloned().map(|id| Role { id }));
                self.event_count += 1;
                index = self.replay_seating_batch(events, first, count, false, preceding)?;
                continue;
            }

            if let RunTransition::SeatingPlanApplied { entries } = event.transition {
                index = self.replay_seating_batch(events, index + 1, entries, false, preceding)?;
                continue;
            }

            self.apply_event(event, true)
                .map_err(|source| invalid(index, source))?;
            index += 1;
        }
        Ok(())
    }

    fn open_member(&self, id: &TaskId) -> Option<&MemberId> {
        self.task(id)
            .filter(|state| !state.is_closed())
            .map(|state| &state.task.member)
    }

    /// Validates and applies an Event. Rejected Events leave the Run unchanged.
    pub fn apply(&mut self, event: &RunEvent) -> Result<(), TransitionError> {
        self.apply_event(event, false)
    }

    fn apply_event(&mut self, event: &RunEvent, replaying: bool) -> Result<(), TransitionError> {
        if event.run != self.id {
            return Err(TransitionError::WrongRun);
        }
        if self.ended
            && !matches!(&event.transition, RunTransition::RecordDeliveryReceipt { receipt, .. } if receipt.after_run_end)
        {
            return Err(TransitionError::RunEnded);
        }
        let task = match &event.transition {
            RunTransition::IssueTask { task, .. } => Some(&task.id),
            RunTransition::CloseTask { task, .. }
            | RunTransition::CancelTask { task, .. }
            | RunTransition::HandoverTask { task, .. } => Some(task),
            _ => None,
        };
        let previous = task.and_then(|id| self.open_member(id)).cloned();
        self.apply_transition(&event.transition, replaying)?;
        let current = task.and_then(|id| self.open_member(id)).cloned();
        if previous != current {
            for member in previous.into_iter().chain(current) {
                self.last_open_work_change.insert(member, self.event_count);
            }
        }
        if matches!(
            event.transition,
            RunTransition::SeatMember { .. } | RunTransition::MemberRebound { .. }
        ) {
            self.last_seating_change = self.event_count;
        }
        self.event_count += 1;
        Ok(())
    }

    fn apply_transition(
        &mut self,
        transition: &RunTransition,
        replaying: bool,
    ) -> Result<(), TransitionError> {
        match transition {
            RunTransition::Start(_) | RunTransition::StartWithSeating { .. } => {
                Err(TransitionError::AlreadyStarted)
            }
            RunTransition::TeamRenamed {
                operator_id,
                previous,
                name,
                ..
            } => {
                if self.operator_id() != Some(operator_id)
                    || self.name() != previous.as_ref()
                    || previous.as_ref() == Some(name)
                {
                    return Err(TransitionError::InvalidTeamRename);
                }
                self.name = Some(name.clone());
                Ok(())
            }
            RunTransition::End => {
                self.close_readiness()?;
                self.ended = true;
                Ok(())
            }
            RunTransition::RolesAdded { .. }
            | RunTransition::SeatingPlanApplied { .. }
            | RunTransition::ChangeSeat(_)
            | RunTransition::SeatingHandover { .. } => Err(TransitionError::InvalidSeatingBatch),
            RunTransition::MemberSessionAttached {
                member,
                window_id,
                session_id,
            } => self.attach_member_session(member, window_id, session_id),
            RunTransition::MemberRebound {
                member,
                destination,
                administrator_recovery,
                ..
            } => self.rebind_member(member, destination, *administrator_recovery),
            RunTransition::SeatMember { member, role } => self.seat_member(member, role),
            RunTransition::RecordMessage { by } => {
                if self.member_role(by).is_none() {
                    return Err(TransitionError::MemberNotSeated);
                }
                Ok(())
            }
            RunTransition::RecordOperatorMessage { operator_id } => {
                if self.operator_id() != Some(operator_id) {
                    return Err(TransitionError::InvalidMessageSender);
                }
                Ok(())
            }
            RunTransition::IssueTask { by, task } => self.issue_task(by, task),
            RunTransition::HandoverTask {
                by,
                task,
                successor,
            } => self.handover_task(by, task, successor),
            RunTransition::AcknowledgeTask { by, task } => {
                self.require_assignee(task, by)?;
                let state = self.open_task_mut(task)?;
                if state.acknowledged {
                    return Err(TransitionError::AlreadyAcknowledged);
                }
                state.acknowledged = true;
                Ok(())
            }
            RunTransition::RecordReport { task, report } => self.record_report(task, report),
            RunTransition::RetryMessageNotice {
                delivery,
                generation,
                attempt,
                retry_at_ms,
                codex_thread_missing,
            } => self.retry_message_notice(
                delivery,
                generation,
                *attempt,
                *retry_at_ms,
                *codex_thread_missing,
            ),
            RunTransition::RegisterMessageNotice {
                delivery,
                member,
                destination,
            } => self.register_message_notice(delivery, member, destination),
            RunTransition::RegisterCancellationNotice {
                delivery,
                task,
                member,
                destination,
            } => self.register_cancellation_notice(delivery, task, member, destination),
            RunTransition::RegisterDelivery {
                delivery,
                task,
                destination,
            } => self.register_delivery(delivery, task, destination),
            RunTransition::RegisterDeliverySuccessor {
                delivery,
                predecessor,
            } => self.register_delivery_successor(delivery, predecessor),
            RunTransition::RebindMessageNotice {
                delivery,
                predecessor,
                destination,
                source_pane,
            } => self.rebind_message_notice(
                delivery,
                predecessor,
                destination,
                source_pane.as_deref(),
            ),
            RunTransition::RegisterReboundDelivery {
                delivery,
                predecessor,
                destination,
                before_admission,
            } => self.register_rebound_delivery(
                delivery,
                predecessor,
                destination,
                *before_admission,
            ),
            RunTransition::RecordDeliveryRecovery { delivery, outcome } => {
                self.record_delivery_recovery(delivery, *outcome)
            }
            RunTransition::ReserveDeliveryOffer {
                delivery,
                generation,
            } => self.reserve_delivery_offer(delivery, generation),
            RunTransition::ReserveFencedDeliveryOffer {
                delivery,
                generation,
                previous_generation,
            } => self.reserve_fenced_delivery_offer(
                delivery,
                generation,
                previous_generation.as_deref(),
            ),
            RunTransition::DeferDelivery {
                delivery,
                generation,
                reason,
            } => self.defer_delivery(delivery, generation.as_deref(), *reason),
            RunTransition::BindDeliverySession { delivery, evidence } => {
                self.bind_delivery_session(delivery, evidence)
            }
            RunTransition::RecordDeliveryReceipt {
                delivery,
                receipt,
                hook_evidence,
                owned_evidence,
            } => self.record_delivery_receipt(
                delivery,
                receipt,
                hook_evidence.as_ref(),
                owned_evidence.as_ref(),
                replaying,
            ),
            RunTransition::AdmitDeliveryInput {
                delivery,
                admission,
            } => self.admit_delivery_input(delivery, admission, replaying),
            RunTransition::ConfirmDeliveryNoInput {
                delivery,
                generation,
                admission_event_id,
                details,
            } => self.confirm_delivery_no_input(
                delivery,
                generation,
                admission_event_id.as_deref(),
                *details,
            ),
            RunTransition::AbandonDeliveryInput {
                delivery,
                reason,
                checked_at_ms,
            } => self.abandon_delivery_input(delivery, reason, *checked_at_ms),
            RunTransition::CancelTask { task, reason } => {
                if !reason.is_empty() && reason.trim().is_empty() {
                    return Err(TransitionError::CancellationReasonRequired);
                }
                self.open_task(task)?;
                self.require_no_unresolved_input(Some(task))?;
                let state = self.open_task_mut(task)?;
                state.closed = true;
                state.canceled = true;
                state.cancellation_reason = (!reason.is_empty()).then(|| reason.clone());
                Ok(())
            }
            RunTransition::CloseTask { by, task } => {
                self.require_coordinator(by)?;
                self.require_no_unresolved_input(Some(task))?;
                let state = self.open_task_mut(task)?;
                if !(state.current_result
                    || (replaying && state.reports.iter().any(|r| r.kind == ReportKind::Result)))
                {
                    return Err(TransitionError::ResultRequired);
                }
                state.closed = true;
                Ok(())
            }
        }
    }

    fn register_delivery(
        &mut self,
        delivery: &DeliveryId,
        task: &TaskId,
        destination: &SeatBinding,
    ) -> Result<(), TransitionError> {
        let state = self
            .tasks
            .get(task)
            .filter(|task| !task.is_closed())
            .ok_or(TransitionError::UnknownTask)?;
        if delivery.0.trim().is_empty()
            || self.seat_bindings.get(&state.task.member) != Some(destination)
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        if self.deliveries.contains_key(delivery) {
            return Err(TransitionError::DuplicateDelivery);
        }
        self.deliveries.insert(
            delivery.clone(),
            DeliveryState {
                registered_at: self.event_count,
                ..DeliveryState::new(Some(task.clone()), state.generation, destination.clone())
            },
        );
        Ok(())
    }

    /// Whether the assignment that owns this Delivery has a recorded Report.
    #[must_use]
    pub fn delivery_has_current_assignment_report(&self, delivery: &DeliveryId) -> bool {
        self.current_delivery_task(delivery)
            .is_some_and(|task| task.reports.len() > task.current_report_start)
    }

    /// Whether the original Task assignment still owns this Delivery and is open.
    #[must_use]
    pub fn delivery_has_open_assignment(&self, delivery: &DeliveryId) -> bool {
        !self.ended
            && self
                .current_delivery_task(delivery)
                .is_some_and(|task| !task.is_closed())
    }

    fn current_delivery_task(&self, id: &DeliveryId) -> Option<&TaskState> {
        let delivery = self.deliveries.get(id)?;
        self.task(delivery.task.as_ref()?)
            .filter(|task| task.generation == delivery.task_generation)
    }

    /// Returns the original Task and destination of a registered Delivery.
    #[must_use]
    pub fn delivery_binding(&self, delivery: &DeliveryId) -> Option<(&TaskId, &SeatBinding)> {
        self.deliveries
            .get(delivery)
            .and_then(|state| Some((state.task.as_ref()?, &state.destination)))
    }

    /// The original binding for validating evidence even after the seat has moved.
    pub fn delivery_destination(&self, delivery: &DeliveryId) -> Option<&SeatBinding> {
        self.deliveries
            .get(delivery)
            .map(|state| &state.destination)
    }

    /// Whether this Delivery carries the Task itself, rather than a notice.
    pub fn is_task_work_delivery(&self, delivery: &DeliveryId) -> bool {
        self.delivery_binding(delivery).is_some() && !self.is_cancellation_delivery(delivery)
    }

    /// The deferral recorded for this Delivery in the projected history.
    #[must_use]
    pub fn delivery_deferral_reason(
        &self,
        delivery: &DeliveryId,
    ) -> Option<DeliveryDeferralReason> {
        let state = self.deliveries.get(delivery)?;
        if state.destination.awaiting_session() {
            return Some(DeliveryDeferralReason::AwaitingFirstTurn);
        }
        match state.deferred {
            Some(DeliveryDeferralReason::AwaitingFirstTurn) => {
                Some(DeliveryDeferralReason::WorkerUnavailable)
            }
            reason => reason,
        }
    }

    /// An open Task still waiting for the first input at its window-only seat.
    pub fn first_input_task(&self, delivery: &DeliveryId, task: &TaskId) -> Option<&str> {
        let state = self.deliveries.get(delivery)?;
        if state.task.as_ref() != Some(task) || !state.destination.awaiting_session() {
            return None;
        }
        Some(&self.eligible_delivery_task(delivery).ok()?.task().summary)
    }

    /// The open Tasks whose first offer waited for this seat's conversation.
    pub fn first_turn_deliveries(&self, member: &MemberId) -> Vec<(DeliveryId, Task)> {
        let mut ready: Vec<_> = self
            .deliveries
            .iter()
            .filter_map(|(id, state)| {
                if state.deferred != Some(DeliveryDeferralReason::AwaitingFirstTurn)
                    || state.destination.awaiting_session()
                {
                    return None;
                }
                let task = self.eligible_delivery_task(id).ok()?.task();
                (&task.member == member).then(|| (id.clone(), task.clone()))
            })
            .collect();
        ready.sort_by(|(left, _), (right, _)| left.0.cmp(&right.0));
        ready
    }

    /// Members with an active Codex store deferral for an open Task at their current seat.
    pub fn codex_store_deferrals(&self) -> impl Iterator<Item = &MemberId> {
        self.deliveries.values().filter_map(|delivery| {
            let task = self.task(delivery.task.as_ref()?)?;
            let member = &task.task.member;
            (!self.is_ended()
                && !task.is_closed()
                && task.generation == delivery.task_generation
                && self.seat_binding(member) == Some(&delivery.destination)
                && !delivery.retired
                && delivery.successor.is_none()
                && delivery.receipts.is_empty()
                && delivery.deferred == Some(DeliveryDeferralReason::CodexThreadMissing))
            .then_some(member)
        })
    }

    /// Whether a reserved Delivery still has no outcome.
    #[must_use]
    pub fn delivery_is_pending(&self, delivery: &DeliveryId) -> bool {
        self.deliveries.get(delivery).is_some_and(|state| {
            !state.retired
                && state.offered_generation.is_some()
                && state
                    .task
                    .as_ref()
                    .and_then(|id| self.tasks.get(id))
                    .is_some_and(|task| {
                        !task.is_canceled() || self.is_cancellation_delivery(delivery)
                    })
                && state.deferred.is_none()
                && !state.input_abandoned
                && state.receipts.is_empty()
        })
    }

    /// Decide whether the current ledger permits retiring a paused Worker
    /// generation. Terminal deliveries need no replay. Live offers must be
    /// eligible for fenced recovery, regardless of negotiated capabilities.
    #[must_use]
    pub fn delivery_retirement_ready(&self, node: &str, generation: &str) -> bool {
        self.ended
            || self.deliveries.iter().all(|(delivery, state)| {
                state.destination.node_id != node
                    || state.offered_generation.as_deref() != Some(generation)
                    || (!self.delivery_is_pending(delivery)
                        && !(state.retired && state.task.is_some() && state.input_unresolved()))
                    || (!state.input_unresolved()
                        && !self.is_cancellation_delivery(delivery)
                        && state
                            .task
                            .as_ref()
                            .and_then(|task| self.task(task))
                            .is_some_and(TaskState::is_closed))
                    || self.delivery_reoffer_target(delivery).is_some()
            })
    }

    /// Returns the current generation of an offer governed by the input fence.
    pub fn fenced_delivery_generation(&self, delivery: &DeliveryId) -> Option<&str> {
        let state = self.deliveries.get(delivery)?;
        state
            .offered_generation
            .as_deref()
            .filter(|generation| state.fenced_generations.contains(*generation))
    }

    /// Returns the unchanged destination and the generation eligible for replacement.
    pub fn delivery_reoffer_target(&self, delivery: &DeliveryId) -> Option<(&SeatBinding, &str)> {
        let generation = self.fenced_delivery_generation(delivery)?;
        let state = self.deliveries.get(delivery)?;
        self.eligible_delivery(delivery).ok()?;
        if state.predecessor.is_some() && self.require_recovery_admission(delivery).is_err() {
            return None;
        }
        if self.ended
            || state.input.is_some()
            || state.deferred.is_some()
            || state.input_abandoned
            || !state.receipts.is_empty()
        {
            return None;
        }
        Some((&state.destination, generation))
    }

    /// Returns a replacement target only if the proposed generation has not held this offer.
    #[must_use]
    pub fn delivery_reoffer_target_for(
        &self,
        delivery: &DeliveryId,
        generation: &str,
    ) -> Option<(&SeatBinding, &str)> {
        if self
            .deliveries
            .get(delivery)?
            .fenced_generations
            .contains(generation)
        {
            return None;
        }
        self.delivery_reoffer_target(delivery)
    }

    fn reserve_fenced_delivery_offer(
        &mut self,
        delivery: &DeliveryId,
        generation: &str,
        previous_generation: Option<&str>,
    ) -> Result<(), TransitionError> {
        if let Some(previous) = previous_generation {
            if generation.trim().is_empty()
                || !self
                    .delivery_reoffer_target_for(delivery, generation)
                    .is_some_and(|(_, current)| current == previous)
            {
                return Err(TransitionError::DeliveryOfferGenerationMismatch);
            }
        } else {
            self.reserve_delivery_offer(delivery, generation)?;
        }
        let state = self
            .deliveries
            .get_mut(delivery)
            .expect("validated Delivery");
        state.fenced_generations.insert(generation.to_owned());
        if previous_generation.is_some() {
            state.offered_generation = Some(generation.to_owned());
            state.bound = None;
        }
        Ok(())
    }

    fn reserve_delivery_offer(
        &mut self,
        delivery: &DeliveryId,
        generation: &str,
    ) -> Result<(), TransitionError> {
        self.eligible_delivery(delivery)?;
        if generation.trim().is_empty() {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        if self.rebound_delivery_awaits_first_offer(delivery)
            && self.delivery_recovery_outcome(delivery) != Some(DeliveryRecoveryOutcome::Ready)
        {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        let state = self
            .deliveries
            .get_mut(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        if state.offered_generation.is_some()
            || state
                .deferred
                .is_some_and(|reason| reason != DeliveryDeferralReason::AwaitingFirstTurn)
        {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        state.deferred = None;
        state.offered_generation = Some(generation.to_owned());
        Ok(())
    }

    fn defer_delivery(
        &mut self,
        delivery: &DeliveryId,
        generation: Option<&str>,
        reason: DeliveryDeferralReason,
    ) -> Result<(), TransitionError> {
        let state = self
            .deliveries
            .get_mut(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        if generation != state.offered_generation.as_deref() {
            return Err(TransitionError::DeliveryOfferGenerationMismatch);
        }
        if state.deferred.is_some() || !state.receipts.is_empty() || state.input.is_some() {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        state.deferred = Some(reason);
        Ok(())
    }

    fn require_no_unresolved_input(&self, task: Option<&TaskId>) -> Result<(), TransitionError> {
        self.require_no_unresolved_input_for(|id| task.is_none_or(|target| target == id))
    }

    fn require_no_unresolved_input_for(
        &self,
        affected: impl Fn(&TaskId) -> bool,
    ) -> Result<(), TransitionError> {
        if let Some(delivery) = self
            .deliveries
            .iter()
            .filter(|(_, state)| {
                state.input_unresolved() && state.task.as_ref().is_some_and(&affected)
            })
            .map(|(id, _)| id)
            .min_by(|left, right| left.0.cmp(&right.0))
        {
            return Err(TransitionError::DeliveryInputUnresolved {
                delivery: delivery.clone(),
            });
        }
        Ok(())
    }

    fn admit_delivery_input(
        &mut self,
        delivery: &DeliveryId,
        admission: &DeliveryInputAdmission,
        replaying: bool,
    ) -> Result<(), TransitionError> {
        self.require_recovery_admission(delivery)?;
        let state = self
            .deliveries
            .get(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        self.eligible_delivery(delivery)?;
        if state.input.is_some() {
            return Err(TransitionError::DeliveryInputAlreadyAdmitted);
        }
        if state.deferred.is_some() || !state.receipts.is_empty() {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        if state.offered_generation.as_deref() != Some(&admission.generation) {
            return Err(TransitionError::DeliveryOfferGenerationMismatch);
        }
        if state.destination.session_id != admission.expected_session_id
            || !state.bound.as_ref().is_some_and(|bound| {
                bound.session_id() == admission.expected_session_id
                    && (replaying || bound.permits_new_input())
            })
            || admission.bind_event_id.trim().is_empty()
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        self.deliveries
            .get_mut(delivery)
            .expect("validated Delivery")
            .input = Some(admission.clone());
        Ok(())
    }

    fn confirm_delivery_no_input(
        &mut self,
        delivery: &DeliveryId,
        generation: &str,
        admission_event_id: Option<&str>,
        details: DeliveryNonSubmission,
    ) -> Result<(), TransitionError> {
        if self
            .deliveries
            .get(delivery)
            .and_then(|state| state.bound.as_ref())
            .is_some_and(|bound| bound.route() != details.route.delivery_route())
        {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        if admission_event_id.is_none() {
            if details.reason != DeliveryNonSubmissionReason::DeadlineExpired {
                return Err(TransitionError::InvalidReceiptEvidence);
            }
            return self.defer_delivery(
                delivery,
                Some(generation),
                DeliveryDeferralReason::NoEligibleNativeRoute,
            );
        }
        let state = self
            .deliveries
            .get_mut(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        if state.offered_generation.as_deref() != Some(generation) {
            return Err(TransitionError::DeliveryOfferGenerationMismatch);
        }
        if !state.input_unresolved() {
            return Err(if state.input.is_some() {
                TransitionError::DeliveryOutcomeRecorded
            } else {
                TransitionError::DeliveryInputNotUnresolved
            });
        }
        state.non_submission = admission_event_id.map(|id| (id.to_owned(), details));
        state.deferred = Some(DeliveryDeferralReason::NoEligibleNativeRoute);
        Ok(())
    }

    fn abandon_delivery_input(
        &mut self,
        delivery: &DeliveryId,
        reason: &str,
        checked_at_ms: i64,
    ) -> Result<(), TransitionError> {
        if reason.trim().is_empty() {
            return Err(TransitionError::DeliveryInputReasonRequired);
        }
        let state = self
            .deliveries
            .get_mut(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        let admission = state
            .input
            .as_ref()
            .filter(|_| state.input_unresolved())
            .ok_or(TransitionError::DeliveryInputNotUnresolved)?;
        if checked_at_ms < admission.abandon_after_ms {
            return Err(TransitionError::DeliveryInputLeaseActive {
                abandon_after_ms: admission.abandon_after_ms,
            });
        }
        state.input_abandoned = true;
        Ok(())
    }

    fn bind_delivery_session(
        &mut self,
        delivery: &DeliveryId,
        evidence: &DeliveryBindEvidence,
    ) -> Result<(), TransitionError> {
        if self.is_cancellation_delivery(delivery) || self.is_message_notice(delivery) {
            self.eligible_delivery(delivery)?;
        }
        let state = self
            .deliveries
            .get_mut(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        if state.retired || state.deferred.is_some() || state.destination.awaiting_session() {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        if state.destination.session_id != evidence.session_id()
            || matches!(evidence, DeliveryBindEvidence::NativeHook { native_session_id: Some(native), .. }
                if native.trim().is_empty())
        {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        if state.bound.is_some() {
            return Err(TransitionError::DeliveryAlreadyBound);
        }
        state.bound = Some(evidence.clone());
        Ok(())
    }

    fn record_delivery_receipt(
        &mut self,
        delivery: &DeliveryId,
        receipt: &DeliveryReceiptRecord,
        hook_evidence: Option<&DeliveryHookEvidence>,
        owned_evidence: Option<&OwnedDeliveryEvidence>,
        replaying: bool,
    ) -> Result<(), TransitionError> {
        let state = self
            .deliveries
            .get_mut(delivery)
            .ok_or(TransitionError::UnknownDelivery)?;
        if state.deferred.is_some() || state.destination.awaiting_session() {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        if ((state.retired || state.task.is_none()) && state.input.is_none())
            || receipt.after_run_end != self.ended
        {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        let verified = match (receipt.stage, receipt.source, hook_evidence, owned_evidence) {
            (DeliveryReceiptStage::Received, DeliveryReceiptSource::Worker, None, None) => {
                !matches!(state.bound, Some(DeliveryBindEvidence::Owned { .. }))
            }
            (
                DeliveryReceiptStage::TurnStarted,
                DeliveryReceiptSource::AgentHook,
                Some(hook),
                None,
            ) => {
                if let Some(DeliveryBindEvidence::NativeHook {
                    session_id,
                    native_session_id,
                    token_digest,
                }) = &state.bound
                {
                    let session = match native_session_id.as_deref() {
                        Some(native) => Some(native),
                        None if replaying => Some(session_id.as_str()),
                        None => None,
                    };
                    session == Some(hook.session_id.as_str()) && *token_digest == hook.token_digest
                } else {
                    false
                }
            }
            (
                DeliveryReceiptStage::TurnStarted,
                DeliveryReceiptSource::OwnedProvider,
                None,
                Some(proof),
            ) => {
                matches!(&state.bound, Some(DeliveryBindEvidence::Owned { session_id, .. })
                    if *session_id == proof.session_id)
                    && state.destination.session_id == proof.session_id
                    && state.input.as_ref().is_some_and(|admission| {
                        admission.expected_session_id == proof.session_id
                            && admission.bind_event_id == proof.bind_event_id
                            && admission.generation == proof.admission_generation
                    })
                    && !proof.turn_id.is_empty()
            }
            _ => false,
        };
        if !verified {
            return Err(TransitionError::InvalidReceiptEvidence);
        }
        if state
            .receipts
            .iter()
            .any(|prior| prior.stage == receipt.stage)
        {
            return Err(TransitionError::DuplicateReceipt);
        }
        state.receipts.push(receipt.clone());
        Ok(())
    }

    fn seat_member(&mut self, member: &MemberId, role: &RoleId) -> Result<(), TransitionError> {
        if !self
            .effective_roles()
            .any(|candidate| candidate.id == *role)
        {
            return Err(TransitionError::UnknownRole);
        }
        if self.member_roles.contains_key(member) {
            return Err(TransitionError::DuplicateMember);
        }
        if let Some(previous) = self.occupants.get(role) {
            self.require_no_unresolved_input_for(|task| self.open_member(task) == Some(previous))?;
        }
        self.member_roles.insert(member.clone(), role.clone());
        if let Some(previous) = self.occupants.insert(role.clone(), member.clone()) {
            self.seat_bindings.remove(&previous);
        }
        Ok(())
    }

    fn issue_task(&mut self, by: &MemberId, task: &Task) -> Result<(), TransitionError> {
        self.require_coordinator(by)?;
        if !self.is_seated(&task.member) {
            return Err(TransitionError::MemberNotSeated);
        }
        if !task.is_well_formed() {
            return Err(TransitionError::InvalidTask);
        }
        if self.tasks.contains_key(&task.id) {
            return Err(TransitionError::DuplicateTask);
        }

        self.tasks.insert(
            task.id.clone(),
            TaskState {
                task: task.clone(),
                generation: 0,
                acknowledged: false,
                closed: false,
                canceled: false,
                cancellation_reason: None,
                reports: Vec::new(),
                current_report_start: 0,
                current_result: false,
            },
        );
        Ok(())
    }

    fn handover_task(
        &mut self,
        by: &MemberId,
        task: &TaskId,
        successor: &MemberId,
    ) -> Result<(), TransitionError> {
        self.require_coordinator(by)?;
        self.require_no_unresolved_input(Some(task))?;
        let previous = &self.open_task(task)?.task.member;
        if previous == successor
            || self
                .member_role(previous)
                .and_then(|role| self.occupant(role))
                != Some(successor)
        {
            return Err(TransitionError::SuccessorRequired);
        }

        let state = self.open_task_mut(task)?;
        state.reassign(successor);
        Ok(())
    }

    fn record_report(&mut self, task: &TaskId, report: &Report) -> Result<(), TransitionError> {
        self.require_assignee(task, &report.by)?;
        if self.report_ids.contains(&report.id) {
            return Err(TransitionError::DuplicateReport);
        }
        let state = self.open_task_mut(task)?;
        state.current_result |= report.kind == ReportKind::Result;
        state.reports.push(report.clone());
        self.report_ids.insert(report.id.clone());
        Ok(())
    }

    fn is_seated(&self, member: &MemberId) -> bool {
        self.member_role(member)
            .and_then(|role| self.occupant(role))
            == Some(member)
    }

    fn require_assignee(&self, task: &TaskId, by: &MemberId) -> Result<(), TransitionError> {
        if self.open_task(task)?.task.member != *by || !self.is_seated(by) {
            return Err(TransitionError::AssigneeRequired);
        }
        Ok(())
    }

    fn require_coordinator(&self, by: &MemberId) -> Result<(), TransitionError> {
        if self.occupant(&self.start.definition.coordinator) != Some(by) {
            return Err(TransitionError::CoordinatorRequired);
        }
        Ok(())
    }

    fn open_task(&self, id: &TaskId) -> Result<&TaskState, TransitionError> {
        self.task(id)
            .ok_or(TransitionError::UnknownTask)?
            .require_open()
    }

    fn open_task_mut(&mut self, id: &TaskId) -> Result<&mut TaskState, TransitionError> {
        let state = self.tasks.get_mut(id).ok_or(TransitionError::UnknownTask)?;
        state.require_open()?;
        Ok(state)
    }
}

impl TaskState {
    fn reassign(&mut self, successor: &MemberId) {
        self.task.member = successor.clone();
        self.generation += 1;
        // The recorded acknowledgment belongs to the previous assignee.
        self.acknowledged = false;
        self.current_report_start = self.reports.len();
        self.current_result = false;
    }

    fn require_open(&self) -> Result<&Self, TransitionError> {
        if self.is_closed() {
            return Err(TransitionError::TaskClosed);
        }
        Ok(self)
    }
}

impl Run {
    /// Whether the current notice can be fenced without invalidating admitted input.
    pub fn can_rebind_message_notice(&self, delivery: &DeliveryId, old: &SeatBinding) -> bool {
        self.message_notice_destination(delivery) == Some(old)
            && self.deliveries[delivery].input.is_none()
    }

    fn rebind_message_notice(
        &mut self,
        delivery: &DeliveryId,
        predecessor: &DeliveryId,
        destination: &SeatBinding,
        source_pane: Option<&str>,
    ) -> Result<(), TransitionError> {
        let member = self
            .message_notices
            .get(predecessor)
            .ok_or(TransitionError::InvalidDeliveryDestination)?
            .clone();
        let previous = &self.deliveries[predecessor];
        if !previous.retired
            || previous.input.is_some()
            || previous.successor.is_some()
            || previous.destination.node_id != destination.node_id
            || previous.destination.pane_id != source_pane.unwrap_or(&destination.pane_id)
            || source_pane == Some(destination.pane_id.as_str())
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        let retry = previous.notice_retry;
        self.register_message_notice(delivery, &member, destination)?;
        let next = self
            .deliveries
            .get_mut(delivery)
            .expect("registered notice");
        next.notice_retry = retry;
        next.predecessor = Some(predecessor.clone());
        self.deliveries
            .get_mut(predecessor)
            .expect("previous notice")
            .successor = Some(delivery.clone());
        Ok(())
    }

    fn register_message_notice(
        &mut self,
        delivery: &DeliveryId,
        member: &MemberId,
        destination: &SeatBinding,
    ) -> Result<(), TransitionError> {
        let seat = self
            .seat_binding(member)
            .filter(|seat| seat.matches_notice_destination(destination))
            .ok_or(TransitionError::InvalidDeliveryDestination)?;
        if delivery.0.trim().is_empty() {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        let destination = seat.clone();
        if self.deliveries.contains_key(delivery) {
            return Err(TransitionError::DuplicateDelivery);
        }
        self.message_notices
            .insert(delivery.clone(), member.clone());
        self.deliveries
            .insert(delivery.clone(), DeliveryState::new(None, 0, destination));
        Ok(())
    }

    /// Optional notices share the input fence without owning a Task.
    pub fn is_message_notice(&self, delivery: &DeliveryId) -> bool {
        self.deliveries
            .get(delivery)
            .is_some_and(|state| state.task.is_none())
    }

    fn eligible_delivery(&self, delivery: &DeliveryId) -> Result<(), TransitionError> {
        if self
            .delivery_destination(delivery)
            .is_some_and(SeatBinding::awaiting_session)
        {
            return Err(TransitionError::InvalidDeliveryDestination);
        }
        if !self.is_message_notice(delivery) {
            return self.eligible_delivery_task(delivery).map(|_| ());
        }
        self.message_notice_destination(delivery)
            .map(|_| ())
            .ok_or(TransitionError::InvalidDeliveryDestination)
    }

    /// A moved seat cannot regain its old pending notices.
    pub fn message_notice_destination(&self, delivery: &DeliveryId) -> Option<&SeatBinding> {
        let member = self.message_notices.get(delivery)?;
        let state = self.deliveries.get(delivery)?;
        (!self.ended && !state.retired && self.seat_binding(member) == Some(&state.destination))
            .then_some(&state.destination)
    }

    /// The attempt and earliest time at which this private notice may be offered.
    pub fn message_notice_attempt(&self, delivery: &DeliveryId) -> Option<(u32, i64)> {
        if !self.is_message_notice(delivery) {
            return None;
        }
        let (prior, retry_at, _) = self
            .deliveries
            .get(delivery)?
            .notice_retry
            .unwrap_or((0, 0, false));
        Some((prior.checked_add(1)?, retry_at))
    }

    /// Whether the latest unadmitted retry was caused by an absent Codex thread.
    pub fn message_notice_codex_thread_missing(&self, delivery: &DeliveryId) -> bool {
        self.deliveries
            .get(delivery)
            .and_then(|state| state.notice_retry)
            .is_some_and(|(_, _, missing)| missing)
    }

    fn retry_message_notice(
        &mut self,
        delivery: &DeliveryId,
        generation: &str,
        attempt: u32,
        retry_at_ms: i64,
        codex_thread_missing: bool,
    ) -> Result<(), TransitionError> {
        self.eligible_delivery(delivery)?;
        if !self
            .message_notice_attempt(delivery)
            .is_some_and(|(current, _)| current == attempt)
            || self.fenced_delivery_generation(delivery) != Some(generation)
        {
            return Err(TransitionError::DeliveryOfferGenerationMismatch);
        }
        let state = self
            .deliveries
            .get_mut(delivery)
            .expect("verified Message notice");
        if state.bound.is_some()
            || state.input.is_some()
            || state.deferred.is_some()
            || state.input_abandoned
            || !state.receipts.is_empty()
        {
            return Err(TransitionError::DeliveryOutcomeRecorded);
        }
        state.offered_generation = None;
        state.fenced_generations.remove(generation);
        state.notice_retry = Some((attempt, retry_at_ms, codex_thread_missing));
        Ok(())
    }

    /// Return the binding and the previous unadmitted generation, if any.
    pub fn message_notice_offer_target(
        &self,
        delivery: &DeliveryId,
        generation: &str,
    ) -> Option<(&SeatBinding, Option<String>)> {
        let destination = self.message_notice_destination(delivery)?;
        let state = self.deliveries.get(delivery)?;
        if state.input.is_some()
            || state.deferred.is_some()
            || state.input_abandoned
            || !state.receipts.is_empty()
        {
            return None;
        }
        if state.offered_generation.is_none() {
            return state.bound.is_none().then_some((destination, None));
        }
        self.delivery_reoffer_target_for(delivery, generation)
            .map(|(_, previous)| (destination, Some(previous.to_owned())))
    }
}
