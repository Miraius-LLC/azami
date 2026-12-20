use std::{collections::HashMap, sync::OnceLock};

use azami_i18n::{Catalog, MessageValue};
use azami_message::formation::{self, Activity, Seat};
use azami_server::FormationNoticeCopy;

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
        FormationNoticeCopy::NonDelivery(notice) => {
            super::team_messages::delivery_notice(tag, notice)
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

#[cfg(test)]
mod tests {
    use super::*;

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
