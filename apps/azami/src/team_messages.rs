//! Local stdin, seat selection and presentation for Message commands.

#[cfg(any(test, unix))]
use azami_cli::team_messages::MessageFailure;
use azami_cli::team_messages::{MESSAGE_BODY_LIMIT, MessageBodyError};
use azami_cli::team_messages::{MessageCommand, message_failure};
use azami_cli::team_messages::{escape_body, render};
use azami_client::team_messages::MessageCallError;
#[cfg(any(test, unix))]
use azami_client::team_messages::{
    CoordinatorAnnouncementReceipt, SentTeamMessagePage, TeamMessagePage, TeamMessageReceipt,
};
#[cfg(unix)]
use azami_client::team_messages::{
    ListSentTeamMessages, LookupTeamMessage, PrepareTeamMessage, ReadTeamMessage,
    TeamMessageRequest, prepare_team_message::Destination, team_message_request::Action,
    team_message_response::Result as WireResult,
};
use azami_storage::messages::DirectDeliveryNotice;
#[cfg(any(test, unix))]
use serde_json::{Value, json};
#[cfg(unix)]
use sha2::{Digest as _, Sha256};
use std::io::{IsTerminal as _, Read as _};

use super::*;

const WRITE_HELP: &str = "azami message write --help";
#[cfg(any(test, unix))]
const READ_HELP: &str = "azami message read --help";

pub(super) fn window_task_notice(
    tag: Option<&str>,
    team: &azami_formation::RunId,
    member: &azami_formation::MemberId,
    tasks: &[&azami_formation::TaskId],
) -> Option<String> {
    use azami_i18n::MessageValue;

    const KEY: &str = "formation-notice-member-window-missing";
    let language = tag.and_then(Language::from_locale).unwrap_or_default();
    let command = format!(
        "azami member rebind --team {} {}",
        azami_cli::quote_shell_word(&team.0),
        azami_cli::quote_shell_word(&member.0),
    );
    let count = tasks.len().to_string();
    let remaining = tasks.len().saturating_sub(5);
    let listed = tasks
        .iter()
        .take(5)
        .map(|task| task.0.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let more = if remaining == 0 {
        String::new()
    } else {
        azami_cli::team_messages::render(
            language,
            "formation-notice-member-window-missing-more",
            &[("remaining", MessageValue::Text(&remaining.to_string()))],
        )
    };
    let body = azami_cli::team_messages::render(
        language,
        KEY,
        &[
            ("member", MessageValue::Text(&member.0)),
            ("count", MessageValue::Text(&count)),
            ("tasks", MessageValue::Text(&listed)),
            ("more", MessageValue::Text(&more)),
            ("command", MessageValue::Text(&command)),
        ],
    );
    (body != KEY).then_some(body)
}

#[derive(Clone, Copy)]
enum DeliveryIssue {
    Window,
    Checking,
    LegacyTimeout,
    TooLarge,
    Unconfirmed,
}

impl DeliveryIssue {
    fn from_reason(reason: &str) -> Option<Self> {
        Some(match reason {
            "The recipient's seated window is no longer available."
            | "The recipient's window changed before input."
            | "The Worker could not identify the recipient's current window."
            | "The previous delivery route found a different conversation."
            | "The previous delivery route could not verify the recipient's conversation."
            | "The previous delivery route could no longer verify the recipient's seat."
            | "The recipient's Codex conversation could not be verified." => Self::Window,
            "Codex is still working in the recipient's thread. The Worker will check again."
            | "Codex was idle and the Worker will check again before resending."
            | "Codex could not confirm delivery. The Worker will check after reconnecting."
            | "legacy_pending"
            | "awaiting_first_turn" => Self::Checking,
            "The previous delivery route timed out before confirming input." => Self::LegacyTimeout,
            "The previous delivery route could not accept the Message size." => Self::TooLarge,
            "Could not confirm delivery. The body may already be in the recipient's window."
            | "Codex did not confirm input."
            | "The agent's native route did not confirm input."
            | "expired"
            | "unconfirmed" => Self::Unconfirmed,
            _ => return None,
        })
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Window => "formation-delivery-reason-window",
            Self::Checking => "formation-delivery-reason-checking",
            Self::LegacyTimeout => "formation-delivery-reason-legacy-timeout",
            Self::TooLarge => "formation-delivery-reason-size",
            Self::Unconfirmed => "formation-delivery-reason-unconfirmed",
        }
    }
}

fn delivery_action(issue: Option<DeliveryIssue>, unknown: bool) -> &'static str {
    match (issue, unknown) {
        (Some(DeliveryIssue::Checking), _) => "formation-delivery-action-wait",
        (_, true) => "formation-delivery-action-confirm",
        (Some(DeliveryIssue::TooLarge), false) => "formation-delivery-action-shorter",
        _ => "formation-delivery-action-window",
    }
}

fn bounded_line(text: &str, limit: usize) -> String {
    let mut characters = text
        .split(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or_default()
        .trim()
        .chars();
    let mut line: String = characters.by_ref().take(limit).collect();
    if characters.next().is_some() {
        line.pop();
        line.push('…');
    }
    escape_body(&line)
}

pub(super) fn delivery_notice(tag: &str, notice: &DirectDeliveryNotice) -> Option<String> {
    use azami_i18n::MessageValue::Text;

    let language = Language::from_locale(tag).unwrap_or_default();
    let issue = DeliveryIssue::from_reason(&notice.reason);
    let unknown = notice.input_unknown
        || matches!(
            issue,
            Some(DeliveryIssue::LegacyTimeout | DeliveryIssue::Unconfirmed)
        );
    let status = if notice.delivered {
        "cli-message-delivery-handed-off"
    } else if unknown {
        "cli-message-delivery-unknown"
    } else {
        "cli-message-delivery-waiting"
    };
    let action = if notice.delivered {
        "formation-delivery-action-resolved"
    } else {
        delivery_action(issue, unknown)
    };
    let kind = if notice.report {
        "formation-delivery-kind-report"
    } else {
        "formation-delivery-kind-message"
    };
    let sender = format!(
        "{} / {}",
        bounded_line(&notice.sender_team, 32),
        bounded_line(&notice.sender_member, 32)
    );
    let recipient = format!(
        "{} / {}",
        bounded_line(&notice.recipient_team, 32),
        bounded_line(&notice.recipient_member, 32)
    );
    let time = azami_cli::format_unix_millis(notice.written_ms)
        .unwrap_or_else(|| notice.written_ms.to_string());
    let preview = bounded_line(&notice.excerpt, 80);
    let preview = if preview.is_empty() {
        render(language, "formation-delivery-preview-empty", &[])
    } else {
        preview
    };
    let reason = issue.map_or(
        "formation-delivery-reason-unavailable",
        DeliveryIssue::reason,
    );
    let key = "formation-delivery-notice";
    let body = render(
        language,
        key,
        &[
            ("kind", Text(&render(language, kind, &[]))),
            ("status", Text(&render(language, status, &[]))),
            ("sender", Text(&sender)),
            ("recipient", Text(&recipient)),
            ("time", Text(&time)),
            ("preview", Text(&preview)),
            ("reason", Text(&render(language, reason, &[]))),
            ("action", Text(&render(language, action, &[]))),
        ],
    );
    (body != key).then_some(body)
}

pub(super) async fn run(
    command: MessageCommand,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let body = match &command {
        MessageCommand::Write(args) => {
            if args.command_id.is_some() {
                if !stdin_is_lookup_safe() {
                    return Err(Failure::MessageLookupWithWriteInput);
                }
                None
            } else {
                Some(read_body(io::stdin().lock())?)
            }
        }
        MessageCommand::Read(_) | MessageCommand::List(_) => None,
    };
    #[cfg(not(unix))]
    {
        let _ = (body, json, language);
        Err(message_failure(
            MessageCallError::Source,
            "azami member show",
        ))
    }
    #[cfg(unix)]
    {
        let args = match command {
            MessageCommand::Write(args) if args.operator => {
                return operator_message(args.command_id, body, json, language).await;
            }
            MessageCommand::Write(args) if args.command_id.is_none() => args,
            MessageCommand::Write(args) => {
                let command_id = args.command_id.expect("lookup mode requires a Command ID");
                let action = Action::Lookup(Box::new(LookupTeamMessage {
                    command_id: command_id.clone(),
                    ..Default::default()
                }));
                let (actor, result) = shared_read(action, args.team.as_deref()).await?;
                let recovery = lookup_command(&actor.run, &command_id);
                let result = result.map_err(|error| lookup_failure(error, &recovery))?;
                return match result {
                    WireResult::Recorded(receipt) => {
                        let canonical =
                            receipt.message_id.strip_prefix("message:").ok_or_else(|| {
                                message_failure(
                                    ClientError::ProtocolIncompatible.into(),
                                    WRITE_HELP,
                                )
                            })?;
                        let recovery = lookup_command(&actor.run, canonical);
                        write_receipt(&receipt, json, language, canonical, recovery)
                    }
                    WireResult::Announcement(receipt) => {
                        let canonical = announcement_lookup_id(&receipt, &command_id)?;
                        let recovery = lookup_command(&actor.run, canonical);
                        write_announcement(&receipt, json, language, canonical, recovery)
                    }
                    WireResult::Pending(pending) => Err(lookup_failure(
                        MessageCallError::Pending {
                            remaining_ms: pending.remaining_ms,
                        },
                        &recovery,
                    )),
                    _ => Err(message_failure(
                        ClientError::ProtocolIncompatible.into(),
                        WRITE_HELP,
                    )),
                };
            }
            MessageCommand::Read(args) => return read_messages(args, json, language).await,
            MessageCommand::List(args) => return list_sent(args, json, language).await,
        };
        send(
            args,
            body.expect("fresh write has validated input"),
            json,
            language,
        )
        .await
    }
}

#[cfg(unix)]
async fn list_sent(
    args: azami_cli::team_messages::MessageListArgs,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    const HELP: &str = "azami message list --help";
    let action = Action::ListSent(Box::new(ListSentTeamMessages {
        undelivered: args.undelivered,
        ..Default::default()
    }));
    let (_, result) = shared_read(action, args.team.as_deref())
        .await
        .map_err(|failure| match failure {
            Failure::MemberConnection(ClientError::ProtocolIncompatible) => sent_list_unsupported(),
            other => other,
        })?;
    let WireResult::Sent(page) = result.map_err(|error| match error {
        MessageCallError::Connection(ClientError::ProtocolIncompatible) => sent_list_unsupported(),
        other => message_failure(other, HELP),
    })?
    else {
        return Err(sent_list_unsupported());
    };
    crate::private_state::writable_stdout().map_err(Failure::OutputFailed)?;
    let mut output = io::stdout().lock();
    write_sent(&mut output, &page, json, language).map_err(Failure::OutputFailed)?;
    output.flush().map_err(Failure::OutputFailed)
}

#[cfg(unix)]
fn sent_list_unsupported() -> Failure {
    message_failure(
        MessageCallError::SentListUnsupported,
        "azami message list --help",
    )
}

#[cfg(any(test, unix))]
fn write_sent(
    output: &mut impl Write,
    page: &SentTeamMessagePage,
    json_output: bool,
    language: Language,
) -> io::Result<()> {
    let mut messages = Vec::new();
    for item in &page.messages {
        let receipt = item.receipt.as_option().ok_or(io::ErrorKind::InvalidData)?;
        let stage = receipt.delivery_stage.as_deref().unwrap_or("unknown");
        if json_output {
            let mut row = message_metadata_json(receipt);
            row["delivery_stage"] = json!(stage);
            row["delivery_unix_ms"] = json!(item.delivery_unix_ms);
            row["reason"] = json!(receipt.notice_reason);
            row["preview"] = json!(item.preview);
            messages.push(row);
        } else {
            let time = azami_cli::format_unix_millis(receipt.accepted_unix_ms)
                .unwrap_or_else(|| receipt.accepted_unix_ms.to_string());
            let delivery_time = azami_cli::format_unix_millis(item.delivery_unix_ms)
                .unwrap_or_else(|| item.delivery_unix_ms.to_string());
            let label = render(
                language,
                delivery_stage_key(stage).unwrap_or("cli-message-delivery-unknown"),
                &[],
            );
            write!(
                output,
                "{}  {} / {}  {}",
                time,
                sent_line(&receipt.recipient_team_id),
                sent_line(&receipt.recipient_member_id),
                label
            )?;
            if delivery_time != time {
                write!(output, "  {delivery_time}")?;
            }
            let issue = receipt
                .notice_reason
                .as_deref()
                .and_then(DeliveryIssue::from_reason);
            if let Some(reason) = receipt.notice_reason.as_deref() {
                let localized = match reason {
                    "expired" => render(language, "cli-message-notice-short-expired", &[]),
                    "awaiting_first_turn" => render(
                        language,
                        "cli-message-notice-short-awaiting-first-turn",
                        &[],
                    ),
                    "legacy_pending" => render(language, "cli-message-notice-short-pending", &[]),
                    "unconfirmed" => render(language, "cli-message-sent-unconfirmed", &[]),
                    "skipped_capacity" | "suppressed" => {
                        render(language, &notice_label(reason, None, true), &[])
                    }
                    _ => issue
                        .map(|issue| render(language, issue.reason(), &[]))
                        .unwrap_or_else(|| {
                            render(language, "formation-delivery-reason-unavailable", &[])
                        }),
                };
                write!(output, "  {}", sent_line(&localized))?;
            }
            if let Some(preview) = item.preview.as_deref() {
                let line = bounded_line(preview, 80);
                if !line.is_empty() {
                    write!(output, "  {line}")?;
                }
            }
            if receipt.notice_reason.is_some() && matches!(stage, "waiting" | "unknown") {
                let action = render(language, delivery_action(issue, stage == "unknown"), &[]);
                write!(output, "  {}", sent_line(&action))?;
            }
            write!(output, "  {}", sent_line(&receipt.message_id))?;
            writeln!(output)?;
        }
    }
    if json_output {
        serde_json::to_writer(
            output.by_ref(),
            &json!({"messages": messages, "remaining": page.remaining}),
        )?;
        writeln!(output)?;
    } else if page.messages.is_empty() {
        writeln!(output, "{}", render(language, "cli-message-sent-none", &[]))?;
    } else if page.remaining != 0 {
        let count = page.remaining.to_string();
        writeln!(
            output,
            "{}",
            render(
                language,
                "cli-message-sent-remaining",
                &[("count", azami_i18n::MessageValue::Text(&count))]
            )
        )?;
    }
    Ok(())
}

#[cfg(any(test, unix))]
fn sent_line(text: &str) -> String {
    escape_body(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(unix)]
async fn read_messages(
    args: azami_cli::team_messages::MessageReadArgs,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let exact = args.message.is_some();
    let latest = !exact && !args.history && args.page_size.is_none() && args.page_token.is_none();
    let action = Action::Read(Box::new(ReadTeamMessage {
        message_id: args.message.unwrap_or_default(),
        page_token: args.page_token.unwrap_or_default(),
        page_size: if latest {
            1
        } else {
            args.page_size.unwrap_or_default()
        },
        ..Default::default()
    }));
    let (actor, result) = shared_read(action, args.team.as_deref()).await?;
    let read_command = message_history_command(&actor.run);
    let result = result.map_err(|error| {
        let next = match error {
            MessageCallError::FullIdRequired => {
                return message_full_id_required(args.team.as_ref().map(|_| actor.run.as_str()));
            }
            MessageCallError::Source => "azami member show",
            MessageCallError::NotFound | MessageCallError::Page => &read_command,
            MessageCallError::BodyMissing => "",
            _ => READ_HELP,
        };
        message_failure(error, next)
    })?;
    let WireResult::Page(mut page) = result else {
        return Err(message_failure(
            ClientError::ProtocolIncompatible.into(),
            READ_HELP,
        ));
    };
    if latest {
        if page.messages.len() > 1 {
            return Err(message_failure(
                ClientError::ProtocolIncompatible.into(),
                READ_HELP,
            ));
        }
        // History starts explicitly with --history or a paging option.
        page.next_page_token.clear();
    }
    crate::private_state::writable_stdout().map_err(Failure::OutputFailed)?;
    let mut output = io::stdout().lock();
    write_page(
        &mut output,
        &page,
        &read_command,
        args.page_size,
        exact,
        json,
        language,
    )?;
    output.flush().map_err(Failure::OutputFailed)
}

#[cfg(unix)]
fn message_history_command(team: &str) -> String {
    format!(
        "azami message read --team={} --history",
        quote_shell_word(team)
    )
}

#[cfg(unix)]
fn message_full_id_required(team: Option<&str>) -> Failure {
    let next = team.map_or_else(
        || "azami member show".to_owned(),
        |team| format!("{} --json", message_history_command(team)),
    );
    message_failure(MessageCallError::FullIdRequired, next)
}

#[cfg(unix)]
async fn send(
    args: azami_cli::team_messages::MessageWriteArgs,
    body: String,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let team = args.team.as_deref();
    let scope = team.map_or_else(String::new, |team| {
        format!(" --team={}", quote_shell_word(team))
    });
    let (destination, inspect) = if args.all_coordinators {
        (
            Destination::AllCoordinators(true),
            "azami team list".to_owned(),
        )
    } else {
        match args.destination.as_deref() {
            Some("coordinator") => (
                Destination::OwnCoordinator(true),
                "azami member show".to_owned(),
            ),
            Some("member") => (
                Destination::OwnMemberId(args.recipient().expect("checked recipient").to_owned()),
                format!("azami member list{scope}"),
            ),
            Some(target) => {
                let destination = if team_selector_is_name(target) {
                    Destination::CoordinatorTeamName(target.into())
                } else {
                    Destination::CoordinatorTeamId(target.into())
                };
                (
                    destination,
                    format!("azami message write coordinator{scope}"),
                )
            }
            None => {
                return Err(message_failure(MessageCallError::InvalidInput, WRITE_HELP));
            }
        }
    };
    let team_address = matches!(
        destination,
        Destination::CoordinatorTeamId(_) | Destination::CoordinatorTeamName(_)
    );
    let draft = PrepareTeamMessage {
        destination: Some(destination),
        body_sha256: Sha256::digest(body.as_bytes()).to_vec(),
        ..Default::default()
    };
    let (actor, command_id, result) = formation_entry::send_message(team, draft, body.into_bytes())
        .await
        .map_err(|error| match error {
            Failure::MemberConnection(ClientError::MemberBinding(
                azami_client::MemberBindingFailure::ObservationUnavailable,
            )) => error,
            Failure::MemberConnection(error) => write_failure(
                MessageCallError::from_shared(error),
                &inspect,
                team_address,
                None,
            ),
            error => message_seat_failure(error),
        })?;
    let recovery = lookup_command(&actor.run, &command_id);
    let result = result.map_err(|error| match error {
        MessageCallError::Connection(
            error @ ClientError::MemberBinding(
                azami_client::MemberBindingFailure::ObservationUnavailable,
            ),
        ) => Failure::MemberConnection(error).for_member(&actor),
        error => write_failure(error, &inspect, team_address, Some(&recovery)),
    })?;
    match result {
        WireResult::Recorded(receipt) => {
            write_receipt(&receipt, json, language, &command_id, recovery)
        }
        WireResult::Announcement(receipt) => {
            write_announcement(&receipt, json, language, &command_id, recovery)
        }
        _ => Err(message_failure(MessageCallError::Unknown, recovery)),
    }
}

#[cfg(unix)]
async fn operator_message(
    command: Option<String>,
    body: Option<String>,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    use azami_client::formation_entry::Intent;
    use formation_entry::MessageSender;
    let client = configured_operator_client().map_err(Failure::for_operator)?;
    let deadline = client
        .formation_entry_deadline()
        .map_err(|error| Failure::OperatorConnection(error).for_operator())?;
    let mut sender = MessageSender::Operator(&client);
    let lookup_only = command.is_some();
    let (id, outcome) = if let Some(id) = command {
        let outcome = sender.lookup(&id, deadline).await;
        (id, outcome)
    } else {
        let body = body.ok_or(Failure::InvalidArguments)?.into_bytes();
        let digest: [u8; 32] = Sha256::digest(&body).into();
        let proof = MessageSender::prepare_operator(
            &client,
            Intent::MessageWrite(digest),
            None,
            Some(PrepareTeamMessage {
                destination: Some(Destination::AllCoordinators(true)),
                body_sha256: digest.to_vec(),
                ..Default::default()
            }),
            deadline,
        )
        .await
        .map_err(|error| {
            write_failure(error, "azami team list --operator", false, None).for_operator()
        })?;
        let id = proof.scope.message_command_id.clone();
        let outcome = sender.send(proof, &id, digest, body, deadline).await;
        (id, outcome)
    };
    let recovery = |id: &str| {
        format!(
            "azami message write --operator -c {} </dev/null",
            quote_shell_word(id)
        )
    };
    let next = recovery(&id);
    match outcome.map_err(|error| {
        if lookup_only {
            lookup_failure(error, &next)
        } else {
            write_failure(error, "azami team list --operator", false, Some(&next))
        }
        .for_operator()
    })? {
        WireResult::Announcement(receipt) => {
            let canonical = announcement_lookup_id(&receipt, &id).map_err(Failure::for_operator)?;
            write_announcement(&receipt, json, language, canonical, recovery(canonical))
        }
        WireResult::Pending(pending) => Err(lookup_failure(
            MessageCallError::Pending {
                remaining_ms: pending.remaining_ms,
            },
            &next,
        )
        .for_operator()),
        _ => Err(message_failure(MessageCallError::Unknown, next).for_operator()),
    }
}

#[cfg(unix)]
async fn shared_read(
    action: Action,
    team: Option<&str>,
) -> Result<(MemberArgs, Result<WireResult, MessageCallError>), Failure> {
    let request = TeamMessageRequest {
        action: Some(action),
        ..Default::default()
    };
    use azami_client::formation_entry::execute_formation_entry_response::Result as EntryResult;
    let (actor, response) = formation_entry::read_message(team, &request)
        .await
        .map_err(message_seat_failure)?;
    let result = match response {
        Ok(EntryResult::Message(response)) => response
            .result
            .ok_or(ClientError::ProtocolIncompatible.into()),
        Ok(_) => Err(ClientError::ProtocolIncompatible.into()),
        Err(Failure::MemberConnection(error)) => Err(MessageCallError::from_shared(error)),
        Err(error) => return Err(message_seat_failure(error)),
    };
    Ok((actor, result))
}

#[cfg(unix)]
fn message_seat_failure(error: Failure) -> Failure {
    match error {
        Failure::MemberConnection(ClientError::MemberBinding(
            azami_client::MemberBindingFailure::ObservationUnavailable,
        )) => error,
        Failure::MemberConnection(
            ClientError::MemberBinding(_) | ClientError::MemberCredentialRejected,
        )
        | Failure::MemberSelection(_) => {
            message_failure(MessageCallError::Source, "azami member show")
        }
        other => other,
    }
}

#[cfg(unix)]
fn announcement_lookup_id<'a>(
    receipt: &'a CoordinatorAnnouncementReceipt,
    requested: &'a str,
) -> Result<&'a str, Failure> {
    receipt
        .command_id
        .as_deref()
        .or_else(|| {
            azami_formation::ShortReference::parse(requested)
                .is_none()
                .then_some(requested)
        })
        .ok_or_else(|| message_failure(ClientError::ProtocolIncompatible.into(), WRITE_HELP))
}

#[cfg(any(test, unix))]
fn lookup_command(team: &str, command: &str) -> String {
    format!(
        "azami message write --team={} -c {} </dev/null",
        quote_shell_word(team),
        quote_shell_word(command)
    )
}

#[cfg(any(test, unix))]
fn write_failure(
    error: MessageCallError,
    inspect: &str,
    team_address: bool,
    recovery: Option<&str>,
) -> Failure {
    use MessageCallError as Error;
    let error = match (error, recovery) {
        (Error::Source, Some(_)) => Error::Unknown,
        (error, _) => error,
    };
    let next = match error {
        Error::AudienceLimit
        | Error::AnnouncementResponseTooLarge
        | Error::EmptyAudience
        | Error::AnnouncementExpired
        | Error::DestinationUnavailable
        | Error::DestinationChanged => inspect,
        Error::Source => "azami member show",
        Error::Unknown | Error::Conflict => recovery.unwrap_or(WRITE_HELP),
        Error::OutcomeUnavailable | Error::Rate { .. } | Error::Capacity => "",
        _ => WRITE_HELP,
    };
    Failure::Message(MessageFailure {
        team_address,
        error,
        next: next.into(),
        lookup: false,
    })
}

#[cfg(unix)]
fn lookup_failure(error: MessageCallError, command: &str) -> Failure {
    let next = match error {
        MessageCallError::Pending { .. }
        | MessageCallError::Unknown
        | MessageCallError::Connection(
            ClientError::Unavailable
            | ClientError::DeadlineExceeded
            | ClientError::LedgerReaderUnavailable
            | ClientError::LedgerReaderDeadlineExceeded,
        ) => command,
        MessageCallError::Source | MessageCallError::OutcomeUnavailable => "",
        _ => WRITE_HELP,
    };
    let error = if matches!(error, MessageCallError::Source) {
        MessageCallError::OutcomeUnavailable
    } else {
        error
    };
    Failure::Message(MessageFailure {
        error,
        next: next.into(),
        lookup: true,
        team_address: false,
    })
}

#[cfg(unix)]
fn stdin_is_lookup_safe() -> bool {
    use rustix::fs::{FileType, fstat, stat};
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return true;
    }
    fstat(&stdin)
        .ok()
        .zip(stat("/dev/null").ok())
        .is_some_and(|(actual, null)| {
            FileType::from_raw_mode(actual.st_mode) == FileType::CharacterDevice
                && actual.st_rdev == null.st_rdev
        })
}

#[cfg(not(unix))]
fn stdin_is_lookup_safe() -> bool {
    io::stdin().is_terminal()
}

fn read_body(input: impl io::Read) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    input
        .take((MESSAGE_BODY_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| message_failure(MessageCallError::Unreadable, WRITE_HELP))?;
    if bytes.len() > MESSAGE_BODY_LIMIT {
        return Err(message_failure(MessageCallError::TooLarge, WRITE_HELP));
    }
    let body = String::from_utf8(bytes)
        .map_err(|_| message_failure(MessageCallError::Encoding, WRITE_HELP))?;
    MessageBodyError::validate(&body).map_err(|error| {
        message_failure(
            match error {
                MessageBodyError::Blank => MessageCallError::Blank,
                MessageBodyError::TooLarge => MessageCallError::TooLarge,
            },
            WRITE_HELP,
        )
    })?;
    Ok(body)
}

#[cfg(any(test, unix))]
fn message_metadata_json(receipt: &TeamMessageReceipt) -> Value {
    let mut result = json!({
        "message_id": receipt.message_id,
        "source_team_id": receipt.source_team_id,
        "source_member_id": receipt.source_member_id,
        "recipient_team_id": receipt.recipient_team_id,
        "recipient_member_id": receipt.recipient_member_id,
        "accepted_unix_ms": receipt.accepted_unix_ms,
    });
    if receipt.operator_sender {
        result["source_mode"] = json!("operator");
        result.as_object_mut().unwrap().remove("source_team_id");
        result.as_object_mut().unwrap().remove("source_member_id");
    }
    result
}

#[cfg(any(test, unix))]
fn notice_label(state: &str, reason: Option<&str>, short: bool) -> String {
    let state = match state {
        "pending" => "pending",
        "awaiting_first_turn" => "awaiting-first-turn",
        "binding_changed" => "binding-changed",
        "observation_unavailable" => "observation-unavailable",
        "retrying" => "retrying",
        "skipped_capacity" => "capacity",
        "expired" => "expired",
        "suppressed" => "suppressed",
        "deferred" => "deferred",
        "received" => "received",
        "turn_started" => "turn-started",
        "input_unknown" => "unknown",
        _ => "unavailable",
    };
    let state = match (state, reason) {
        ("retrying", Some("codex_thread_missing")) => "retrying-codex-thread-missing",
        ("expired", Some("codex_thread_missing")) => "expired-codex-thread-missing",
        ("deferred", Some("codex_thread_missing")) => "deferred-codex-thread-missing",
        _ => state,
    };
    if short {
        format!("cli-message-notice-short-{state}")
    } else {
        format!("cli-message-notice-{state}")
    }
}

#[cfg(any(test, unix))]
fn notice_status(state: &str) -> &'static str {
    match state {
        "received" | "turn_started" => "delivered",
        "pending" | "awaiting_first_turn" => "pending",
        "binding_changed" | "observation_unavailable" | "retrying" => "held",
        "skipped_capacity" | "expired" | "suppressed" | "deferred" | "not_registered" => {
            "not_delivered"
        }
        _ => "unknown",
    }
}

#[cfg(any(test, unix))]
fn notice_needs_follow_up(state: &str) -> bool {
    matches!(notice_status(state), "held" | "not_delivered" | "unknown")
}

#[cfg(any(test, unix))]
fn add_notice_json(result: &mut Value, state: &str, reason: Option<&str>) {
    result["notice_state"] = json!(state);
    if let Some(reason) = reason {
        result["notice_reason"] = json!(reason);
    }
    result["notice_status"] = json!(notice_status(state));
}

#[cfg(any(test, unix))]
fn delivery_stage_key(stage: &str) -> Option<&'static str> {
    Some(match stage {
        "waiting" => "cli-message-delivery-waiting",
        "handed_off" => "cli-message-delivery-handed-off",
        "started" => "cli-message-delivery-started",
        "unknown" => "cli-message-delivery-unknown",
        _ => return None,
    })
}

#[cfg(unix)]
fn render_message_notice(
    language: Language,
    stage: Option<&str>,
    state: &str,
    reason: Option<&str>,
    short: bool,
) -> String {
    let Some(label) = stage.and_then(delivery_stage_key) else {
        return render(language, &notice_label(state, reason, short), &[]);
    };
    let stage = render(language, label, &[]);
    let detail = match state {
        "pending" | "received" | "turn_started" => return stage,
        "not_registered" if short => "cli-message-announcement-no-separate-notice".into(),
        _ => notice_label(state, reason, short),
    };
    format!("{stage} ({})", render(language, &detail, &[]))
}

#[cfg(unix)]
fn write_announcement(
    receipt: &CoordinatorAnnouncementReceipt,
    json: bool,
    language: Language,
    command: &str,
    recovery: String,
) -> Result<(), Failure> {
    let mut output = io::stdout().lock();
    render_announcement(&mut output, receipt, json, language, command, &recovery)
        .and_then(|()| output.flush())
        .map_err(|error| Failure::MessageRecordedOutput {
            next: recovery,
            error,
        })
}

#[cfg(any(test, unix))]
fn render_announcement(
    mut output: impl Write,
    receipt: &CoordinatorAnnouncementReceipt,
    json: bool,
    language: Language,
    command: &str,
    recovery: &str,
) -> io::Result<()> {
    let next = receipt
        .recipients
        .iter()
        .any(|recipient| {
            recipient.notice_state != "not_registered"
                && notice_needs_follow_up(&recipient.notice_state)
        })
        .then(|| render(language, "cli-message-announcement-follow-up", &[]));
    if json {
        let recipients: Vec<_> = receipt
            .recipients
            .iter()
            .map(|recipient| {
                let mut result =
                    json!({"team_id": recipient.team_id, "member_id": recipient.member_id});
                add_notice_json(
                    &mut result,
                    &recipient.notice_state,
                    recipient.notice_reason.as_deref(),
                );
                if let Some(stage) = &recipient.delivery_stage {
                    result["delivery_stage"] = json!(stage);
                }
                result
            })
            .collect();
        let mut result = json!({
            "command_id": command, "recorded": recipients.len(), "recipients": recipients,
            "lookup_command": recovery,
        });
        if let Some(next) = next {
            result["notice_next"] = json!(next);
        }
        write_json(&mut output, &json!({"result": result}))?;
    } else {
        let count = receipt.recipients.len().to_string();
        writeln!(
            output,
            "{}",
            render(
                language,
                "cli-message-announcement-recorded",
                &[("count", azami_i18n::MessageValue::Text(&count))]
            )
        )?;
        for recipient in &receipt.recipients {
            let label = if recipient.notice_state == "not_registered"
                && recipient.delivery_stage.is_none()
            {
                render(language, "cli-message-announcement-no-separate-notice", &[])
            } else {
                render_message_notice(
                    language,
                    recipient.delivery_stage.as_deref(),
                    &recipient.notice_state,
                    recipient.notice_reason.as_deref(),
                    true,
                )
            };
            writeln!(
                output,
                "{} / {}: {}",
                recipient.team_id.escape_debug(),
                recipient.member_id.escape_debug(),
                label
            )?;
        }
        if let Some(next) = next {
            writeln!(output, "{next}")?;
            writeln!(
                output,
                "{}",
                render(language, "cli-message-announcement-read", &[])
            )?;
        }
        writeln!(output, "{recovery}")?;
    }
    Ok(())
}

#[cfg(unix)]
fn write_receipt(
    receipt: &TeamMessageReceipt,
    json: bool,
    language: Language,
    command_id: &str,
    recovery: String,
) -> Result<(), Failure> {
    let mut output = io::stdout().lock();
    let next = notice_needs_follow_up(&receipt.notice_state).then(|| {
        let team = quote_shell_word(&receipt.recipient_team_id);
        render(
            language,
            "cli-message-notice-follow-up",
            &[("team", azami_i18n::MessageValue::Text(&team))],
        )
    });
    let result = if json {
        let mut result = message_metadata_json(receipt);
        add_notice_json(
            &mut result,
            &receipt.notice_state,
            receipt.notice_reason.as_deref(),
        );
        if let Some(stage) = &receipt.delivery_stage {
            result["delivery_stage"] = json!(stage);
        }
        if let Some(next) = next {
            result["notice_next"] = json!(next);
        }
        result["command_id"] = json!(command_id);
        result["lookup_command"] = json!(recovery);
        write_json(&mut output, &json!({"result": result}))
    } else {
        (|| {
            writeln!(
                output,
                "{} {} → {} / {}\n{}: {}",
                render(language, "cli-message-recorded", &[]),
                receipt.message_id.escape_debug(),
                receipt.recipient_team_id.escape_debug(),
                receipt.recipient_member_id.escape_debug(),
                render(language, "cli-message-notice", &[]),
                render_message_notice(
                    language,
                    receipt.delivery_stage.as_deref(),
                    &receipt.notice_state,
                    receipt.notice_reason.as_deref(),
                    false
                ),
            )?;
            if let Some(next) = next {
                writeln!(output, "{next}")?;
            }
            writeln!(
                output,
                "{}",
                render(language, "cli-message-recipient-can-read", &[])
            )?;
            writeln!(output, "{recovery}")
        })()
    };
    result
        .and_then(|()| output.flush())
        .map_err(|error| Failure::MessageRecordedOutput {
            next: recovery,
            error,
        })
}

#[cfg(any(test, unix))]
fn write_page(
    mut output: impl Write,
    page: &TeamMessagePage,
    command: &str,
    page_size: Option<u32>,
    exact: bool,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    if json {
        let messages = page
            .messages
            .iter()
            .map(|item| {
                let mut result = item
                    .receipt
                    .as_option()
                    .map(message_metadata_json)
                    .unwrap_or_else(|| json!({}));
                result["body"] = json!(item.body);
                result
            })
            .collect::<Vec<_>>();
        return write_json(&mut output, &json!({"result": {
            "messages": messages, "next_page_token": (!page.next_page_token.is_empty()).then_some(&page.next_page_token),
        }})).map_err(Failure::OutputFailed);
    }
    if page.messages.is_empty() {
        writeln!(output, "{}", render(language, "cli-message-none", &[]))
            .map_err(Failure::OutputFailed)?;
    }
    for item in &page.messages {
        let receipt = item
            .receipt
            .as_option()
            .ok_or_else(|| message_failure(ClientError::ProtocolIncompatible.into(), READ_HELP))?;
        if !exact {
            let sender = if receipt.operator_sender {
                render(language, "cli-message-operator", &[])
            } else {
                format!(
                    "{} / {}",
                    receipt.source_team_id.escape_debug(),
                    receipt.source_member_id.escape_debug()
                )
            };
            writeln!(output, "{}  {sender}", receipt.message_id.escape_debug())
                .map_err(Failure::OutputFailed)?;
        }
        let body = item
            .body
            .as_deref()
            .map(escape_body)
            .unwrap_or_else(|| render(language, "cli-message-expired", &[]));
        writeln!(output, "{body}").map_err(Failure::OutputFailed)?;
    }
    if !page.next_page_token.is_empty() {
        let page_size = page_size.map_or_else(String::new, |size| format!(" --page-size={size}"));
        writeln!(
            output,
            "{} {command}{page_size} --page-token={}",
            render(language, "cli-message-continue", &[]),
            quote_shell_word(&page.next_page_token)
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sent_output_renders_one_line_per_recipient_and_reports_the_remaining_count() {
        let mut page = SentTeamMessagePage {
            messages: vec![azami_client::team_messages::SentTeamMessage {
                receipt: TeamMessageReceipt {
                    message_id: "message:sent".into(),
                    recipient_team_id: "run:destination".into(),
                    recipient_member_id: "coordinator".into(),
                    delivery_stage: Some("unknown".into()),
                    notice_reason: Some("The recipient's window changed before input.".into()),
                    ..Default::default()
                }
                .into(),
                preview: Some("First line\nSecond line".into()),
                delivery_unix_ms: 2_000,
                ..Default::default()
            }],
            remaining: 3,
            ..Default::default()
        };
        for (language, stage, reason, remaining) in [
            (
                Language::English,
                "Unknown",
                "Azami could not verify the recipient's window.",
                "3 more undelivered recipients.",
            ),
            (
                Language::Japanese,
                "分からない",
                "宛先の窓を確認できませんでした。",
                "このほかに未達の宛先が 3 件あります。",
            ),
        ] {
            let mut output = Vec::new();
            write_sent(&mut output, &page, false, language).unwrap();
            let output = String::from_utf8(output).unwrap();
            let lines: Vec<_> = output.lines().collect();
            assert_eq!(lines.len(), 2, "{output}");
            for value in [
                "1970-01-01T00:00:02Z",
                "run:destination",
                "coordinator",
                stage,
                reason,
                "First line",
            ] {
                assert!(lines[0].contains(value), "{output}");
            }
            assert!(!lines[0].contains("Second line"), "{output}");
            assert!(lines[1].contains(remaining), "{output}");
        }
        let mut output = Vec::new();
        write_sent(&mut output, &page, true, Language::Japanese).unwrap();
        let result: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(result["remaining"], 3);
        assert_eq!(result["messages"][0]["delivery_unix_ms"], 2_000);
        assert_eq!(result["messages"][0]["delivery_stage"], "unknown");
        assert_eq!(
            result["messages"][0]["reason"],
            "The recipient's window changed before input."
        );
        page.messages[0]
            .receipt
            .as_option_mut()
            .unwrap()
            .notice_reason = Some("unconfirmed".into());
        let mut output = Vec::new();
        write_sent(&mut output, &page, false, Language::Japanese).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("一覧では未確認"));
        assert!(output.contains("送り直さず"));
    }

    #[test]
    fn delivery_notice_names_the_seats_and_limits_the_excerpt() {
        let notice = DirectDeliveryNotice {
            language: Some("ja-JP".into()),
            recipient_team: "recipient-team".into(),
            recipient_member: "読".repeat(100),
            sender_team: "sender-team".into(),
            sender_member: "writer".into(),
            written_ms: 2_000,
            report: false,
            excerpt: format!("{}\nHidden second line", "文".repeat(100)),
            reason: "The previous delivery route timed out before confirming input.".into(),
            input_unknown: false,
            delivered: false,
        };
        for (tag, kind, reason, action) in [
            (
                "en",
                "Message",
                "previous route timed out",
                "Ask the recipient",
            ),
            ("ja-JP", "便り", "時間切れ", "送り直さず"),
        ] {
            let text = delivery_notice(tag, &notice).unwrap();
            assert_eq!(text.lines().count(), 3, "{text}");
            for value in [
                kind,
                reason,
                action,
                "sender-team / writer",
                "recipient-team / ",
                "1970-01-01T00:00:02Z",
                "読読…",
                "文文…",
            ] {
                assert!(text.contains(value), "{text}");
            }
            assert!(!text.contains("Hidden second line"), "{text}");
            assert!(!text.contains(&"読".repeat(32)), "{text}");
            assert!(!text.contains(&"文".repeat(80)), "{text}");
        }
    }

    #[test]
    fn report_notices_distinguish_wait_check_and_conditional_resend() {
        let mut notice = DirectDeliveryNotice {
            language: None,
            recipient_team: "team".into(),
            recipient_member: "lead".into(),
            sender_team: "team".into(),
            sender_member: "writer".into(),
            written_ms: 3_000,
            report: true,
            excerpt: "Report body".into(),
            reason:
                "Codex is still working in the recipient's thread. The Worker will check again."
                    .into(),
            input_unknown: true,
            delivered: false,
        };
        let waiting = delivery_notice("en", &notice).unwrap();
        assert!(
            waiting.contains("· Report ·") && waiting.contains("No action now"),
            "{waiting}"
        );
        notice.reason =
            "Could not confirm delivery. The body may already be in the recipient's window.".into();
        let unknown = delivery_notice("ja", &notice).unwrap();
        assert!(
            unknown.contains("報告") && unknown.contains("送り直さず"),
            "{unknown}"
        );
        notice.delivered = true;
        assert!(delivery_notice("ja", &notice).unwrap().contains("その後"));
        notice.delivered = false;
        notice.report = false;
        notice.input_unknown = false;
        notice.reason = "The previous delivery route could not accept the Message size.".into();
        let shorter = delivery_notice("en", &notice).unwrap();
        assert!(
            shorter.contains("Send a shorter Message only after"),
            "{shorter}"
        );
        assert!(shorter.contains("no longer pending"), "{shorter}");
    }

    #[test]
    fn lost_window_notice_uses_the_team_language_and_recovery_command() {
        let team = azami_formation::RunId("run:fixture".into());
        let member = azami_formation::MemberId("reader".into());
        let task = azami_formation::TaskId("task:review".into());
        for (tag, expected) in [
            (None, "The seated window for reader could not be found"),
            (Some("ja-JP"), "reader の席の窓が見つかりません"),
        ] {
            let body = window_task_notice(tag, &team, &member, &[&task]).unwrap();
            assert_eq!(body.lines().count(), 1);
            assert!(body.contains(expected));
            assert!(body.contains("task:review"));
            assert!(body.ends_with("azami member rebind --team 'run:fixture' 'reader'"));
        }
    }

    #[test]
    fn lost_window_notice_lists_only_the_first_five_tasks() {
        let team = azami_formation::RunId("run:fixture".into());
        let member = azami_formation::MemberId("reader".into());
        let tasks = (1000..1600)
            .map(|number| azami_formation::TaskId(format!("task:fixture-with-long-id-{number}")))
            .collect::<Vec<_>>();
        let tasks = tasks.iter().collect::<Vec<_>>();
        for (tag, total, remaining) in [
            ("en", "Remaining Tasks (600)", "and 595 more"),
            ("ja", "残っている Task 600 件", "ほか 595 件"),
        ] {
            let body = window_task_notice(Some(tag), &team, &member, &tasks).unwrap();
            assert!(body.contains(total));
            assert!(body.contains(remaining));
            for task in &tasks[..5] {
                assert!(body.contains(&task.0));
            }
            assert!(!body.contains(&tasks[5].0));
            assert!(body.len() < MESSAGE_BODY_LIMIT);
        }
    }

    #[cfg(unix)]
    #[test]
    fn short_message_recovery_never_uses_an_inferred_team() {
        let absent = message_full_id_required(None);
        assert_eq!(absent.report().next_commands, ["azami member show"]);
        let explicit = message_full_id_required(Some("run:original"));
        assert_eq!(
            explicit.report().next_commands,
            ["azami message read --team='run:original' --history --json"]
        );
        for (language, original) in [
            (Language::English, "original Team"),
            (Language::Japanese, "元の Team"),
        ] {
            assert!(
                explicit
                    .terminal_report(language)
                    .message
                    .contains(original)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn legacy_announcement_lookup_keeps_full_command_id_and_recovery() {
        let receipt = CoordinatorAnnouncementReceipt::default();
        let requested = "message-write-fixture";
        let canonical = announcement_lookup_id(&receipt, requested).unwrap();
        assert_eq!(canonical, requested);
        assert_eq!(
            lookup_command("run:fixture", canonical),
            "azami message write --team='run:fixture' -c 'message-write-fixture' </dev/null"
        );
    }

    #[test]
    fn invalid_text_is_rejected_without_echoing_it() {
        let private = [b"private fixture".as_slice(), &[0xff]].concat();
        let failure = read_body(private.as_slice()).unwrap_err();
        let diagnostic = failure.report();
        assert_eq!(diagnostic.code, "invalid_arguments");
        assert_eq!(diagnostic.exit_code, 2);
        assert_eq!(diagnostic.next_commands, [WRITE_HELP]);
        assert!(!diagnostic.message.contains("private fixture"));
        assert!(read_body(&vec![b'x'; MESSAGE_BODY_LIMIT + 1][..]).is_err());
        assert_eq!(read_body(" 日本語\n".as_bytes()).unwrap(), " 日本語\n");
    }

    #[test]
    fn message_page_continuation_keeps_explicit_size() {
        let page = TeamMessagePage {
            next_page_token: "fixture-token".into(),
            ..Default::default()
        };
        let mut output = Vec::new();
        write_page(
            &mut output,
            &page,
            "azami message read --team='run:fixture'",
            Some(1),
            false,
            false,
            Language::English,
        )
        .unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(
            output.contains(
                "azami message read --team='run:fixture' --page-size=1 --page-token='fixture-token'"
            ),
            "{output}"
        );
    }

    #[test]
    fn announcement_json_distinguishes_skipped_capacity_from_not_registered() {
        let expected = [
            ("run:capacity-fixture", "lead-a", "skipped_capacity"),
            ("run:shared-seat-fixture", "lead-b", "not_registered"),
        ];
        let receipt = CoordinatorAnnouncementReceipt {
            recipients: expected
                .into_iter()
                .map(|(team, member, state)| {
                    azami_protocol::azami::v1::CoordinatorAnnouncementRecipient {
                        team_id: team.into(),
                        member_id: member.into(),
                        notice_state: state.into(),
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        };
        let command = "message-write-fixture";
        let lookup = lookup_command("run:fixture", command);
        let mut output = Vec::new();
        render_announcement(
            &mut output,
            &receipt,
            true,
            Language::English,
            command,
            &lookup,
        )
        .unwrap();

        let value: Value = serde_json::from_slice(&output).unwrap();
        let recipients = value["result"]["recipients"].as_array().unwrap();
        assert_eq!(recipients.len(), expected.len());
        for (team, member, state) in expected {
            let recipient = recipients
                .iter()
                .find(|row| row["team_id"] == team && row["member_id"] == member)
                .unwrap();
            assert_eq!(recipient["notice_state"], state, "{recipient}");
        }
    }

    #[test]
    fn announcement_text_uses_short_states_and_one_read_hint() {
        let command = "message-write-fixture";
        let lookup = lookup_command("run:fixture", command);
        for (language, received, deferred, no_notice) in [
            (
                Language::English,
                "Handed off",
                "Could not notify",
                "Message recorded. No separate notice. Read it in this Team.",
            ),
            (
                Language::Japanese,
                "引き渡し済み",
                "通知不可",
                "Message 記録済み。個別通知なし（この Team で読めます）。",
            ),
        ] {
            for states in [
                ["received", "pending", "turn_started"],
                ["received", "deferred", "expired"],
                ["received", "not_registered", "turn_started"],
            ] {
                let mut receipt = CoordinatorAnnouncementReceipt::default();
                receipt
                    .recipients
                    .resize_with(states.len(), Default::default);
                for (index, (recipient, state)) in
                    receipt.recipients.iter_mut().zip(states).enumerate()
                {
                    recipient.team_id = format!("run:fixture-{index}");
                    recipient.member_id = "lead".into();
                    recipient.notice_state = state.into();
                }
                let mut output = Vec::new();
                render_announcement(&mut output, &receipt, false, language, command, &lookup)
                    .unwrap();
                let output = String::from_utf8(output).unwrap();
                assert!(
                    output
                        .lines()
                        .any(|line| line == format!("run:fixture-0 / lead: {received}"))
                );
                assert_eq!(
                    output.matches("azami message read").count(),
                    usize::from(states[1] == "deferred")
                );
                if states[1] == "deferred" {
                    assert!(
                        output
                            .lines()
                            .any(|line| line == format!("run:fixture-1 / lead: {deferred}"))
                    );
                }
                if states[1] == "not_registered" {
                    assert!(
                        output
                            .lines()
                            .any(|line| line == format!("run:fixture-1 / lead: {no_notice}"))
                    );
                }
                assert_eq!(output.lines().last(), Some(lookup.as_str()));
            }
        }
    }

    #[test]
    fn announcement_text_shows_an_unknown_stage_with_no_separate_notice() {
        let receipt = CoordinatorAnnouncementReceipt {
            recipients: vec![
                azami_protocol::azami::v1::CoordinatorAnnouncementRecipient {
                    team_id: "run:fixture".into(),
                    member_id: "lead".into(),
                    notice_state: "not_registered".into(),
                    delivery_stage: Some("unknown".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut output = Vec::new();
        render_announcement(
            &mut output,
            &receipt,
            false,
            Language::English,
            "command",
            "lookup",
        )
        .unwrap();
        assert!(std::str::from_utf8(&output).unwrap().lines().any(|line|
            line == "run:fixture / lead: Unknown (Message recorded. No separate notice. Read it in this Team.)"
        ));
    }

    #[test]
    fn losing_the_source_at_submit_keeps_the_original_lookup() {
        let lookup = lookup_command("run:fixture", "message-write-original");
        let before = write_failure(MessageCallError::Source, "azami team list", true, None);
        let before = before.report();
        assert_eq!(before.code, "message_source_seat_required");
        assert_eq!(before.next_commands, ["azami member show"]);

        let after = write_failure(
            MessageCallError::Source,
            "azami team list",
            true,
            Some(&lookup),
        );
        let after = after.report();
        assert_eq!(after.code, "client_outcome_unknown");
        assert_eq!(after.exit_code, 9);
        assert!(!after.retry_safe);
        assert_eq!(
            after.next_commands,
            ["azami message write --team='run:fixture' -c 'message-write-original' </dev/null"]
        );
    }
}
