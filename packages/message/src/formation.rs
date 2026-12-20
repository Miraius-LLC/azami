//! Formation notices shared by terminal previews and the Server's Message writer.

use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Japanese,
}

impl Language {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "en" => Some(Self::English),
            "ja" => Some(Self::Japanese),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Activity {
    Idle,
    Working,
    Blocked,
    WaitingForConversation,
    Unknown,
}

pub struct Seat<'a> {
    pub member: &'a str,
    pub role: &'a str,
    pub window: Option<&'a str>,
    pub activity: Activity,
}

#[must_use]
pub fn render(
    language: Language,
    team: &str,
    coordinator: &str,
    seats: &[Seat<'_>],
    addition: bool,
) -> String {
    let team = field(team);
    let coordinator = field(coordinator);
    let mut text = match (language, addition) {
        (Language::English, false) => {
            format!("Team \"{team}\" is set up. You are the coordinator ({coordinator}).")
        }
        (Language::English, true) => {
            format!("Seats added to Team \"{team}\". You are the coordinator ({coordinator}).")
        }
        (Language::Japanese, false) => {
            format!("チーム「{team}」を編成しました。あなたの役割は司令塔（{coordinator}）です。")
        }
        (Language::Japanese, true) => format!(
            "チーム「{team}」に席を追加しました。あなたの役割は司令塔（{coordinator}）です。"
        ),
    };
    text.push_str("\n\n");
    for seat in seats {
        let member = field(&member_label(seat.member));
        let role = field(seat.role);
        let state = match (language, seat.activity) {
            (Language::English, Activity::Idle) => "Idle",
            (Language::English, Activity::Working) => "Working",
            (Language::English, Activity::Blocked) => "Waiting for human confirmation",
            (Language::English, Activity::WaitingForConversation) => {
                "Waiting for the conversation to start"
            }
            (Language::English, Activity::Unknown) => "Status unknown",
            (Language::Japanese, Activity::Idle) => "待機中",
            (Language::Japanese, Activity::Working) => "作業中",
            (Language::Japanese, Activity::Blocked) => "人の確認待ち",
            (Language::Japanese, Activity::WaitingForConversation) => "会話の開始待ち",
            (Language::Japanese, Activity::Unknown) => "状態不明",
        };
        let window = seat.window.map(field);
        let window = match (language, window.as_deref()) {
            (Language::English, Some(name)) => format!("\"{name}\" window"),
            (Language::English, None) => "Window name unavailable".into(),
            (Language::Japanese, Some(name)) => format!("窓「{name}」"),
            (Language::Japanese, None) => "窓名不明".into(),
        };
        let _ = writeln!(text, "- {member} — {role} / {window} / {state}");
    }
    let _ = match language {
        Language::English => write!(text, "\nCoordinator guide: azami skills show coordinator"),
        Language::Japanese => write!(text, "\n司令塔の案内: azami skills show coordinator"),
    };
    if let Some(target) = seats
        .iter()
        .find(|seat| {
            seat.role != coordinator && !matches!(seat.activity, Activity::WaitingForConversation)
        })
        .or_else(|| seats.iter().find(|seat| seat.role != coordinator))
    {
        let member = shell_word(target.member);
        let team = shell_word(&team);
        let _ = match language {
            Language::English => write!(
                text,
                "\nAssign work: azami task create --team {team} --member {member} --summary \"Review the changes\" --acceptance \"Summarize findings in a Result\""
            ),
            Language::Japanese => write!(
                text,
                "\n仕事を頼む: azami task create --team {team} --member {member} --summary \"変更をレビューする\" --acceptance \"指摘を Result にまとめる\""
            ),
        };
    }
    text
}

/// Render the same one-line welcome for an existing or newly opened conversation.
#[must_use]
pub fn render_member(language: Language, team: &str, role: &str, coordinator: &str) -> String {
    let team = field(team);
    let role = field(role);
    let coordinator = field(coordinator);
    match language {
        Language::English => format!(
            "You joined Team \"{team}\". Your role is {role}. {coordinator} is the coordinator. Wait for a Task from the coordinator. No reply needed."
        ),
        Language::Japanese => format!(
            "Team「{team}」に入りました。あなたは {role} です。司令塔は {coordinator} です。仕事は司令塔から届きます。返事は要りません。届くまで待ってください。"
        ),
    }
}

#[must_use]
pub fn member_label(id: &str) -> String {
    match id.strip_prefix("member-") {
        Some(hex) if hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            format!("member-{}…", &hex[..8])
        }
        _ => id.to_owned(),
    }
}

fn field(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() || matches!(character, '\u{2028}' | '\u{2029}') {
                '�'
            } else {
                character
            }
        })
        .collect()
}

fn shell_word(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::{Language, render_member};

    #[test]
    fn member_welcome_is_localized_and_uses_only_formation_facts() {
        assert_eq!(
            render_member(Language::Japanese, "Example", "review", "lead"),
            "Team「Example」に入りました。あなたは review です。司令塔は lead です。仕事は司令塔から届きます。返事は要りません。届くまで待ってください。"
        );
        assert_eq!(
            render_member(Language::English, "Example", "review", "lead"),
            "You joined Team \"Example\". Your role is review. lead is the coordinator. Wait for a Task from the coordinator. No reply needed."
        );
        let text = render_member(
            Language::English,
            "First\nSecond",
            "re\u{2028}view",
            "lead\r",
        );
        assert!(!text.contains(['\n', '\r', '\u{2028}', '\u{2029}']));
    }
}
