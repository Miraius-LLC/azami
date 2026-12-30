//! Transport-independent assembly of localized Formation notices.

use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub enum Activity {
    Idle,
    Working,
    Blocked,
    Done,
    WaitingForConversation,
    Unknown,
}

pub struct Seat<'a> {
    pub member: &'a str,
    pub role: &'a str,
    pub window: Option<&'a str>,
    pub activity: Activity,
}

/// Select the recorded Team tag, using the actor's language for older Teams.
#[must_use]
pub fn language<'a>(recorded: Option<&'a str>, actor: &'a str) -> &'a str {
    recorded.unwrap_or(actor)
}

/// Render the coordinator's overview or the delta of added seats.
#[must_use]
pub fn render(
    text: impl Fn(&str, &[(&str, &str)]) -> Option<String>,
    team: &str,
    coordinator: &str,
    seats: &[Seat<'_>],
    addition: bool,
) -> Option<String> {
    let team = field(team);
    let coordinator_display = field(coordinator);
    let heading = if addition {
        "formation-notice-added"
    } else {
        "formation-notice-created"
    };
    let mut body = text(
        heading,
        &[("team", &team), ("coordinator", &coordinator_display)],
    )?;
    body.push_str("\n\n");
    for seat in seats {
        let member = field(&member_label(seat.member));
        let role = field(seat.role);
        let state = text(
            match seat.activity {
                Activity::Idle => "formation-notice-idle",
                Activity::Working => "formation-notice-working",
                Activity::Blocked => "formation-notice-blocked",
                Activity::Done => "formation-notice-done",
                Activity::WaitingForConversation => "formation-notice-waiting",
                Activity::Unknown => "formation-notice-unknown",
            },
            &[],
        )?;
        let window = match seat.window {
            Some(name) => text("formation-notice-window", &[("window", &field(name))])?,
            None => text("formation-notice-window-unavailable", &[])?,
        };
        let _ = writeln!(body, "- {member} — {role} / {window} / {state}");
    }
    let guide = text("formation-notice-guide", &[])?;
    let _ = write!(body, "\n{guide}");
    if let Some(target) = seats
        .iter()
        .find(|seat| {
            seat.role != coordinator && !matches!(seat.activity, Activity::WaitingForConversation)
        })
        .or_else(|| seats.iter().find(|seat| seat.role != coordinator))
        && !target.member.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '\'' | '"' | '\\' | '\u{2018}'..='\u{201f}' | '\u{2028}' | '\u{2029}'
                )
        })
    {
        let member = if target.member.starts_with("id=") || target.member.starts_with('-') {
            shell_word(&format!("id={}", target.member))
        } else {
            shell_word(target.member)
        };
        let team = shell_word(&team);
        let assign = text(
            "formation-notice-assign",
            &[("team", &team), ("member", &member)],
        )?;
        let _ = write!(body, "\n{assign}");
    }
    Some(body)
}

/// Recognize a complete single-line notice suitable for agent input.
#[must_use]
pub fn is_terminal_member_notice(body: &str) -> bool {
    body.strip_prefix("azami: ")
        .is_some_and(|line| !line.trim().is_empty() && !line.chars().any(shell_special))
}

fn shell_special(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{2028}'
                | '\u{2029}'
                | '\''
                | '"'
                | '\x60'
                | '$'
                | '\\'
                | '!'
                | '&'
                | ';'
                | '|'
                | '<'
                | '>'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | '*'
                | '?'
                | '~'
                | '#'
                | '^'
                | '='
        )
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

/// Return the command for replying to a Member in the receiving Team.
#[must_use]
pub fn message_reply_command(
    source_team: &str,
    source_member: &str,
    recipient_team: &str,
    recipient_member: &str,
) -> Option<String> {
    message_reply_command_with_quote(
        source_team,
        source_member,
        recipient_team,
        recipient_member,
        |value| reply_shell_word(value, cfg!(windows)),
    )
}

fn reply_shell_word(value: &str, windows: bool) -> String {
    if windows {
        quote_powershell_word(value)
    } else {
        shell_word(value)
    }
}

/// Format the same reply guidance using the caller's command argument quoting.
#[must_use]
pub fn message_reply_command_with_quote(
    source_team: &str,
    source_member: &str,
    recipient_team: &str,
    recipient_member: &str,
    quote: impl FnOnce(&str) -> String,
) -> Option<String> {
    if source_team != recipient_team
        || source_member == recipient_member
        || [source_team, source_member].iter().any(|id| {
            id.trim().is_empty()
                || id
                    .chars()
                    .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        })
    {
        return None;
    }
    Some(format!(
        "azami message write member id={}",
        quote(source_member)
    ))
}

/// Quote a literal for PowerShell.
pub fn quote_powershell_word(value: &str) -> String {
    // PowerShell also closes single-quoted strings at typographic quotes.
    let mut word = String::from("'");
    for ch in value.chars() {
        if matches!(ch, '\'' | '\u{2018}'..='\u{201b}') {
            word.push(ch);
        }
        word.push(ch);
    }
    word.push('\'');
    word
}

fn shell_word(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod reply_tests {
    use super::*;

    #[test]
    fn powershell_words_escape_every_single_quote_character() {
        for quote in ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'] {
            assert_eq!(
                quote_powershell_word(&format!("O{quote}Brien")),
                format!("'O{quote}{quote}Brien'")
            );
        }
    }

    fn assignment_example(member: &str) -> String {
        render(
            |key, values| {
                Some(if let [("team", team), ("member", member)] = values {
                    format!("azami task create --team {team} {member}")
                } else {
                    key.into()
                })
            },
            "team",
            "lead",
            &[
                Seat {
                    member,
                    role: "review",
                    window: None,
                    activity: Activity::Idle,
                },
                Seat {
                    member: "reviewer",
                    role: "another",
                    window: None,
                    activity: Activity::Idle,
                },
            ],
            false,
        )
        .unwrap()
    }

    #[test]
    fn assignment_examples_keep_ordinary_ids_and_escape_exact_selectors() {
        for (member, expected) in [
            ("reviewer", "reviewer"),
            ("id=reviewer", "id=id=reviewer"),
            ("--help", "id=--help"),
        ] {
            let notice = assignment_example(member);
            assert!(
                notice.ends_with(&format!("azami task create --team 'team' '{expected}'")),
                "{notice}"
            );
        }
    }

    #[test]
    fn assignment_examples_omit_quotes_that_depend_on_the_receiving_shell() {
        for member in ["O'Brien", "a\"b", "a’b", "a”b", "a\nb", "dir\\"] {
            let notice = assignment_example(member);
            assert!(notice.contains("formation-notice-guide"), "{notice}");
            assert!(!notice.contains("azami task create"), "{notice}");
        }
    }

    #[test]
    fn reply_guidance_quotes_for_the_receiving_shell() {
        let reply = |windows| {
            message_reply_command_with_quote(
                "run:team",
                "O'Brien",
                "run:team",
                "reviewer",
                |value| reply_shell_word(value, windows),
            )
            .unwrap()
        };

        assert_eq!(reply(false), r"azami message write member id='O'\''Brien'");
        assert_eq!(reply(true), "azami message write member id='O''Brien'");
    }
}
