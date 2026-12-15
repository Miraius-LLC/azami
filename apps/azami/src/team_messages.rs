//! Local stdin, seat selection and presentation for Message commands.

use azami_cli::team_messages::{MESSAGE_BODY_LIMIT, MessageBodyError};
use azami_cli::team_messages::{
    MessageCommand, MessageFailure, escape_body, message_failure, render,
};
use azami_client::team_messages::{
    LookupTeamMessage, MessageCallError, PrepareTeamMessage, ReadTeamMessage, SubmitTeamMessage,
    TeamMessageRequest, prepare_team_message::Destination, team_message_request::Action,
    team_message_response::Result as WireResult,
};
use azami_client::team_messages::{TeamMessagePage, TeamMessageReceipt};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::io::{IsTerminal as _, Read as _};

use super::*;

const WRITE_HELP: &str = "azami message write --help";
const READ_HELP: &str = "azami message read --help";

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
        MessageCommand::Read(_) => None,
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
                        write_receipt(&receipt, json, language, &command_id, recovery)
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
            MessageCommand::Read(args) => {
                let action = Action::Read(Box::new(ReadTeamMessage {
                    message_id: args.message.unwrap_or_default(),
                    page_token: args.page_token.unwrap_or_default(),
                    page_size: args.page_size.unwrap_or_default(),
                    ..Default::default()
                }));
                let (actor, result) = shared_read(action, args.team.as_deref()).await?;
                let read_command =
                    format!("azami message read --team={}", quote_shell_word(&actor.run));
                let result = result.map_err(|error| {
                    let next = match error {
                        MessageCallError::Source => "azami member show",
                        MessageCallError::NotFound | MessageCallError::Page => &read_command,
                        MessageCallError::BodyMissing => "",
                        _ => READ_HELP,
                    };
                    message_failure(error, next)
                })?;
                let WireResult::Page(page) = result else {
                    return Err(message_failure(
                        ClientError::ProtocolIncompatible.into(),
                        READ_HELP,
                    ));
                };
                return write_page(
                    io::stdout().lock(),
                    &page,
                    &read_command,
                    args.page_size,
                    json,
                    language,
                );
            }
        };
        send_legacy(
            args,
            body.expect("fresh write has validated input"),
            json,
            language,
        )
        .await
    }
}

#[cfg(unix)]
async fn send_legacy(
    args: azami_cli::team_messages::MessageWriteArgs,
    body: String,
    json: bool,
    language: Language,
) -> Result<(), Failure> {
    let team = args.team.as_deref();
    let mut binding = None;
    let mut available = configured_member_seats_with_binding(&mut binding)
        .await
        .map_err(message_seat_failure)?;
    select_team_seats(&mut available, team)?;
    let run = available.first().filter(|_| team.is_some());
    let actor = azami_cli::member_selection::resolve(
        &MemberArgs {
            run: run.map_or_else(String::new, |seat| seat.run_id.clone()),
            as_member: String::new(),
        },
        &available,
    )
    .map_err(|_| message_failure(MessageCallError::Source, "azami member show"))?;
    let configuration = MemberConfiguration::capture().map_err(message_seat_failure)?;
    let settings = configuration.resolve()?;
    let selected = binding
        .as_ref()
        .ok_or_else(|| message_failure(MessageCallError::Source, "azami member show"))?;
    let worker = enrolled_worker_client(
        &selected.origin,
        settings.non_replayable_unary_deadline_ms().get(),
    )?;
    let deadline = member_phase_deadline(&settings)?;
    let mut member = configured_member_client(&actor, &mut binding)
        .await
        .map_err(message_seat_failure)?;
    let mut call = async |action: Action, mut renew: bool| {
        azami_client::retry_unavailable(deadline, async |_| {
            if renew {
                member = match configured_member_client(&actor, &mut binding).await {
                    Ok(member) => member,
                    Err(Failure::MemberConnection(error)) => return Err(error),
                    Err(Failure::MemberPreparationTimedOut) => {
                        return Err(ClientError::DeadlineExceeded);
                    }
                    Err(_) => return Ok(Err(MessageCallError::Source)),
                };
            }
            let result = worker
                .team_message(
                    &member,
                    TeamMessageRequest {
                        action: Some(action.clone()),
                        ..Default::default()
                    },
                )
                .await;
            match result {
                Err(MessageCallError::Connection(error)) => {
                    renew = true;
                    Err(error)
                }
                result => Ok(result),
            }
        })
        .await
        .map_err(MessageCallError::Connection)?
    };
    let lookup = |command_id: &str| {
        Action::Lookup(Box::new(LookupTeamMessage {
            command_id: command_id.to_owned(),
            ..Default::default()
        }))
    };
    let (destination, inspect) = match args.destination.as_deref() {
        Some("coordinator") => (
            Destination::OwnCoordinator(true),
            "azami member show".to_owned(),
        ),
        Some("member") => (
            Destination::OwnMemberId(args.member.expect("checked recipient")),
            format!("azami member list --team={}", quote_shell_word(&actor.run)),
        ),
        Some(target) => {
            let destination = if team_selector_is_name(target) {
                Destination::CoordinatorTeamName(target.into())
            } else {
                Destination::CoordinatorTeamId(target.into())
            };
            (
                destination,
                format!(
                    "azami message write coordinator --team={}",
                    quote_shell_word(&actor.run)
                ),
            )
        }
        None => {
            return Err(message_failure(MessageCallError::InvalidInput, WRITE_HELP));
        }
    };
    let team_address = matches!(
        destination,
        Destination::CoordinatorTeamId(_) | Destination::CoordinatorTeamName(_)
    );
    let prepared = call(
        Action::Prepare(Box::new(PrepareTeamMessage {
            destination: Some(destination),
            body_sha256: Sha256::digest(body.as_bytes()).to_vec(),
            ..Default::default()
        })),
        false,
    )
    .await
    .map_err(|error| write_failure(error, &inspect, team_address, None))?;
    let WireResult::Prepared(prepared) = prepared else {
        return Err(message_failure(
            ClientError::ProtocolIncompatible.into(),
            WRITE_HELP,
        ));
    };
    // Verify the returned authority before dispatch and pin recovery to these IDs.
    if prepared.source_team_id != actor.run
        || prepared.command_id.trim().is_empty()
        || prepared.command_id.chars().any(char::is_control)
    {
        return Err(message_failure(
            ClientError::ProtocolIncompatible.into(),
            WRITE_HELP,
        ));
    }
    let command_id = prepared.command_id;
    let recovery = lookup_command(&actor.run, &command_id);
    let submission = Action::Submit(Box::new(SubmitTeamMessage {
        command_id: command_id.clone(),
        body: body.into_bytes(),
        ..Default::default()
    }));
    let result = match call(submission.clone(), false).await {
        Err(MessageCallError::Unknown | MessageCallError::Source) => {
            match call(lookup(&command_id), true).await {
                Ok(result @ WireResult::Recorded(_)) => Ok(result),
                Ok(WireResult::Pending(_)) => match call(submission, false).await {
                    Err(MessageCallError::Connection(_)) => Err(MessageCallError::Unknown),
                    result => result,
                },
                _ => Err(MessageCallError::Unknown),
            }
        }
        result => result,
    }
    .map_err(|error| write_failure(error, &inspect, team_address, Some(&recovery)))?;
    let WireResult::Recorded(receipt) = result else {
        return Err(message_failure(MessageCallError::Unknown, recovery));
    };
    write_receipt(&receipt, json, language, &command_id, recovery)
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
        Err(Failure::MemberConnection(error)) => Err(MessageCallError::from_shared_read(error)),
        Err(error) => return Err(message_seat_failure(error)),
    };
    Ok((actor, result))
}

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

fn lookup_command(team: &str, command: &str) -> String {
    format!(
        "azami message write --team={} --command-id={} </dev/null",
        quote_shell_word(team),
        quote_shell_word(command)
    )
}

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
        Error::DestinationUnavailable | Error::DestinationChanged => inspect,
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

fn lookup_failure(error: MessageCallError, command: &str) -> Failure {
    let next = match error {
        MessageCallError::Pending { .. }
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

fn message_metadata_json(receipt: &TeamMessageReceipt) -> Value {
    json!({
        "message_id": receipt.message_id,
        "source_team_id": receipt.source_team_id,
        "source_member_id": receipt.source_member_id,
        "recipient_team_id": receipt.recipient_team_id,
        "recipient_member_id": receipt.recipient_member_id,
        "accepted_unix_ms": receipt.accepted_unix_ms,
    })
}

fn write_receipt(
    receipt: &TeamMessageReceipt,
    json: bool,
    language: Language,
    command_id: &str,
    recovery: String,
) -> Result<(), Failure> {
    let mut output = io::stdout().lock();
    let result = if json {
        let mut result = message_metadata_json(receipt);
        result["notice_state"] = json!(receipt.notice_state);
        result["command_id"] = json!(command_id);
        write_json(&mut output, &json!({"result": result}))
    } else {
        writeln!(
            output,
            "{} {} → {} / {}\n{}: {}\n{}\n{}",
            render(language, "cli-message-recorded", &[]),
            receipt.message_id.escape_debug(),
            receipt.recipient_team_id.escape_debug(),
            receipt.recipient_member_id.escape_debug(),
            render(language, "cli-message-notice", &[]),
            render(
                language,
                match receipt.notice_state.as_str() {
                    "pending" => "cli-message-notice-pending",
                    "skipped_capacity" => "cli-message-notice-capacity",
                    "expired" => "cli-message-notice-expired",
                    "suppressed" => "cli-message-notice-suppressed",
                    "deferred" => "cli-message-notice-deferred",
                    "received" => "cli-message-notice-received",
                    "turn_started" => "cli-message-notice-turn-started",
                    "input_unknown" => "cli-message-notice-unknown",
                    _ => "cli-message-notice-unavailable",
                },
                &[]
            ),
            render(language, "cli-message-recipient-can-read", &[]),
            recovery,
        )
    };
    result
        .and_then(|()| output.flush())
        .map_err(|error| Failure::MessageRecordedOutput {
            next: recovery,
            error,
        })
}

fn write_page(
    mut output: impl Write,
    page: &TeamMessagePage,
    command: &str,
    page_size: Option<u32>,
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
        writeln!(
            output,
            "{}  {} / {} → {} / {}",
            receipt.message_id.escape_debug(),
            receipt.source_team_id.escape_debug(),
            receipt.source_member_id.escape_debug(),
            receipt.recipient_team_id.escape_debug(),
            receipt.recipient_member_id.escape_debug(),
        )
        .map_err(Failure::OutputFailed)?;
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
            [
                "azami message write --team='run:fixture' --command-id='message-write-original' </dev/null"
            ]
        );
    }
}
