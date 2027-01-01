use std::{collections::HashMap, sync::OnceLock};

use azami_cli::team_messages::{escape_body, render as render_message, try_render};
use azami_i18n::{Catalog, Language, MessageValue};
use azami_message::formation::{self, Activity, Seat};
use azami_server::FormationNoticeCopy;
use azami_storage::messages::{DeliveryIssue, DirectDeliveryNotice};

const SOURCES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/formation_catalogs.rs"));

pub fn catalog(tag: &str) -> Option<&'static Catalog> {
    static CATALOGS: OnceLock<HashMap<String, Catalog>> = OnceLock::new();
    let catalogs = CATALOGS.get_or_init(|| {
        SOURCES
            .iter()
            .filter_map(|(name, source)| {
                let key = name.to_ascii_lowercase();
                Catalog::for_tag(name, source)
                    .ok()
                    .map(|catalog| (key, catalog))
            })
            .collect()
    });
    let tag = tag.trim().replace('_', "-").to_ascii_lowercase();
    catalogs
        .get(&tag)
        .or_else(|| {
            tag.split_once('-')
                .and_then(|(primary, _)| catalogs.get(primary))
        })
        .or_else(|| catalogs.get("en"))
}

pub fn coordinator(
    tag: &str,
    team: &str,
    coordinator: &str,
    seats: &[Seat<'_>],
    addition: bool,
) -> Option<String> {
    let catalog = catalog(tag)?;
    formation::render(
        |key, fields| render(catalog, key, fields),
        team,
        coordinator,
        seats,
        addition,
    )
}

pub fn for_server(tag: &str, copy: FormationNoticeCopy<'_>) -> Option<String> {
    match copy {
        FormationNoticeCopy::NonDelivery(notice) => delivery_notice(tag, notice),
        FormationNoticeCopy::SocketStart(message) => {
            use azami_formation::ShortReference;
            let (_, id, task) = message.socket_start_notice.as_ref()?;
            let delivery = message
                .delivery_id
                .strip_prefix(azami_storage::messages::SOCKET_START_NOTICE_PREFIX)?;
            let (key, reference) = if delivery.starts_with("delivery:report:") {
                (
                    "formation-report-start-unconfirmed",
                    ShortReference::from_task_id(id),
                )
            } else if *task {
                (
                    "formation-task-start-unconfirmed",
                    ShortReference::from_task_id(id),
                )
            } else {
                (
                    "formation-message-start-unconfirmed",
                    ShortReference::from_message_id(delivery.strip_prefix("delivery:")?),
                )
            };
            let short = reference.map_or_else(|| id.clone(), |reference| reference.to_string());
            render(
                catalog(tag)?,
                key,
                &[("id", &short), ("delivery", delivery)],
            )
        }
        FormationNoticeCopy::Coordinator {
            team,
            coordinator: lead,
            seats,
            addition,
        } => {
            let seats = seats
                .iter()
                .map(|seat| Seat {
                    member: seat.member,
                    role: seat.role,
                    window: seat.window,
                    activity: match seat.activity {
                        Some("idle" | "quota_exhausted") => Activity::Idle,
                        Some("working") => Activity::Working,
                        Some("blocked") => Activity::Blocked,
                        Some("done") => Activity::Done,
                        Some("waiting_for_conversation") => Activity::WaitingForConversation,
                        _ => Activity::Unknown,
                    },
                })
                .collect::<Vec<_>>();
            coordinator(tag, team, lead, &seats, addition)
        }
        FormationNoticeCopy::RoleChanged(team, role, coordinator) => {
            let guide = if coordinator { "coordinator" } else { "member" };
            let render_role = |role| {
                render(
                    catalog(tag)?,
                    "formation-notice-role-changed",
                    &[("team", team), ("role", role), ("guide", guide)],
                )
            };
            let body = format!("azami: {}", render_role(role)?);
            formation::is_terminal_member_notice(&body)
                .then_some(body)
                .or_else(|| Some(format!("azami: {}", render_role("…")?)))
        }
        FormationNoticeCopy::Closure { team } => {
            let catalog = catalog(tag)?;
            let body = format!(
                "azami: {}",
                render(catalog, "formation-notice-closure", &[("team", team)])?
            );
            formation::is_terminal_member_notice(&body).then_some(body)
        }
    }
}

fn render(catalog: &Catalog, key: &str, fields: &[(&str, &str)]) -> Option<String> {
    let values = fields
        .iter()
        .map(|(name, value)| (*name, MessageValue::Text(value)))
        .collect::<Vec<_>>();
    catalog.render(key, &values).ok()
}

pub(super) fn delivery_reason(issue: DeliveryIssue) -> &'static str {
    match issue {
        DeliveryIssue::WindowMissing => "formation-delivery-reason-window-missing",
        DeliveryIssue::Window => "formation-delivery-reason-window",
        DeliveryIssue::Checking => "formation-delivery-reason-checking",
        DeliveryIssue::CodexAwaitingPickup => "formation-delivery-reason-codex-awaiting-pickup",
        DeliveryIssue::CodexHoldExpired => "formation-delivery-reason-codex-hold-expired",
        DeliveryIssue::BodyExpired => "formation-delivery-reason-body-expired",
        DeliveryIssue::LegacyTimeout => "formation-delivery-reason-legacy-timeout",
        DeliveryIssue::WaitingForWindow => "formation-delivery-reason-waiting-for-window",
        DeliveryIssue::TooLarge => "formation-delivery-reason-size",
        DeliveryIssue::Unconfirmed => "formation-delivery-reason-unconfirmed",
    }
}

pub(super) fn delivery_action(issue: Option<DeliveryIssue>, unknown: bool) -> &'static str {
    match (issue, unknown) {
        (Some(DeliveryIssue::CodexAwaitingPickup), _) => {
            "formation-delivery-action-codex-awaiting-pickup"
        }
        (Some(DeliveryIssue::Checking), _) => "formation-delivery-action-wait",
        (_, true) => "formation-delivery-action-confirm",
        (Some(DeliveryIssue::WaitingForWindow), false) => {
            "formation-delivery-action-wait-for-window"
        }
        (Some(DeliveryIssue::CodexHoldExpired), false) => {
            "formation-delivery-action-message-status"
        }
        (Some(DeliveryIssue::BodyExpired), false) => "formation-delivery-action-expired",
        (Some(DeliveryIssue::TooLarge), false) => "formation-delivery-action-shorter",
        _ => "formation-delivery-action-window",
    }
}

pub(super) fn bounded_line(text: &str, limit: usize) -> String {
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

fn delivery_notice(tag: &str, notice: &DirectDeliveryNotice) -> Option<String> {
    use azami_i18n::MessageValue::Text;

    let language = Language::from_locale(tag).unwrap_or_default();
    let issue = match notice.issue {
        Some(DeliveryIssue::WaitingForWindow) if notice.input_unknown => {
            Some(DeliveryIssue::Unconfirmed)
        }
        Some(DeliveryIssue::WindowMissing) if notice.delivered || notice.report => {
            Some(DeliveryIssue::Window)
        }
        Some(DeliveryIssue::WindowMissing) if notice.input_unknown => {
            Some(DeliveryIssue::Unconfirmed)
        }
        issue => issue,
    };
    let unknown = notice.input_unknown
        || matches!(
            issue,
            Some(
                DeliveryIssue::LegacyTimeout
                    | DeliveryIssue::Unconfirmed
                    | DeliveryIssue::CodexAwaitingPickup
            )
        );
    let status = if notice.delivered {
        "cli-message-delivery-handed-off"
    } else if issue == Some(DeliveryIssue::CodexAwaitingPickup) {
        "cli-message-delivery-awaiting-confirmation"
    } else if unknown {
        "cli-message-delivery-unknown"
    } else if matches!(
        issue,
        Some(DeliveryIssue::CodexHoldExpired | DeliveryIssue::BodyExpired)
    ) {
        "cli-message-notice-short-expired"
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
        render_message(language, "formation-delivery-preview-empty", &[])
    } else {
        preview
    };
    let reason = issue.map_or("formation-delivery-reason-unavailable", delivery_reason);
    let mut action = render_message(language, action, &[]);
    if !notice.report && unknown && !notice.delivered {
        action.push(' ');
        action.push_str(&render_message(
            language,
            "formation-delivery-action-message-status",
            &[],
        ));
    }
    try_render(
        language,
        "formation-delivery-notice",
        &[
            ("kind", Text(&render_message(language, kind, &[]))),
            ("status", Text(&render_message(language, status, &[]))),
            ("sender", Text(&sender)),
            ("recipient", Text(&recipient)),
            ("time", Text(&time)),
            ("preview", Text(&preview)),
            ("reason", Text(&render_message(language, reason, &[]))),
            ("action", Text(&action)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_at_zero_quota_is_listed_like_an_idle_seat() {
        let notice = |activity| {
            for_server(
                "en",
                FormationNoticeCopy::Coordinator {
                    team: "team",
                    coordinator: "lead",
                    seats: &[azami_server::FormationNoticeSeat {
                        member: "reader",
                        role: "reviewer",
                        window: None,
                        activity: Some(activity),
                    }],
                    addition: false,
                },
            )
            .unwrap()
        };
        assert_ne!(notice("idle"), notice("unreported"));
        assert_eq!(notice("quota_exhausted"), notice("idle"));
    }

    #[test]
    fn missing_window_notice_describes_pending_delivery_in_both_languages() {
        let mut notice = DirectDeliveryNotice {
            language: None,
            recipient_team: "recipient".into(),
            recipient_member: "reader".into(),
            sender_team: "sender".into(),
            sender_member: "writer".into(),
            written_ms: 2_000,
            report: false,
            excerpt: "Fixture Message".into(),
            reason: azami_storage::messages::DIRECT_WINDOW_MISSING.into(),
            issue: DeliveryIssue::from_legacy_reason(
                azami_storage::messages::DIRECT_WINDOW_MISSING,
            ),
            input_unknown: false,
            delivered: false,
        };
        for (tag, expected) in [
            (
                "en",
                "The recipient's seated window is no longer available. The Message is still pending.",
            ),
            ("ja", "宛先の窓が見つかりません。便りは保留中です。"),
        ] {
            let text = for_server(tag, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(text.contains(expected), "{text}");
            notice.delivered = true;
            let delivered = for_server(tag, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(!delivered.contains(expected), "{delivered}");
            notice.delivered = false;
        }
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
            issue: Some(DeliveryIssue::LegacyTimeout),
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
            let text = for_server(tag, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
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
            issue: Some(DeliveryIssue::Checking),
            input_unknown: true,
            delivered: false,
        };
        let waiting = for_server("en", FormationNoticeCopy::NonDelivery(&notice)).unwrap();
        assert!(
            waiting.contains("· Report ·") && waiting.contains("No action now"),
            "{waiting}"
        );
        notice.issue = Some(DeliveryIssue::Unconfirmed);
        let unknown = for_server("ja", FormationNoticeCopy::NonDelivery(&notice)).unwrap();
        assert!(
            unknown.contains("報告") && unknown.contains("送り直さず"),
            "{unknown}"
        );
        notice.delivered = true;
        assert!(
            for_server("ja", FormationNoticeCopy::NonDelivery(&notice))
                .unwrap()
                .contains("その後")
        );
        notice.delivered = false;
        notice.report = false;
        for locale in ["en", "ja"] {
            let rendered = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(rendered.contains("azami message list"), "{rendered}");
        }
        notice.issue = Some(DeliveryIssue::BodyExpired);
        notice.input_unknown = false;
        for (locale, status, reason, action) in [
            ("en", "Expired", "body expired", "contact them again"),
            ("ja", "期限切れ", "本文の期限が切れました", "改めて連絡"),
        ] {
            let rendered = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            for value in [status, reason, action] {
                assert!(rendered.contains(value), "{rendered}");
            }
        }
        notice.input_unknown = true;
        let unknown_expiry = for_server("en", FormationNoticeCopy::NonDelivery(&notice)).unwrap();
        assert!(
            unknown_expiry.contains("body expired") && unknown_expiry.contains("Ask the recipient")
        );
        notice.issue = Some(DeliveryIssue::CodexAwaitingPickup);
        for (locale, status, reason, action) in [
            (
                "en",
                "Awaiting confirmation",
                "has not confirmed",
                "reopen the original Codex conversation",
            ),
            (
                "ja",
                "確認待ち",
                "読み始めたことは確認できていません",
                "元の Codex の会話を開き直",
            ),
        ] {
            let rendered = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(
                rendered.contains(status) && rendered.contains(reason) && rendered.contains(action),
                "{rendered}"
            );
        }
        notice.issue = Some(DeliveryIssue::WaitingForWindow);
        notice.reason = azami_storage::messages::LEGACY_EXPIRED_WAITING.into();
        for (locale, waiting, reconnects, no_resend, urgent, unknown) in [
            (
                "en",
                "Waiting",
                "reconnects",
                "need to resend",
                "urgent",
                "Unknown",
            ),
            (
                "ja",
                "待っている",
                "つながったら",
                "送り直しは要りません",
                "急ぐ場合",
                "分からない",
            ),
        ] {
            notice.input_unknown = false;
            let text = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            let original_reason = std::mem::replace(
                &mut notice.reason,
                "A different description of the recorded outcome.".into(),
            );
            assert_eq!(
                for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).as_deref(),
                Some(text.as_str())
            );
            notice.reason = original_reason;
            for expected in [waiting, reconnects, no_resend, urgent] {
                assert!(text.contains(expected), "{text}");
            }
            notice.input_unknown = true;
            let text = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(text.contains(unknown), "{text}");
            assert!(!text.contains(reconnects), "{text}");
        }
        notice.input_unknown = false;
        notice.issue = Some(DeliveryIssue::TooLarge);
        let shorter = for_server("en", FormationNoticeCopy::NonDelivery(&notice)).unwrap();
        assert!(
            shorter.contains("Send a shorter Message only after"),
            "{shorter}"
        );
        assert!(shorter.contains("no longer pending"), "{shorter}");
    }
}
