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
    {
        let member = shell_word(target.member);
        let team = shell_word(&team);
        let assign = text(
            "formation-notice-assign",
            &[("team", &team), ("member", &member)],
        )?;
        let _ = write!(body, "\n{assign}");
    }
    Some(body)
}

/// Render the one-line welcome for either a new or an existing conversation.
/// Omit a label and its clause when the label cannot be used as terminal text.
#[must_use]
pub fn render_member(
    text: impl Fn(&str, &[(&str, &str)]) -> Option<String>,
    team: &str,
    role: &str,
    coordinator: &str,
) -> Option<String> {
    let mut message = match terminal_label(team) {
        Some(team) => text("formation-notice-member-joined-team", &[("team", team)])?,
        None => text("formation-notice-member-joined", &[])?,
    };
    let separator = text("formation-notice-member-separator", &[])?;
    if let Some(role) = terminal_label(role) {
        message.push_str(&separator);
        message.push_str(&text("formation-notice-member-role", &[("role", role)])?);
    }
    if let Some(coordinator) = terminal_label(coordinator) {
        message.push_str(&separator);
        message.push_str(&text(
            "formation-notice-member-coordinator",
            &[("coordinator", coordinator)],
        )?);
    }
    message.push_str(&separator);
    message.push_str(&text("formation-notice-member-wait", &[])?);
    let message = format!("azami: {message}");
    is_terminal_member_notice(&message).then_some(message)
}

/// Recognize a complete single-line notice suitable for agent input.
#[must_use]
pub fn is_terminal_member_notice(body: &str) -> bool {
    body.strip_prefix("azami: ")
        .is_some_and(|line| !line.trim().is_empty() && !line.chars().any(shell_special))
}

fn terminal_label(value: &str) -> Option<&str> {
    (!value.trim().is_empty()
        && value.chars().all(|character| {
            !shell_special(character) && (!character.is_whitespace() || character == ' ')
        }))
    .then_some(value)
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
    needs_team: bool,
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
    let mut command = format!(
        "azami message write member id={}",
        shell_word(source_member)
    );
    if needs_team {
        command.push_str(&format!(" --team={}", shell_word(recipient_team)));
    }
    Some(command)
}

fn shell_word(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
