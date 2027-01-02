use std::io::{self, Write};

use azami_cli::team_messages::{escape_body, message_failure, render};
use azami_cli::{Failure, Language, MemberArgs, quote_command_word, write_json};
use azami_client::ClientError;
#[cfg(any(test, unix, windows))]
use azami_client::team_messages::{SentTeamMessagePage, TeamMessagePage, TeamMessageReceipt};
use azami_storage::messages::DeliveryIssue;
use serde_json::{Value, json};

use super::{READ_HELP, format_lookup_command, message_history_command};
use crate::formation_copy::{bounded_line, delivery_action, delivery_reason};

#[cfg(any(test, unix, windows))]
fn team_display_id(id: &str) -> std::borrow::Cow<'_, str> {
    azami_formation::ShortReference::from_team_id(id)
        .map_or_else(|| id.into(), |reference| reference.to_string().into())
}

#[cfg(any(test, unix, windows))]
fn member_display_id(id: &str) -> std::borrow::Cow<'_, str> {
    azami_formation::ShortReference::from_member_id(id)
        .map_or_else(|| id.into(), |reference| reference.to_string().into())
}

#[cfg(any(test, unix, windows))]
fn message_display_id(id: &str) -> std::borrow::Cow<'_, str> {
    azami_formation::ShortReference::from_message_id(id)
        .map_or_else(|| id.into(), |reference| reference.to_string().into())
}

#[cfg(any(test, unix, windows))]
pub(super) fn write_sent(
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
                delivery_stage_key(stage, receipt.notice_reason.as_deref())
                    .unwrap_or("cli-message-delivery-unknown"),
                &[],
            );
            write!(
                output,
                "{}  {} / {}  {}",
                time,
                sent_line(&team_display_id(&receipt.recipient_team_id)),
                sent_line(&member_display_id(&receipt.recipient_member_id)),
                label
            )?;
            if delivery_time != time {
                write!(output, "  {delivery_time}")?;
            }
            let reason = receipt.notice_reason.as_deref();
            let agent_unavailable = stage == "waiting"
                && reason == Some(azami_formation::message::DIRECT_AGENT_UNAVAILABLE);
            let issue = reason.and_then(DeliveryIssue::from_legacy_reason);
            if let Some(reason) = reason.filter(|reason| {
                !matches!(
                    (stage, *reason),
                    (_, "worker_offline") | ("awaiting_confirmation", "codex_queued")
                )
            }) {
                let localized = match reason {
                    _ if agent_unavailable => {
                        render(language, "cli-message-delivery-agent-unavailable", &[])
                    }
                    "codex_queued" if stage == "waiting" => {
                        render(language, "cli-message-delivery-codex-awaiting-pickup", &[])
                    }
                    "codex_queued" => {
                        render(language, "cli-message-delivery-codex-queued-reason", &[])
                    }
                    "expired" => render(language, "cli-message-notice-short-expired", &[]),
                    "awaiting_first_turn" => render(
                        language,
                        "cli-message-notice-short-awaiting-first-turn",
                        &[],
                    ),
                    "observation_unavailable" => {
                        render(language, "cli-message-notice-observation-unavailable", &[])
                    }
                    "receiver_at_capacity" => {
                        render(language, "cli-message-delivery-receiver-full", &[])
                    }
                    "legacy_pending" => render(language, "cli-message-notice-short-pending", &[]),
                    "unconfirmed" => render(language, "cli-message-sent-unconfirmed", &[]),
                    "skipped_capacity" | "suppressed" => {
                        render(language, &notice_label(reason, None, true), &[])
                    }
                    _ => issue
                        .map(|issue| render(language, delivery_reason(issue), &[]))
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
            if reason.is_some_and(|reason| {
                !matches!(
                    reason,
                    "codex_queued" | "worker_offline" | "receiver_at_capacity"
                )
            }) && matches!(stage, "waiting" | "unknown")
            {
                let key = if agent_unavailable {
                    "cli-message-delivery-action-agent-unavailable"
                } else {
                    delivery_action(issue, stage == "unknown")
                };
                let action = render(language, key, &[]);
                write!(output, "  {}", sent_line(&action))?;
            }
            write!(
                output,
                "  {}",
                sent_line(&message_display_id(&receipt.message_id))
            )?;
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

#[cfg(any(test, unix, windows))]
fn sent_line(text: &str) -> String {
    escape_body(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(any(test, unix, windows))]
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

#[cfg(any(test, unix, windows))]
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

#[cfg(any(test, unix, windows))]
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

#[cfg(any(test, unix, windows))]
fn notice_needs_follow_up(state: &str) -> bool {
    matches!(notice_status(state), "held" | "not_delivered" | "unknown")
}

#[cfg(any(test, unix, windows))]
fn add_notice_json(result: &mut Value, state: &str, reason: Option<&str>) {
    result["notice_state"] = json!(state);
    if let Some(reason) = reason {
        result["notice_reason"] = json!(reason);
    }
    result["notice_status"] = json!(notice_status(state));
}

#[cfg(any(test, unix, windows))]
fn delivery_stage_key(stage: &str, reason: Option<&str>) -> Option<&'static str> {
    if stage == "awaiting_confirmation" && reason == Some("codex_queued") {
        return Some(delivery_reason(DeliveryIssue::CodexAwaitingPickup));
    }
    if matches!(stage, "waiting" | "handed_off") && reason == Some("codex_queued") {
        return Some("cli-message-delivery-codex-queued");
    }
    Some(match stage {
        "waiting" if reason == Some("worker_offline") => "cli-message-delivery-worker-offline",
        "waiting" => "cli-message-delivery-waiting",
        "awaiting_confirmation" => "cli-message-delivery-awaiting-confirmation",
        "handed_off" => "cli-message-delivery-handed-off",
        "started" => "cli-message-delivery-started",
        "unknown" => "cli-message-delivery-unknown",
        "not_delivered" => "cli-message-delivery-not-delivered",
        _ => return None,
    })
}

#[cfg(any(test, unix, windows))]
pub(super) fn render_message_notice(
    language: Language,
    stage: Option<&str>,
    state: &str,
    reason: Option<&str>,
    short: bool,
) -> String {
    if stage == Some("waiting") && reason == Some(azami_storage::messages::DIRECT_WINDOW_MISSING) {
        return render(language, "formation-delivery-reason-window-missing", &[]);
    }
    let Some(label) = stage.and_then(|stage| delivery_stage_key(stage, reason)) else {
        return render(language, &notice_label(state, reason, short), &[]);
    };
    let stage = render(language, label, &[]);
    if matches!(
        label,
        "cli-message-delivery-awaiting-confirmation"
            | "formation-delivery-reason-codex-awaiting-pickup"
            | "cli-message-delivery-worker-offline"
            | "cli-message-delivery-not-delivered"
    ) {
        return stage;
    }
    if label == "cli-message-delivery-codex-queued" {
        let reason = render(language, "cli-message-delivery-codex-queued-reason", &[]);
        return format!("{stage} ({reason})");
    }
    let detail = match state {
        "pending" | "received" | "turn_started" => return stage,
        _ => notice_label(state, reason, short),
    };
    format!("{stage} ({})", render(language, &detail, &[]))
}

#[cfg(any(test, unix, windows))]
fn recorded_lookup_command(
    receipt: &TeamMessageReceipt,
    requested_team: Option<&str>,
) -> Option<String> {
    let reference = azami_formation::ShortReference::from_message_id(&receipt.message_id)?;
    let team: Option<std::borrow::Cow<'_, str>> = requested_team.map(|requested| {
        azami_formation::ShortReference::from_team_id(&receipt.source_team_id)
            .map(|short| short.to_string().into())
            .unwrap_or_else(|| {
                if azami_cli::TeamName::parse_selector(requested).is_ok() {
                    requested.into()
                } else {
                    receipt.source_team_id.as_str().into()
                }
            })
    });
    Some(format_lookup_command(
        team.as_deref(),
        &reference.to_string(),
    ))
}

#[cfg(any(unix, windows))]
pub(super) fn write_receipt(
    receipt: &TeamMessageReceipt,
    json: bool,
    language: Language,
    command_id: &str,
    recovery: String,
    requested_team: Option<&str>,
) -> Result<(), Failure> {
    let mut output = io::stdout().lock();
    let short = (!json)
        .then(|| recorded_lookup_command(receipt, requested_team))
        .flatten();
    let displayed = short.as_deref().unwrap_or(&recovery);
    render_receipt(&mut output, receipt, json, language, command_id, displayed)
        .and_then(|()| output.flush())
        .map_err(|error| Failure::MessageRecordedOutput {
            next: recovery,
            error,
        })
}

#[cfg(any(test, unix, windows))]
fn render_receipt(
    mut output: impl Write,
    receipt: &TeamMessageReceipt,
    json: bool,
    language: Language,
    command_id: &str,
    recovery: &str,
) -> io::Result<()> {
    let next = (receipt.notice_reason.as_deref() != Some("worker_offline")
        && notice_needs_follow_up(&receipt.notice_state))
    .then(|| {
        let team = quote_command_word(&receipt.recipient_team_id);
        render(
            language,
            "cli-message-notice-follow-up",
            &[("team", azami_i18n::MessageValue::Text(&team))],
        )
    });
    if json {
        let mut result = message_metadata_json(receipt);
        // Current observations add human guidance without changing the write JSON.
        let reason = receipt
            .notice_reason
            .as_deref()
            .filter(|reason| *reason != azami_storage::messages::DIRECT_WINDOW_MISSING);
        add_notice_json(&mut result, &receipt.notice_state, reason);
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
                message_display_id(&receipt.message_id).escape_debug(),
                team_display_id(&receipt.recipient_team_id).escape_debug(),
                member_display_id(&receipt.recipient_member_id).escape_debug(),
                render(language, "cli-message-notice", &[]),
                if receipt.delivery_stage.as_deref() == Some("waiting")
                    && receipt.notice_state == "pending"
                    && receipt.notice_reason.is_none()
                {
                    render(language, "cli-message-write-unconfirmed", &[])
                } else {
                    render_message_notice(
                        language,
                        receipt.delivery_stage.as_deref(),
                        &receipt.notice_state,
                        receipt.notice_reason.as_deref(),
                        false,
                    )
                },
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
    }
}

#[cfg(test)]
#[test]
fn offline_message_receipt_and_sent_list_explain_the_wait() {
    let receipt = TeamMessageReceipt {
        delivery_stage: Some("waiting".into()),
        notice_state: "pending".into(),
        notice_reason: Some("worker_offline".into()),
        ..Default::default()
    };
    let page = SentTeamMessagePage {
        messages: vec![azami_protocol::azami::v1::SentTeamMessage {
            receipt: receipt.clone().into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for (language, expected) in [
        (
            Language::Japanese,
            "宛先の機械がつながっていません。つながったら届けます。",
        ),
        (
            Language::English,
            "The recipient's machine is offline. Delivery will resume when it connects.",
        ),
    ] {
        let mut sent = Vec::new();
        let mut list = Vec::new();
        render_receipt(&mut sent, &receipt, false, language, "id", "lookup").unwrap();
        write_sent(&mut list, &page, false, language).unwrap();
        assert!(String::from_utf8(sent).unwrap().contains(expected));
        assert!(String::from_utf8(list).unwrap().contains(expected));
    }
    let mut sent = Vec::new();
    let mut list = Vec::new();
    render_receipt(&mut sent, &receipt, true, Language::English, "id", "lookup").unwrap();
    write_sent(&mut list, &page, true, Language::English).unwrap();
    let sent: Value = serde_json::from_slice(&sent).unwrap();
    let list: Value = serde_json::from_slice(&list).unwrap();
    assert_eq!(sent["result"]["notice_reason"], "worker_offline");
    assert!(sent["result"].get("notice_next").is_none());
    assert_eq!(list["messages"][0]["reason"], "worker_offline");
}

#[cfg(test)]
#[test]
fn sent_list_explains_an_unavailable_agent_without_changing_json() {
    use azami_formation::message::DIRECT_AGENT_UNAVAILABLE;

    let page = SentTeamMessagePage {
        messages: vec![azami_protocol::azami::v1::SentTeamMessage {
            receipt: TeamMessageReceipt {
                delivery_stage: Some("waiting".into()),
                notice_reason: Some(DIRECT_AGENT_UNAVAILABLE.into()),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for (language, reason, no_resend, check_agent) in [
        (
            Language::Japanese,
            "宛先の窓でエージェントを確認できませんでした。",
            "送り直すと二重に届くことがあります。",
            "宛先の窓でエージェントが動いているかを確かめてください。",
        ),
        (
            Language::English,
            "Azami could not verify the agent in the recipient's window.",
            "Resending may deliver it twice.",
            "check whether the agent is running in the recipient's window.",
        ),
    ] {
        let mut text = Vec::new();
        write_sent(&mut text, &page, false, language).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains(reason), "{text}");
        assert!(text.contains(no_resend), "{text}");
        assert!(text.contains(check_agent), "{text}");
    }

    let mut json = Vec::new();
    write_sent(&mut json, &page, true, Language::Japanese).unwrap();
    let list: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(list["messages"][0]["delivery_stage"], "waiting");
    assert_eq!(list["messages"][0]["reason"], DIRECT_AGENT_UNAVAILABLE);
}

#[cfg(test)]
#[test]
fn sent_list_explains_an_unobserved_recipient_without_changing_json() {
    let page = SentTeamMessagePage {
        messages: vec![azami_protocol::azami::v1::SentTeamMessage {
            receipt: TeamMessageReceipt {
                delivery_stage: Some("waiting".into()),
                notice_reason: Some("observation_unavailable".into()),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for (language, reason) in [
        (
            Language::Japanese,
            "保留中です。宛先の窓とセッションを観測できません。",
        ),
        (
            Language::English,
            "Held while the recipient’s pane and session observation is unavailable.",
        ),
    ] {
        let mut text = Vec::new();
        write_sent(&mut text, &page, false, language).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains(reason), "{text}");
        assert!(!text.contains("/exit"), "{text}");
    }

    let mut json = Vec::new();
    write_sent(&mut json, &page, true, Language::Japanese).unwrap();
    let list: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(list["messages"][0]["reason"], "observation_unavailable");
}

#[cfg(test)]
#[test]
fn sent_list_explains_a_full_recipient_without_asking_for_action() {
    let page = SentTeamMessagePage {
        messages: vec![azami_protocol::azami::v1::SentTeamMessage {
            receipt: TeamMessageReceipt {
                delivery_stage: Some("waiting".into()),
                notice_reason: Some("receiver_at_capacity".into()),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for (language, reason) in [
        (
            Language::Japanese,
            "受け手の窓に未読が多いため、順番を待っています。",
        ),
        (
            Language::English,
            "Waiting its turn because the recipient's window has many unread messages.",
        ),
    ] {
        let mut text = Vec::new();
        write_sent(&mut text, &page, false, language).unwrap();
        let text = String::from_utf8(text).unwrap();
        let (_, rest) = text.split_once(reason).expect(&text);
        assert_eq!(rest.trim(), message_display_id(""), "{text}");
    }

    let mut json = Vec::new();
    write_sent(&mut json, &page, true, Language::Japanese).unwrap();
    let list: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(list["messages"][0]["reason"], "receiver_at_capacity");
}

#[cfg(any(test, unix, windows))]
pub(super) fn write_page(
    mut output: impl Write,
    page: &TeamMessagePage,
    actor: &MemberArgs,
    exact: bool,
    history: bool,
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
        if !exact || !receipt.operator_sender {
            let sender = if receipt.operator_sender {
                render(language, "cli-message-operator", &[])
            } else if !exact && !history {
                format!(
                    "{} / {}",
                    team_display_id(&receipt.source_team_id).escape_debug(),
                    member_display_id(&receipt.source_member_id).escape_debug()
                )
            } else {
                let team = team_display_id(&receipt.source_team_id)
                    .escape_debug()
                    .to_string();
                let member = member_display_id(&receipt.source_member_id)
                    .escape_debug()
                    .to_string();
                render(
                    language,
                    "cli-message-sender",
                    &[
                        ("team", azami_i18n::MessageValue::Text(&team)),
                        ("member", azami_i18n::MessageValue::Text(&member)),
                    ],
                )
            };
            if !exact {
                write!(
                    output,
                    "{}  ",
                    message_display_id(&receipt.message_id).escape_debug()
                )
                .map_err(Failure::OutputFailed)?;
            }
            write!(output, "{sender}").map_err(Failure::OutputFailed)?;
            if history && receipt.notice_state == "pending" && item.body.is_some() {
                write!(
                    output,
                    "  {}",
                    render(language, "cli-message-history-unconfirmed", &[])
                )
                .map_err(Failure::OutputFailed)?;
            }
            writeln!(output).map_err(Failure::OutputFailed)?;
        }
        if !receipt.operator_sender
            && actor.run == receipt.recipient_team_id
            && actor.as_member == receipt.recipient_member_id
            && let Some(reply) = azami_message::formation::message_reply_command_with_quote(
                &receipt.source_team_id,
                &receipt.source_member_id,
                &receipt.recipient_team_id,
                &receipt.recipient_member_id,
                quote_command_word,
            )
        {
            writeln!(output, "{reply}").map_err(Failure::OutputFailed)?;
        }
        let body = item
            .body
            .as_deref()
            .map(escape_body)
            .unwrap_or_else(|| render(language, "cli-message-expired", &[]));
        writeln!(output, "{body}").map_err(Failure::OutputFailed)?;
    }
    if !page.next_page_token.is_empty() {
        let command = message_history_command(&actor.run);
        writeln!(
            output,
            "{} {command} --page-token={}",
            render(language, "cli-message-continue", &[]),
            quote_command_word(&page.next_page_token)
        )
        .map_err(Failure::OutputFailed)?;
    }
    Ok(())
}
