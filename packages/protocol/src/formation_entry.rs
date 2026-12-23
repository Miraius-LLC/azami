//! Shared Formation entry routes and their versioned intent encoding.

use sha2::{Digest, Sha256};

use buffa::Message as _;

use crate::azami::v1::{ListActiveTeamsRequest, ReportKind, TeamMessageRequest};

/// An owned placement lookup using the Prepare shape without issuing a proof.
pub const OWNED_PLACEMENT_READ_VERSION: u32 = 2;

/// Routes admitted by shared entry v1. These numbers are part of the proof scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Route {
    TaskCreate = 1,
    TaskWrite = 2,
    TaskRead = 3,
    TaskWait = 4,
    TaskList = 5,
    MemberShow = 6,
    TeamShow = 7,
    MessageRead = 8,
    MessageWrite = 9,
    TeamList = 10,
    MemberList = 11,
    PaneList = 12,
    TaskClose = 13,
    TaskCancel = 14,
    TeamRename = 15,
    TeamClose = 16,
    TaskWaitOpen = 17,
    MemberRebindPreview = 18,
    MemberRebind = 19,
    MemberRestart = 20,
    MessageSent = 21,
    MemberSeating = 22,
}

/// How the Server resolves the caller, independently of any target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authority {
    SingleSeat,
    OwnContexts,
    ReportReader,
    Operator,
}

impl Route {
    /// Decode a route admitted by shared entry v1.
    #[must_use]
    pub fn from_code(code: u8) -> Option<Self> {
        [
            Self::TaskCreate,
            Self::TaskWrite,
            Self::TaskRead,
            Self::TaskWait,
            Self::TaskList,
            Self::MemberShow,
            Self::TeamShow,
            Self::MessageRead,
            Self::MessageWrite,
            Self::TeamList,
            Self::MemberList,
            Self::PaneList,
            Self::TaskClose,
            Self::TaskCancel,
            Self::TeamRename,
            Self::TeamClose,
            Self::TaskWaitOpen,
            Self::MemberRebindPreview,
            Self::MemberRebind,
            Self::MemberRestart,
            Self::MessageSent,
            Self::MemberSeating,
        ]
        .into_iter()
        .find(|route| *route as u8 == code)
    }

    /// Resolve the authority policy for a supported invocation.
    #[must_use]
    pub const fn authority(self, explicit_operator: bool) -> Option<Authority> {
        if explicit_operator {
            return if matches!(self, Self::TeamShow) {
                Some(Authority::Operator)
            } else {
                None
            };
        }
        Some(match self {
            Self::TaskList
            | Self::MemberShow
            | Self::TeamShow
            | Self::TeamList
            | Self::MemberList
            | Self::PaneList => Authority::OwnContexts,
            Self::TaskWait | Self::TaskWaitOpen => Authority::ReportReader,
            _ => Authority::SingleSeat,
        })
    }
}

/// CLI target selectors after option and positional spellings converge.
/// The Server resolves omitted Task selectors before issuing a write proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Targets<'a> {
    None,
    Recipient(&'a str),
    Task(Option<&'a str>),
    Wait(&'a [String]),
}

/// Operation arguments after parsing, before adding Server-verified identity.
/// Targets are kept separate from the payload fingerprint for inferred Tasks.
#[derive(Clone, Copy)]
pub enum Intent<'a> {
    TaskCreate {
        recipient: &'a str,
        summary: &'a str,
        editable_paths: &'a [String],
        acceptance: &'a [String],
    },
    TaskWrite {
        task: Option<&'a str>,
        kind: ReportKind,
        body: &'a [u8],
    },
    TaskRead {
        task: Option<&'a str>,
        after: i64,
        page_size: u32,
        latest: bool,
    },
    TaskWait {
        tasks: &'a [String],
    },
    TaskList {
        cursor: Option<&'a str>,
        open_only: bool,
    },
    MemberShow,
    TeamShow,
    TaskWaitOpen,
    MessageRead(&'a TeamMessageRequest),
    MessageWrite([u8; 32]),
    TeamList(&'a ListActiveTeamsRequest),
    MemberList,
    PaneList,
    TaskClose {
        task: &'a str,
    },
    TaskCancel {
        task: &'a str,
        reason: &'a str,
    },
    TeamRename {
        name: &'a str,
    },
    TeamClose,
    MemberRebindPreview {
        member: &'a str,
    },
    MemberRebind {
        member: &'a str,
        target: &'a str,
    },
    MemberSeating(&'a [u8]),
    MemberRestart {
        member: &'a str,
        fresh: bool,
    },
}

impl<'a> Intent<'a> {
    /// Identify the only route on which this intent can be used.
    #[must_use]
    pub const fn route(self) -> Route {
        match self {
            Self::TaskCreate { .. } => Route::TaskCreate,
            Self::TaskWrite { .. } => Route::TaskWrite,
            Self::TaskRead { .. } => Route::TaskRead,
            Self::TaskWait { .. } => Route::TaskWait,
            Self::TaskWaitOpen => Route::TaskWaitOpen,
            Self::TaskList { .. } => Route::TaskList,
            Self::MemberShow => Route::MemberShow,
            Self::TeamShow => Route::TeamShow,
            Self::MessageRead(request)
                if matches!(
                    request.action,
                    Some(crate::azami::v1::team_message_request::Action::ListSent(_))
                ) =>
            {
                Route::MessageSent
            }
            Self::MessageRead(_) => Route::MessageRead,
            Self::MessageWrite(_) => Route::MessageWrite,
            Self::TeamList(_) => Route::TeamList,
            Self::MemberList => Route::MemberList,
            Self::PaneList => Route::PaneList,
            Self::TaskClose { .. } => Route::TaskClose,
            Self::TaskCancel { .. } => Route::TaskCancel,
            Self::TeamRename { .. } => Route::TeamRename,
            Self::TeamClose => Route::TeamClose,
            Self::MemberRebindPreview { .. } => Route::MemberRebindPreview,
            Self::MemberRebind { .. } => Route::MemberRebind,
            Self::MemberRestart { .. } => Route::MemberRestart,
            Self::MemberSeating(_) => Route::MemberSeating,
        }
    }

    /// Return selectors for validation against the prepared scope.
    #[must_use]
    pub fn targets(self) -> Targets<'a> {
        match self {
            Self::TaskCreate { recipient, .. }
            | Self::MemberRestart {
                member: recipient, ..
            } => Targets::Recipient(recipient),
            Self::MemberRebindPreview { member } | Self::MemberRebind { member, .. } => {
                Targets::Recipient(member)
            }
            Self::TaskWrite { task, .. } | Self::TaskRead { task, .. } => {
                Targets::Task(task.filter(|task| !task.is_empty()))
            }
            Self::TaskWait { tasks } => Targets::Wait(tasks),
            Self::TaskClose { task } | Self::TaskCancel { task, .. } => Targets::Task(Some(task)),
            _ => Targets::None,
        }
    }

    /// Compute the v1 payload fingerprint, independent of transient proof state.
    ///
    /// Route, verified identity, selected Team, resolved targets and Command ID
    /// are compared separately when consuming proof. This digest is independent
    /// of the Ledger's command replay encoding.
    #[must_use]
    pub fn payload_digest(self) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(b"azami:formation-entry:payload:v1\0");
        digest.update([self.route() as u8]);
        match self {
            Self::TaskCreate {
                summary,
                editable_paths,
                acceptance,
                ..
            } => {
                hash_field(&mut digest, summary.as_bytes());
                hash_list(&mut digest, editable_paths);
                hash_list(&mut digest, acceptance);
            }
            Self::TaskWrite { kind, body, .. } => {
                return report_payload_digest(kind, Sha256::digest(body).into());
            }
            Self::TaskRead {
                after,
                page_size,
                latest,
                ..
            } => {
                digest.update(after.to_be_bytes());
                digest.update(page_size.to_be_bytes());
                if latest {
                    digest.update([1]);
                }
            }
            Self::TaskList { cursor, open_only } => {
                if open_only {
                    digest.update([1]);
                }
                if let Some(cursor) = cursor {
                    hash_field(&mut digest, cursor.as_bytes());
                } else {
                    digest.update(0_u64.to_be_bytes());
                }
            }
            Self::TeamList(request) => hash_field(&mut digest, &request.encode_to_vec()),
            Self::MessageRead(request) => hash_field(&mut digest, &request.encode_to_vec()),
            Self::MessageWrite(body) => hash_field(&mut digest, &body),
            Self::TaskCancel { reason, .. } => hash_field(&mut digest, reason.as_bytes()),
            Self::TeamRename { name } => hash_field(&mut digest, name.as_bytes()),
            Self::MemberRebind { target, .. } => hash_field(&mut digest, target.as_bytes()),
            Self::MemberRestart { fresh, .. } => digest.update([u8::from(fresh)]),
            Self::MemberSeating(intent) => hash_field(&mut digest, intent),
            _ => {}
        }
        digest.finalize().into()
    }
}

/// Rebuild a Report's v1 payload fingerprint from the recorded body hash.
#[must_use]
pub fn report_payload_digest(kind: ReportKind, body_sha256: [u8; 32]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"azami:formation-entry:payload:v1\0");
    digest.update([Route::TaskWrite as u8]);
    digest.update((kind as i32).to_be_bytes());
    hash_field(&mut digest, &body_sha256);
    digest.finalize().into()
}

fn hash_list(digest: &mut Sha256, values: &[String]) {
    digest.update((values.len() as u64).to_be_bytes());
    for value in values {
        hash_field(digest, value.as_bytes());
    }
}

fn hash_field(digest: &mut Sha256, bytes: &[u8]) {
    digest.update((bytes.len() as u64).to_be_bytes());
    digest.update(bytes);
}

/// The fixed number of distinct page visits accepted by a v1 wait batch.
pub const WAIT_BATCH_SIZE: usize = 16;

/// Maximum duration of a held Task wait batch in milliseconds.
pub const WAIT_HOLD_MS: u32 = 5_000;

/// Bound a batch response below the unary transport limit.
pub const WAIT_BATCH_RESPONSE_BYTES: u32 = 1024 * 1024;

/// Upper bound for the encoded visit, including its repeated-field framing.
pub fn wait_visit_size(visit: &impl buffa::Message) -> u32 {
    visit
        .compute_size(&mut buffa::SizeCache::new())
        .saturating_add(6)
}

/// Negotiated support for the fixed v1 wait batch.
pub const LATEST_TASK_REPORT_CAPABILITY: &str = "formation.latest-task-report-v1";

pub const WAIT_BATCH_CAPABILITY: &str = "formation.wait-batch-v1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipient_is_a_target_not_an_actor() {
        let intent = Intent::TaskCreate {
            recipient: "other",
            summary: "summary",
            editable_paths: &[],
            acceptance: &[],
        };
        assert_eq!(intent.targets(), Targets::Recipient("other"));
        assert_eq!(intent.route().authority(false), Some(Authority::SingleSeat));
        assert_eq!(intent.route().authority(true), None);
        assert_eq!(Route::from_code(1), Some(Route::TaskCreate));
        assert_eq!(Route::from_code(0), None);
        assert_eq!(Route::from_code(4), Some(Route::TaskWait));
        assert_eq!(Route::from_code(10), Some(Route::TeamList));
        assert_eq!(Route::from_code(11), Some(Route::MemberList));
        assert_eq!(Route::from_code(12), Some(Route::PaneList));
        assert_eq!(Route::from_code(13), Some(Route::TaskClose));
        assert_eq!(Route::from_code(14), Some(Route::TaskCancel));
        assert_eq!(Route::from_code(15), Some(Route::TeamRename));
        assert_eq!(Route::from_code(16), Some(Route::TeamClose));
        assert_eq!(Route::from_code(17), Some(Route::TaskWaitOpen));
        assert_eq!(Route::from_code(18), Some(Route::MemberRebindPreview));
        assert_eq!(Route::from_code(19), Some(Route::MemberRebind));
        assert_eq!(Route::from_code(20), Some(Route::MemberRestart));
        assert_eq!(Route::from_code(21), Some(Route::MessageSent));
        assert_eq!(Route::from_code(22), Some(Route::MemberSeating));
        assert_eq!(Route::from_code(23), None);
        assert_eq!(Route::TeamShow.authority(true), Some(Authority::Operator));
        assert_eq!(
            Route::MemberShow.authority(false),
            Some(Authority::OwnContexts)
        );
        assert_eq!(
            Route::TaskWait.authority(false),
            Some(Authority::ReportReader)
        );
    }

    #[test]
    fn list_mutation_and_open_wait_wire_numbers_stay_distinct() {
        use crate::azami::v1::{
            CancelAssignmentRequest, CancelAssignmentResponse, CloseAssignmentRequest,
            CloseAssignmentResponse, EndRunRequest, EndRunResponse, ExecuteFormationEntryRequest,
            ExecuteFormationEntryResponse, FormationEntryRoute, ListActiveTeamsRequest,
            ListActiveTeamsResponse, ListMemberPanesRequest, ListMemberPanesResponse,
            ManagedRestartStatus, MemberRebindPreview, MemberRebindResult, OpenTaskWait,
            PreviewMemberRebind, ReadOpenTaskWait, RebindMember, RenameTeamRequest,
            RenameTeamResponse, RequestManagedRestartRequest,
            execute_formation_entry_request::Command, execute_formation_entry_response::Result,
        };

        for (number, route) in [
            (10, FormationEntryRoute::TeamList),
            (11, FormationEntryRoute::MemberList),
            (12, FormationEntryRoute::PaneList),
            (13, FormationEntryRoute::TaskClose),
            (14, FormationEntryRoute::TaskCancel),
            (15, FormationEntryRoute::TeamRename),
            (16, FormationEntryRoute::TeamClose),
            (17, FormationEntryRoute::TaskWaitOpen),
            (18, FormationEntryRoute::MemberRebindPreview),
            (19, FormationEntryRoute::MemberRebind),
            (20, FormationEntryRoute::MemberRestart),
            (21, FormationEntryRoute::MessageSent),
            (22, FormationEntryRoute::MemberSeating),
        ] {
            assert_eq!(route as i32, number);
        }
        for (number, command) in [
            (10u8, Command::from(ListActiveTeamsRequest::default())),
            (11, Command::from(ListMemberPanesRequest::default())),
            (12, Command::from(CloseAssignmentRequest::default())),
            (13, Command::from(CancelAssignmentRequest::default())),
            (14, Command::from(RenameTeamRequest::default())),
            (15, Command::from(EndRunRequest::default())),
        ] {
            let request = ExecuteFormationEntryRequest {
                command: Some(command),
                ..Default::default()
            };
            assert_eq!(request.encode_to_vec(), [(number << 3) | 2, 0]);
        }
        for (number, result) in [
            (9u8, Result::from(ListActiveTeamsResponse::default())),
            (10, Result::from(ListMemberPanesResponse::default())),
            (11, Result::from(CloseAssignmentResponse::default())),
            (12, Result::from(CancelAssignmentResponse::default())),
            (13, Result::from(RenameTeamResponse::default())),
            (14, Result::from(EndRunResponse::default())),
        ] {
            let response = ExecuteFormationEntryResponse {
                result: Some(result),
                ..Default::default()
            };
            assert_eq!(response.encode_to_vec(), [(number << 3) | 2, 0]);
        }
        let request = ExecuteFormationEntryRequest {
            command: Some(Command::from(ReadOpenTaskWait::default())),
            ..Default::default()
        };
        let response = ExecuteFormationEntryResponse {
            result: Some(Result::from(OpenTaskWait::default())),
            ..Default::default()
        };
        // Tag 17 with wire type 2 uses a two-byte key and an empty payload.
        assert_eq!(request.encode_to_vec(), [0x8a, 0x01, 0]);
        assert_eq!(response.encode_to_vec(), [0x8a, 0x01, 0]);
        for (tag, command, result) in [
            (
                0x92,
                Command::from(PreviewMemberRebind::default()),
                Result::from(MemberRebindPreview::default()),
            ),
            (
                0x9a,
                Command::from(RebindMember::default()),
                Result::from(MemberRebindResult::default()),
            ),
            (
                0xa2,
                Command::from(RequestManagedRestartRequest::default()),
                Result::from(ManagedRestartStatus::default()),
            ),
        ] {
            assert_eq!(
                ExecuteFormationEntryRequest {
                    command: Some(command),
                    ..Default::default()
                }
                .encode_to_vec(),
                [tag, 0x01, 0]
            );
            assert_eq!(
                ExecuteFormationEntryResponse {
                    result: Some(result),
                    ..Default::default()
                }
                .encode_to_vec(),
                [tag, 0x01, 0]
            );
        }
    }

    #[test]
    fn announcement_extensions_keep_their_assigned_wire_tags() {
        use crate::azami::v1::{
            CoordinatorAnnouncementReceipt, Message, PrepareFormationEntryRequest,
            PrepareTeamMessage, TeamMessageReceipt, TeamMessageResponse,
            prepare_team_message::Destination, team_message_response::Result,
        };

        let destination = PrepareTeamMessage {
            destination: Some(Destination::AllCoordinators(true)),
            ..Default::default()
        };
        let reply = TeamMessageResponse {
            result: Some(Result::from(CoordinatorAnnouncementReceipt::default())),
            ..Default::default()
        };
        let receipt = TeamMessageReceipt {
            operator_sender: true,
            ..Default::default()
        };
        let notice = Message {
            operator_sender: true,
            announcement: true,
            ..Default::default()
        };
        let preparation = PrepareFormationEntryRequest {
            operator_message: true,
            ..Default::default()
        };
        assert_eq!(destination.encode_to_vec(), [0x90, 0x01, 1]);
        assert_eq!(reply.encode_to_vec(), [0x9a, 0x01, 0]);
        assert_eq!(receipt.encode_to_vec(), [0xa0, 0x01, 1]);
        assert_eq!(notice.encode_to_vec(), [0xa8, 0x01, 1, 0xb0, 0x01, 1]);
        assert_eq!(preparation.encode_to_vec(), [0xb8, 0x01, 1]);
    }

    #[test]
    fn omitted_task_spellings_are_equivalent_but_a_pinned_target_is_separate() {
        let report = |task| Intent::TaskWrite {
            task,
            kind: ReportKind::Result,
            body: b"line\n",
        };
        assert_eq!(report(None).targets(), report(Some("")).targets());
        assert_ne!(
            report(None).targets(),
            report(Some("task:resolved")).targets()
        );
        assert_eq!(
            report(None).payload_digest(),
            report(Some("task:resolved")).payload_digest()
        );
    }

    #[test]
    fn payload_digest_preserves_body_bytes_and_ordered_field_boundaries() {
        let report = |kind, body| Intent::TaskWrite {
            task: None,
            kind,
            body,
        };
        assert_ne!(
            report(ReportKind::Result, b"line").payload_digest(),
            report(ReportKind::Result, b"line\n").payload_digest()
        );
        assert_ne!(
            report(ReportKind::Result, b"line").payload_digest(),
            report(ReportKind::Progress, b"line").payload_digest()
        );

        fn create(paths: &[String], acceptance: &[String]) -> [u8; 32] {
            Intent::TaskCreate {
                recipient: "recipient",
                summary: "summary",
                editable_paths: paths,
                acceptance,
            }
            .payload_digest()
        }

        let a = "a".to_owned();
        let b = "b".to_owned();
        assert_ne!(
            create(&[a.clone(), b.clone()], &[]),
            create(&[b.clone(), a.clone()], &[])
        );
        assert_ne!(create(&[a.clone(), b.clone()], &[]), create(&[a], &[b]));
    }
}
