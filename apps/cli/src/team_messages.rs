//! Command syntax and diagnostics for private Team Messages.

use azami_client::{ClientError, team_messages::MessageCallError};
use azami_i18n::{Language, MessageValue};
use clap::{Args, Subcommand};

use crate::{Failure, catalog::cached_product_catalog};
pub use azami_formation::message::{MESSAGE_BODY_LIMIT, MessageBodyError};

#[derive(Subcommand)]
pub enum MessageCommand {
    /// Send private text from standard input, or look up one previous write.
    Write(MessageWriteArgs),
    /// Read the latest received Message, browse history, or read one Message by ID.
    Read(MessageReadArgs),
    /// List the Messages you sent and their delivery status.
    List(MessageListArgs),
}

#[derive(Args)]
pub struct MessageWriteArgs {
    /// Choose a Team name or ID, coordinator, or member with --member.
    #[arg(value_name = "DESTINATION", required_unless_present_any = ["command_id", "all_coordinators"])]
    pub destination: Option<String>,
    /// Select the recipient by Member ID or Role ID when the destination is member.
    #[arg(value_name = "MEMBER", requires = "destination")]
    pub member_target: Option<String>,
    /// Send to the active coordinators.
    #[arg(long, visible_alias = "all", conflicts_with_all = ["destination", "member", "member_target", "member_id", "command_id"])]
    pub all_coordinators: bool,
    /// Use the Operator credential.
    #[arg(long, conflicts_with_all = ["team", "destination", "member", "member_target", "member_id"])]
    pub operator: bool,
    /// Choose the acting Team by name or ID.
    #[arg(long, value_name = "TEAM")]
    pub team: Option<String>,
    /// Select a seated recipient by Member ID or Role ID in your active Team.
    #[arg(long, value_name = "MEMBER", requires = "destination")]
    pub member: Option<String>,
    /// Select a seated recipient by exact Member ID when the destination is member.
    #[arg(long, value_name = "MEMBER_ID", requires = "destination", conflicts_with_all = ["member", "member_target"])]
    pub member_id: Option<String>,
    /// Check an earlier write. Use the original Team ID and redirect stdin from the null device.
    #[arg(short = 'c', long, conflicts_with_all = ["destination", "member", "member_target", "member_id"])]
    pub command_id: Option<String>,
}

#[derive(Args)]
pub struct MessageListArgs {
    /// List sent Messages.
    #[arg(long, required = true)]
    pub sent: bool,
    /// List only Messages still waiting or with an unknown delivery outcome.
    #[arg(long)]
    pub undelivered: bool,
    /// Choose the acting Team by name or ID.
    #[arg(long, value_name = "TEAM")]
    pub team: Option<String>,
}

#[derive(Args)]
pub struct MessageReadArgs {
    /// Read one full Message ID.
    #[arg(value_name = "MESSAGE")]
    pub message: Option<String>,
    /// Choose the acting Team by name or ID.
    #[arg(long, value_name = "TEAM")]
    pub team: Option<String>,
    /// Browse received Messages in newest-first order.
    #[arg(long, conflicts_with = "message")]
    pub history: bool,
    /// Continue the same inbox history traversal.
    #[arg(long, conflicts_with = "message")]
    pub page_token: Option<String>,
    /// Return 1 to 50 Messages. The default is 20.
    #[arg(long, conflicts_with = "message", value_parser = clap::value_parser!(u32).range(1..=50))]
    pub page_size: Option<u32>,
}

impl MessageWriteArgs {
    /// The explicit Member destination, from either spelling.
    pub fn recipient(&self) -> Option<&str> {
        self.member_target.as_deref().or(self.member.as_deref())
    }
}

impl MessageCommand {
    pub(crate) fn validate(&self) -> Result<(), Failure> {
        let (team, next) = match self {
            Self::Write(args) => {
                let agrees = args
                    .member_target
                    .as_ref()
                    .zip(args.member.as_ref())
                    .is_none_or(|(target, option)| target == option);
                let recipient = args.member_id.as_deref().or_else(|| args.recipient());
                let valid = agrees
                    && match args.destination.as_deref() {
                        Some("coordinator") => recipient.is_none(),
                        Some("member") => recipient.is_some_and(identifier),
                        Some(team) => recipient.is_none() && team_selector(team),
                        None => {
                            args.all_coordinators
                                || (args.team.is_some() || args.operator)
                                    && args.command_id.as_deref().is_some_and(identifier)
                        }
                    };
                if !valid {
                    let mut failure = MessageFailure::new(
                        MessageCallError::InvalidInput,
                        "azami message write --help",
                    );
                    if recipient.is_none()
                        && let Some(destination) = &args.destination
                        && !matches!(destination.as_str(), "member" | "coordinator")
                        && identifier(destination)
                        && !team_selector(destination)
                    {
                        failure.invalid_destination = Some((
                            destination.clone(),
                            args.team
                                .as_ref()
                                .filter(|team| team_selector(team))
                                .cloned(),
                        ));
                    }
                    return Err(Failure::Message(Box::new(failure)));
                }
                (args.team.as_deref(), "azami message write --help")
            }
            Self::List(args) => (args.team.as_deref(), "azami message list --help"),
            Self::Read(args) => {
                let next = "azami message read --help";
                if args
                    .message
                    .as_deref()
                    .is_some_and(|message| !identifier(message))
                {
                    return Err(message_failure(MessageCallError::InvalidInput, next));
                }
                (args.team.as_deref(), next)
            }
        };
        if team.is_some_and(|team| !team_selector(team)) {
            return Err(message_failure(MessageCallError::InvalidInput, next));
        }
        Ok(())
    }
}

fn identifier(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

fn team_selector(value: &str) -> bool {
    crate::TeamName::parse(value).is_ok() || value.strip_prefix("run:").is_some_and(identifier)
}

/// A failure and its operation-specific recovery target.
#[derive(Debug)]
pub struct MessageFailure {
    pub command_id: Option<String>,
    pub prepare_timed_out: bool,
    pub error: MessageCallError,
    pub next: String,
    pub lookup: bool,
    pub team_address: bool,
    /// The rejected selector and its explicit, valid sender Team, if any.
    pub invalid_destination: Option<(String, Option<String>)>,
    pub candidates: Vec<(String, String)>,
    pub skipped_unseated_teams: Box<[String]>,
}

pub fn message_failure(error: MessageCallError, next: impl Into<String>) -> Failure {
    Failure::Message(Box::new(MessageFailure::new(error, next)))
}

impl MessageFailure {
    fn new(error: MessageCallError, next: impl Into<String>) -> Self {
        Self {
            command_id: None,
            prepare_timed_out: false,
            error,
            next: next.into(),
            lookup: false,
            team_address: false,
            invalid_destination: None,
            candidates: Vec::new(),
            skipped_unseated_teams: Box::default(),
        }
    }

    pub(crate) fn classification(&self) -> (&'static str, bool, &str, u8) {
        use MessageCallError as Error;
        let (code, retry, exit) = match self.error {
            Error::InvalidInput
            | Error::Blank
            | Error::TooLarge
            | Error::Encoding
            | Error::Unreadable
            | Error::Page => ("invalid_arguments", false, 2),
            Error::Secret => ("ledger_contains_secret", false, 2),
            Error::Source => ("message_source_seat_required", false, 6),
            Error::DestinationUnavailable => ("message_destination_unavailable", false, 5),
            Error::CrossTeamCoordinatorRequired => {
                ("message_cross_team_coordinator_required", false, 5)
            }
            Error::DestinationChanged => ("message_destination_changed", false, 5),
            Error::AudienceLimit => ("message_audience_limit", false, 5),
            Error::EmptyAudience => ("message_audience_empty", false, 5),
            Error::AnnouncementExpired => ("message_announcement_expired", false, 5),
            Error::AnnouncementResponseTooLarge => {
                ("message_announcement_response_too_large", false, 5)
            }
            Error::Conflict => ("ledger_command_conflict", false, 5),
            Error::Unknown => ("client_outcome_unknown", false, 9),
            Error::OutcomeUnavailable => ("message_outcome_unavailable", false, 9),
            Error::NotRecorded => ("message_not_recorded", true, 5),
            Error::NotFound => ("message_not_found", false, 5),
            Error::FullIdRequired => ("message_full_id_required", false, 5),
            Error::BodyMissing => ("message_body_missing", false, 1),
            Error::SentListUnsupported => ("client_protocol_incompatible", false, 13),
            Error::Rate { .. } => ("message_rate_limited", false, 5),
            Error::Capacity => ("message_capacity_exhausted", false, 5),
            Error::Pending { .. } => ("message_outcome_pending", true, 9),
            Error::Connection(error) => (
                error.code(),
                self.lookup && error.retry_safe(),
                error.exit_code(),
            ),
        };
        (code, retry, &self.next, exit)
    }

    pub(crate) fn message(&self, language: Language) -> String {
        use MessageCallError as Error;
        let seconds = match self.error {
            Error::Rate { retry_after_ms } => retry_after_ms.map(|ms| ms.div_ceil(1000)),
            Error::Pending { remaining_ms } => Some(remaining_ms.div_ceil(1000)),
            _ => None,
        }
        .map(|seconds| seconds.to_string())
        .unwrap_or_default();
        let key = match self.error {
            Error::InvalidInput if self.invalid_destination.is_some() => {
                "cli-message-invalid-destination"
            }
            Error::InvalidInput => "cli-message-invalid-input",
            Error::Blank => "cli-message-body-blank",
            Error::TooLarge => "cli-message-body-too-large",
            Error::Encoding => "cli-message-body-encoding",
            Error::Unreadable => "cli-message-body-unreadable",
            Error::Secret => "cli-message-secret",
            Error::Source => "cli-message-source-required",
            Error::DestinationUnavailable => "cli-message-destination-unavailable",
            Error::CrossTeamCoordinatorRequired => "cli-message-cross-team-coordinator-required",
            Error::DestinationChanged => "cli-message-destination-changed",
            Error::AudienceLimit => "cli-message-audience-limit",
            Error::EmptyAudience => "cli-message-audience-empty",
            Error::AnnouncementExpired => "cli-message-announcement-expired",
            Error::AnnouncementResponseTooLarge => "cli-message-announcement-response-too-large",
            Error::Conflict => "cli-message-conflict",
            Error::Unknown => "cli-message-unknown",
            Error::OutcomeUnavailable => "cli-message-unavailable-outcome",
            Error::NotRecorded => "cli-message-not-recorded",
            Error::NotFound => "cli-message-not-found",
            Error::FullIdRequired if self.lookup => "cli-message-lookup-full-id-required",
            Error::FullIdRequired => "cli-message-full-id-required",
            Error::BodyMissing => "cli-message-body-missing",
            Error::SentListUnsupported => "cli-message-sent-unsupported",
            Error::Page => "cli-message-page-invalid",
            Error::Rate {
                retry_after_ms: Some(_),
            } => "cli-message-rate-after",
            Error::Rate {
                retry_after_ms: None,
            } => "cli-message-rate",
            Error::Capacity => "cli-message-capacity",
            Error::Pending { .. } => "cli-message-pending",
            Error::Connection(ClientError::ExactMessageRecipientUnsupported) => {
                "cli-message-exact-recipient-unsupported"
            }
            Error::Connection(ClientError::ProtocolIncompatible) => "cli-message-incompatible",
            Error::Connection(_) if self.lookup => "cli-message-lookup-connection",
            Error::Connection(_) => "cli-message-connection",
        };
        let advice = if matches!(
            self.error,
            Error::AudienceLimit | Error::AnnouncementResponseTooLarge
        ) {
            render(
                language,
                if self.next.ends_with("--operator") {
                    "cli-message-announcement-relay"
                } else {
                    "cli-message-announcement-individual"
                },
                &[],
            )
        } else {
            String::new()
        };
        let message = render(
            language,
            key,
            &[
                ("seconds", MessageValue::Text(&seconds)),
                ("advice", MessageValue::Text(&advice)),
            ],
        );
        if self.team_address
            && matches!(
                self.error,
                Error::DestinationUnavailable | Error::DestinationChanged
            )
        {
            let advice = render(language, "cli-message-team-address-advice", &[]);
            return format!("{message} {advice}");
        }
        if let Some(skipped) = announcement_skipped_line(language, &self.skipped_unseated_teams) {
            return format!("{message}\n{skipped}");
        }
        if self.candidates.is_empty() {
            return message;
        }
        let heading = render(language, "cli-message-recipient-candidates", &[]);
        let rows = self
            .candidates
            .iter()
            .map(|(member, role)| format!("{} | {}", member.escape_debug(), role.escape_debug()))
            .collect::<Vec<_>>()
            .join("\n");
        format!("{message}\n{heading}\n{rows}")
    }
}

pub fn announcement_skipped_line(language: Language, teams: &[String]) -> Option<String> {
    (!teams.is_empty()).then(|| {
        let teams = teams
            .iter()
            .map(|team| team.escape_debug().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        render(
            language,
            "cli-message-announcement-skipped-unseated",
            &[("teams", MessageValue::Text(&teams))],
        )
    })
}

pub fn render(language: Language, key: &str, values: &[(&str, MessageValue<'_>)]) -> String {
    let lookup = |language| cached_product_catalog(language)?.render(key, values).ok();
    lookup(language)
        .or_else(|| lookup(Language::English))
        .unwrap_or_else(|| key.to_owned())
}

pub fn escape_body(body: &str) -> String {
    crate::formation::escape_terminal_text(body, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn missing_live_body_reports_data_loss_in_both_languages() {
        let failure = message_failure(MessageCallError::BodyMissing, "");
        let report = failure.report();
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["code"], "message_body_missing");
        assert_eq!(json["exit_code"], 1);
        assert_eq!(json["retry_safe"], false);
        assert_eq!(json["next_commands"], serde_json::json!([]));
        assert!(report.message.contains("before the retention deadline"));
        assert!(
            failure
                .terminal_report(Language::Japanese)
                .message
                .contains("保存期限前")
        );
    }

    #[test]
    fn unsupported_sent_list_has_its_own_diagnostic() {
        let failure = message_failure(
            MessageCallError::SentListUnsupported,
            "azami message list --help",
        );
        let report = failure.report();
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["code"], "client_protocol_incompatible");
        assert_eq!(json["exit_code"], 13);
        assert!(
            report
                .message
                .contains("does not support listing sent Messages yet")
        );
        assert!(
            failure
                .terminal_report(Language::Japanese)
                .message
                .contains("まだ送信済みの一覧に対応していません")
        );
    }

    #[test]
    fn confirmed_unrecorded_message_can_be_sent_again() {
        let failure = message_failure(MessageCallError::NotRecorded, "azami message write --help");
        let json = serde_json::to_value(failure.report()).unwrap();
        assert_eq!(json["code"], "message_not_recorded");
        assert_eq!(json["retry_safe"], true);
        assert_eq!(json["exit_code"], 5);
        assert!(failure.report().message.contains("Send it again."));
        assert!(
            failure
                .terminal_report(Language::Japanese)
                .message
                .contains("記録されていません。送り直してください。")
        );
    }

    #[test]
    fn routes_and_help_use_the_same_command_tree() {
        for args in [
            &["message", "write", "coordinator"][..],
            &["message", "write", "member", "--member", "test"][..],
            &["message", "write", "member", "test"][..],
            &["message", "read", "1a2b3c4d"][..],
            &["message", "write", "run:target"][..],
            &["message", "write", "named-team", "--team", "source"][..],
            &[
                "message",
                "write",
                "--team",
                "run:source",
                "--command-id",
                "command",
            ][..],
            &["message", "read", "message:fixture"][..],
            &["message", "read", "--page-size", "10"][..],
            &["message", "list", "--sent"][..],
            &[
                "message",
                "list",
                "--sent",
                "--undelivered",
                "--team",
                "run:source",
                "--json",
            ][..],
        ] {
            let parsed =
                crate::Cli::try_parse_from(["azami"].into_iter().chain(args.iter().copied()))
                    .unwrap();
            let crate::Command::Message(command) = parsed.command else {
                panic!("expected Message command")
            };
            command.validate().unwrap();
        }
        for args in [
            &["message", "write", "member"][..],
            &["message", "write", "member", "first", "--member", "second"][..],
            &["message", "write", "Invalid-Team"][..],
            &["message", "write", "coordinator", "--operator"][..],
            &[
                "message",
                "write",
                "coordinator",
                "--team",
                "run:source",
                "--command-id",
                "command",
            ][..],
            &["message", "read", "message:fixture", "--page-size", "5"][..],
            &["message", "list", "--undelivered"][..],
            &["message", "list", "--sent", "--team", "Invalid-Team"][..],
        ] {
            let parsed =
                crate::Cli::try_parse_from(["azami"].into_iter().chain(args.iter().copied()));
            if let Ok(parsed) = parsed {
                let crate::Command::Message(command) = parsed.command else {
                    panic!("expected Message command")
                };
                assert!(command.validate().is_err());
            }
        }
        for language in [Language::English, Language::Japanese] {
            let mut command = crate::help::command(language);
            let help = command
                .find_subcommand_mut("message")
                .unwrap()
                .find_subcommand_mut("write")
                .unwrap()
                .render_long_help()
                .to_string();
            assert!(help.contains("</dev/null"));
            assert!(help.contains("16 KiB"));
            assert!(help.contains("azami message write --all < notice.txt"));
            assert!(help.contains("--operator"));
            assert!(!help.contains("review-1"));
            assert!(help.contains("team_id"));
            assert!(help.contains("message write run:target"));
            assert!(help.contains("message write member lead"));
            let read_help = command
                .find_subcommand_mut("message")
                .unwrap()
                .find_subcommand_mut("read")
                .unwrap()
                .render_long_help()
                .to_string();
            assert!(read_help.contains("message write run:original-source"));
            if language == Language::Japanese {
                assert!(help.contains("宛先の Team 名か ID"));
                assert!(help.contains("正確な役名または Member ID"));
                assert!(help.contains("新規送信では --command-id を外してください"));
                assert!(read_help.contains("完全な Message ID"));
            } else {
                assert!(help.contains("Look up an earlier write using its original Command ID"));
                assert!(help.contains("Choose a recipient Team name or ID"));
                assert!(help.contains("exact Role or Member ID"));
                assert!(read_help.contains("Read one full Message ID or eight hex digits"));
            }
            let team_help = command
                .find_subcommand_mut("team")
                .unwrap()
                .find_subcommand_mut("list")
                .unwrap()
                .render_long_help()
                .to_string();
            assert!(team_help.contains("coordinator_node_id"));
        }
    }
}
