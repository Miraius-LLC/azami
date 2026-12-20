use std::{collections::HashMap, sync::OnceLock};

use azami_cli::team_messages::{escape_body, render as render_message};
use azami_i18n::{Catalog, Language, MessageValue};
use azami_message::formation::{self, Activity, Seat};
use azami_server::FormationNoticeCopy;
use azami_storage::messages::{CODEX_HOLD_EXPIRED, DirectDeliveryNotice, LEGACY_EXPIRED_WAITING};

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
                        Some("idle") => Activity::Idle,
                        Some("working") => Activity::Working,
                        Some("blocked") => Activity::Blocked,
                        Some("waiting_for_conversation") => Activity::WaitingForConversation,
                        _ => Activity::Unknown,
                    },
                })
                .collect::<Vec<_>>();
            coordinator(tag, team, lead, &seats, addition)
        }
        FormationNoticeCopy::Member {
            team,
            role,
            coordinator,
        } => {
            let catalog = catalog(tag)?;
            formation::render_member(
                |key, fields| render(catalog, key, fields),
                team,
                role,
                coordinator,
            )
        }
        FormationNoticeCopy::Closure { team, canceled } => {
            let catalog = catalog(tag)?;
            let key = if canceled {
                "formation-notice-closure-canceled"
            } else {
                "formation-notice-closure"
            };
            let body = format!("azami: {}", render(catalog, key, &[("team", team)])?);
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

#[derive(Clone, Copy)]
pub(super) enum DeliveryIssue {
    Window,
    Checking,
    CodexAwaitingPickup,
    CodexHoldExpired,
    LegacyTimeout,
    WaitingForWindow,
    TooLarge,
    Unconfirmed,
}

impl DeliveryIssue {
    pub(super) fn from_reason(reason: &str) -> Option<Self> {
        Some(match reason {
            "The recipient's seated window is no longer available."
            | "The recipient's seat changed before delivery was confirmed."
            | "The recipient's window changed before input."
            | "The Worker could not identify the recipient's current window."
            | "The previous delivery route found a different conversation."
            | "The previous delivery route could not verify the recipient's conversation."
            | "The previous delivery route could no longer verify the recipient's seat."
            | "The recipient's Codex conversation could not be verified." => Self::Window,
            "Codex is still working in the recipient's thread. The Worker will check again."
            | "Codex was idle and the Worker will check again before resending."
            | "Codex could not confirm delivery. The Worker will check after reconnecting."
            | "Could not confirm input while the Codex endpoint was unavailable."
            | "Delivery cannot be checked until the recipient's Worker is updated."
            | "legacy_pending"
            | "awaiting_first_turn" => Self::Checking,
            "Codex queued the delivery but its start is unconfirmed." => Self::CodexAwaitingPickup,
            "The previous delivery route timed out before confirming input." => Self::LegacyTimeout,
            CODEX_HOLD_EXPIRED => Self::CodexHoldExpired,
            LEGACY_EXPIRED_WAITING => Self::WaitingForWindow,
            "The previous delivery route could not accept the Message size." => Self::TooLarge,
            "Could not confirm delivery. The body may already be in the recipient's window."
            | "Codex did not confirm input."
            | "Could not confirm input in the original conversation."
            | "The agent's native route did not confirm input."
            | "expired"
            | "unconfirmed" => Self::Unconfirmed,
            _ => return None,
        })
    }

    pub(super) fn reason(self) -> &'static str {
        match self {
            Self::Window => "formation-delivery-reason-window",
            Self::Checking => "formation-delivery-reason-checking",
            Self::CodexAwaitingPickup => "formation-delivery-reason-codex-awaiting-pickup",
            Self::LegacyTimeout => "formation-delivery-reason-legacy-timeout",
            Self::CodexHoldExpired => "formation-delivery-reason-codex-hold-expired",
            Self::WaitingForWindow => "formation-delivery-reason-waiting-for-window",
            Self::TooLarge => "formation-delivery-reason-size",
            Self::Unconfirmed => "formation-delivery-reason-unconfirmed",
        }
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
    let issue = match DeliveryIssue::from_reason(&notice.reason) {
        Some(DeliveryIssue::WaitingForWindow) if notice.input_unknown => {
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
    } else if unknown {
        "cli-message-delivery-unknown"
    } else if matches!(issue, Some(DeliveryIssue::CodexHoldExpired)) {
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
    let reason = issue.map_or(
        "formation-delivery-reason-unavailable",
        DeliveryIssue::reason,
    );
    let mut action = render_message(language, action, &[]);
    if !notice.report && unknown && !notice.delivered {
        action.push(' ');
        action.push_str(&render_message(
            language,
            "formation-delivery-action-message-status",
            &[],
        ));
    }
    let key = "formation-delivery-notice";
    let body = render_message(
        language,
        key,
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
    );
    (body != key).then_some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            input_unknown: true,
            delivered: false,
        };
        let waiting = for_server("en", FormationNoticeCopy::NonDelivery(&notice)).unwrap();
        assert!(
            waiting.contains("· Report ·") && waiting.contains("No action now"),
            "{waiting}"
        );
        notice.reason =
            "Could not confirm delivery. The body may already be in the recipient's window.".into();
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
            assert!(rendered.contains("azami message list --sent"), "{rendered}");
        }
        notice.reason = "Codex queued the delivery but its start is unconfirmed.".into();
        for (locale, reason, action) in [
            (
                "en",
                "has not confirmed",
                "reopen the original Codex conversation",
            ),
            (
                "ja",
                "読み始めたことは確認できていません",
                "元の Codex の会話を開き直",
            ),
        ] {
            let rendered = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(
                rendered.contains(reason) && rendered.contains(action),
                "{rendered}"
            );
        }
        notice.reason = LEGACY_EXPIRED_WAITING.into();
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
            for expected in [waiting, reconnects, no_resend, urgent] {
                assert!(text.contains(expected), "{text}");
            }
            notice.input_unknown = true;
            let text = for_server(locale, FormationNoticeCopy::NonDelivery(&notice)).unwrap();
            assert!(text.contains(unknown), "{text}");
            assert!(!text.contains(reconnects), "{text}");
        }
        notice.input_unknown = false;
        notice.reason = "The previous delivery route could not accept the Message size.".into();
        let shorter = for_server("en", FormationNoticeCopy::NonDelivery(&notice)).unwrap();
        assert!(
            shorter.contains("Send a shorter Message only after"),
            "{shorter}"
        );
        assert!(shorter.contains("no longer pending"), "{shorter}");
    }

    #[test]
    fn welcome_is_one_shell_plain_line_with_english_fallback() {
        let copy = || FormationNoticeCopy::Member {
            team: "example",
            role: "re\nview$\"",
            coordinator: "lead'\u{2028}",
        };
        let japanese = for_server("ja-JP", copy()).unwrap();
        let english = for_server("unsupported", copy()).unwrap();
        assert_eq!(
            japanese,
            "azami: チーム「example」に入りました。仕事は司令塔から届きます。返事は要りません。届くまで待ってください。"
        );
        assert_eq!(
            english,
            "azami: You joined Team example. Wait for work from the coordinator. No reply needed."
        );
        for body in [japanese, english] {
            assert!(!body.contains(['\n', '\r', '\u{2028}', '$', '\'', '"']));
        }
        let valid_role = ["選択 review_linux.v2"; 4].join(" ");
        let partial = for_server(
            "en",
            FormationNoticeCopy::Member {
                team: "invalid;name",
                role: &valid_role,
                coordinator: "Lead\u{00a0}v2",
            },
        )
        .unwrap();
        assert_eq!(
            partial,
            format!(
                "azami: You joined a team. Your role is {valid_role}. Wait for work from the coordinator. No reply needed."
            ),
        );
        let blank = for_server(
            "en",
            FormationNoticeCopy::Member {
                team: "example",
                role: "   ",
                coordinator: "Lead.v2",
            },
        )
        .unwrap();
        assert_eq!(
            blank,
            "azami: You joined Team example. Your coordinator is Lead.v2. Wait for work from the coordinator. No reply needed."
        );
    }

    #[test]
    fn welcome_keeps_safe_labels_for_either_delivery_route() {
        let expected = [
            (
                "en",
                "azami: You joined Team example. Your role is 確認 review_linux. Your coordinator is Lead.v2. Wait for work from the coordinator. No reply needed.",
            ),
            (
                "ja",
                "azami: チーム「example」に入りました。あなたは 確認 review_linux です。司令塔は Lead.v2 です。仕事は司令塔から届きます。返事は要りません。届くまで待ってください。",
            ),
        ];
        for (language, body) in expected {
            let actual = for_server(
                language,
                FormationNoticeCopy::Member {
                    team: "example",
                    role: "確認 review_linux",
                    coordinator: "Lead.v2",
                },
            )
            .unwrap();
            assert_eq!(actual, body);
            assert!(formation::is_terminal_member_notice(&actual));
        }
    }
}
