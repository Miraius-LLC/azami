//! Event names and schema versions as recorded in the Ledger.

use azami_formation::{
    DeliveryBindEvidence, DeliveryDeferralReason, RunTransition, SeatingChange, TaskId,
};

use super::{event_registry::GatedEventKind, message_notices, messages, report_content};

pub(super) const SCHEMA_VERSION: i64 = 1;
pub(super) const ENROLLED_CREATE_VERSION: i64 = 2;
pub(super) const FENCED_OFFER_VERSION: i64 = 2;
pub(super) const CONTINUATION_REBIND_VERSION: i64 = 2;
pub(super) const ADMIN_RECOVERY_REBIND_VERSION: i64 = 3;
pub(super) const UNADMITTED_REBIND_VERSION: i64 = 2;
pub(super) const CROSS_PANE_NOTICE_VERSION: i64 = 2;
pub(super) const NATIVE_BIND_VERSION: i64 = 2;
pub(super) const OWNED_BIND_VERSION: i64 = 3;
pub(super) const OWNED_DELIVERY_VERSION: i64 = 2;
pub(super) const NOTICE_EXPIRY_VERSION: i64 = 3;
pub(super) const SERVER_INPUT_ABANDONMENT_VERSION: i64 = 2;
pub(super) const PAYLOAD_SIZE_DEFERRAL_VERSION: i64 = 2;
pub(super) const DETAILED_DEFERRAL_VERSION: i64 = 3;
pub(super) const CODEX_THREAD_DEFERRAL_VERSION: i64 = 4;

pub(super) fn transition_fields(transition: &RunTransition) -> (&'static str, Option<&TaskId>) {
    match transition {
        RunTransition::RecordMessage { .. } => (messages::EVENT_KIND, None),
        RunTransition::RecordOperatorMessage { .. } => {
            (GatedEventKind::OperatorMessageRecorded.name(), None)
        }
        RunTransition::RetryMessageNotice { .. } => {
            (GatedEventKind::MessageNoticeRetryScheduled.name(), None)
        }
        RunTransition::RegisterMessageNotice { .. } => {
            (GatedEventKind::MessageNoticeRegistered.name(), None)
        }
        RunTransition::RegisterCancellationNotice { task, .. } => (
            GatedEventKind::CancellationNoticeRegistered.name(),
            Some(task),
        ),
        RunTransition::RegisterDeliverySuccessor { .. } => {
            (GatedEventKind::DeliverySuccessorRegistered.name(), None)
        }
        RunTransition::RebindMessageNotice { .. } => {
            (GatedEventKind::MessageNoticeRebound.name(), None)
        }
        RunTransition::RegisterReboundDelivery { .. } => {
            (GatedEventKind::DeliveryReboundRegistered.name(), None)
        }
        RunTransition::RecordDeliveryRecovery { .. } => {
            (GatedEventKind::DeliveryRecoveryObserved.name(), None)
        }
        RunTransition::Start(_) => ("run_started", None),
        RunTransition::End => (GatedEventKind::RunEnded.name(), None),
        RunTransition::StartWithSeating { name: Some(_), .. } => {
            (GatedEventKind::RunStartedWithName.name(), None)
        }
        RunTransition::StartWithSeating { name: None, .. } => {
            (GatedEventKind::RunStartedWithCommunication.name(), None)
        }
        RunTransition::TeamRenamed { .. } => (GatedEventKind::TeamRenamed.name(), None),
        RunTransition::MemberSessionAttached { .. } => {
            (GatedEventKind::MemberSessionAttached.name(), None)
        }
        RunTransition::MemberRebound { .. } => (GatedEventKind::MemberRebound.name(), None),
        RunTransition::RolesAdded { .. } => (GatedEventKind::RunRolesAdded.name(), None),
        RunTransition::SeatingPlanApplied { .. } => {
            (GatedEventKind::SeatingPlanApplied.name(), None)
        }
        RunTransition::SeatingHandover { task, by, .. } => (
            if by.is_some() {
                "assignment_handed_over"
            } else {
                GatedEventKind::AssignmentHandedOverByOperator.name()
            },
            Some(task),
        ),
        RunTransition::ChangeSeat(change) => (
            match change {
                SeatingChange::Add { .. } => GatedEventKind::MemberSeatedWithActor.name(),
                SeatingChange::Vacate { .. } => GatedEventKind::MemberUnseated.name(),
                SeatingChange::Transfer { .. } => GatedEventKind::MemberTransferred.name(),
                SeatingChange::Reseat { .. } => GatedEventKind::MemberReseated.name(),
            },
            None,
        ),
        RunTransition::SeatMember { .. } => ("member_seated", None),
        RunTransition::IssueTask { task, .. } => ("assignment_issued", Some(&task.id)),
        RunTransition::HandoverTask { task, .. } => ("assignment_handed_over", Some(task)),
        RunTransition::AcknowledgeTask { task, .. } => ("assignment_acknowledged", Some(task)),
        RunTransition::RecordReport { task, .. } => (report_content::KIND, Some(task)),
        RunTransition::RegisterDelivery { task, .. } => {
            (GatedEventKind::DeliveryRegistered.name(), Some(task))
        }
        RunTransition::ReserveFencedDeliveryOffer { .. } => {
            (GatedEventKind::DeliveryFencedOfferReserved.name(), None)
        }
        RunTransition::ReserveDeliveryOffer { .. } => {
            (GatedEventKind::DeliveryOfferReserved.name(), None)
        }
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::WorkerAtCapacity,
            ..
        } => (GatedEventKind::DeliveryCapacityDeferred.name(), None),
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
            ..
        } => (GatedEventKind::CancellationNoticeUnsupported.name(), None),
        RunTransition::DeferDelivery { .. } => (GatedEventKind::DeliveryDeferred.name(), None),
        RunTransition::AdmitDeliveryInput { .. } => {
            (GatedEventKind::DeliveryInputAdmitted.name(), None)
        }
        RunTransition::ConfirmDeliveryNoInput { .. } => {
            (GatedEventKind::DeliveryInputNotSent.name(), None)
        }
        RunTransition::AbandonDeliveryInput { .. } => {
            (GatedEventKind::DeliveryInputAbandoned.name(), None)
        }
        RunTransition::BindDeliverySession { .. } => {
            (GatedEventKind::DeliverySessionBound.name(), None)
        }
        RunTransition::RecordDeliveryReceipt { receipt, .. } => {
            let kind = if receipt.after_run_end {
                GatedEventKind::DeliveryReceiptAfterEnd
            } else {
                GatedEventKind::DeliveryReceiptRecorded
            };
            (kind.name(), None)
        }
        RunTransition::CloseTask { task, .. } => ("assignment_closed", Some(task)),
        RunTransition::CancelTask { task, .. } => {
            (GatedEventKind::AssignmentCanceled.name(), Some(task))
        }
    }
}

pub(super) fn event_envelope_version(transition: &RunTransition, actor_kind: Option<&str>) -> i64 {
    match (transition, actor_kind) {
        (
            RunTransition::MemberRebound {
                administrator_recovery: true,
                ..
            },
            _,
        ) => ADMIN_RECOVERY_REBIND_VERSION,
        (RunTransition::MemberRebound { .. }, Some("enrolled_worker_continuation")) => {
            CONTINUATION_REBIND_VERSION
        }
        (RunTransition::AbandonDeliveryInput { .. }, None) => SERVER_INPUT_ABANDONMENT_VERSION,
        _ => transition_schema_version(transition),
    }
}

pub(super) fn transition_schema_version(transition: &RunTransition) -> i64 {
    if matches!(transition, RunTransition::StartWithSeating { start, name: Some(_), .. }
        if start.enrolled_create.is_some())
    {
        return ENROLLED_CREATE_VERSION;
    }
    if matches!(transition, RunTransition::ReserveFencedDeliveryOffer { .. }) {
        return FENCED_OFFER_VERSION;
    }

    match transition {
        RunTransition::RegisterReboundDelivery {
            before_admission: true,
            ..
        } => UNADMITTED_REBIND_VERSION,
        RunTransition::RebindMessageNotice {
            source_pane: Some(_),
            ..
        } => CROSS_PANE_NOTICE_VERSION,
        RunTransition::BindDeliverySession {
            evidence:
                DeliveryBindEvidence::NativeHook {
                    native_session_id: Some(_),
                    ..
                },
            ..
        } => NATIVE_BIND_VERSION,
        RunTransition::BindDeliverySession {
            evidence: DeliveryBindEvidence::Owned { .. },
            ..
        } => OWNED_BIND_VERSION,
        RunTransition::RecordDeliveryReceipt {
            owned_evidence: Some(_),
            ..
        }
        | RunTransition::ConfirmDeliveryNoInput {
            details:
                azami_formation::DeliveryNonSubmission {
                    route: azami_formation::DeliveryNativeRoute::Owned,
                    ..
                },
            ..
        } => OWNED_DELIVERY_VERSION,
        RunTransition::ConfirmDeliveryNoInput {
            details:
                azami_formation::DeliveryNonSubmission {
                    reason: azami_formation::DeliveryNonSubmissionReason::NoticeExpired,
                    ..
                },
            ..
        } => NOTICE_EXPIRY_VERSION,
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::PayloadTooLarge,
            ..
        } => PAYLOAD_SIZE_DEFERRAL_VERSION,
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::CodexThreadMissing,
            ..
        } => CODEX_THREAD_DEFERRAL_VERSION,
        RunTransition::RetryMessageNotice {
            codex_thread_missing: true,
            ..
        } => message_notices::CODEX_RETRY_VERSION,
        RunTransition::DeferDelivery { reason, .. } if reason.has_detail() => {
            DETAILED_DEFERRAL_VERSION
        }
        _ => SCHEMA_VERSION,
    }
}
