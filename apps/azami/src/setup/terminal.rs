use std::io::{self, Write};

use azami_cli::{Language, setup_message, skills::Agent};
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};

use super::{
    Component,
    preferences::{self, Preference},
};
use crate::terminal_screen::{Screen, clip};

enum Row {
    Preference(usize),
    Heading(&'static str),
    Component {
        index: usize,
        indent: &'static str,
        label: &'static str,
    },
}

impl Row {
    fn focus(&self, preference_count: usize) -> Option<usize> {
        match *self {
            Self::Preference(index) => Some(index),
            Self::Heading(_) => None,
            Self::Component { index, .. } => Some(preference_count + index),
        }
    }
}

pub(super) fn select(
    components: &[Component],
    preferences: &mut [Preference],
    initial_language: Language,
) -> io::Result<Option<Vec<bool>>> {
    let mut screen = Screen::open(io::stderr())?;
    let mut selected = vec![true; components.len()];
    let mut focus = if components.is_empty() {
        0
    } else {
        preferences.len()
    };
    let mut top = 0;
    let mut rows = (0..preferences.len())
        .map(Row::Preference)
        .collect::<Vec<_>>();
    if !components.is_empty() {
        rows.push(Row::Heading("choose"));
    }
    let mut previous_group = None;
    for (index, component) in components.iter().enumerate() {
        let (group, label) = match component {
            Component::Skills(agent) => (Some(agent_group(*agent)), "skills"),
            Component::Hooks(agent) => (Some(agent_group(*agent)), "hooks"),
            Component::HerdrPlugin => (Some("plugins"), "herdr-enable"),
            Component::WorkerService => (None, "autostart"),
        };
        if let Some(group) = group.filter(|group| Some(*group) != previous_group) {
            rows.push(Row::Heading(group));
        }
        rows.push(Row::Component {
            index,
            indent: if group.is_some() { "  " } else { "" },
            label,
        });
        previous_group = group;
    }

    loop {
        let size = rustix::termios::tcgetwinsize(io::stderr())?;
        let width = size.ws_col;
        let height = size.ws_row;
        let language = preferences::display_language(preferences, initial_language);
        let footer = u16::from(height > 1);
        let body = usize::from(height.saturating_sub(footer).max(1));
        let current_row = rows
            .iter()
            .position(|row| row.focus(preferences.len()) == Some(focus))
            .unwrap_or(0);
        if current_row < top {
            top = current_row;
        } else if current_row >= top + body {
            top = current_row + 1 - body;
        }
        top = top.min(rows.len().saturating_sub(body));
        let out = screen.output();
        queue!(out, Clear(ClearType::All))?;
        for (line_number, row) in rows.iter().skip(top).take(body).enumerate() {
            let line = match *row {
                Row::Preference(index) => {
                    let preference = &preferences[index];
                    let cursor = if focus == index { "> " } else { "" };
                    format!(
                        "{cursor}{}  [ {} ]  {}",
                        setup_message(language, preference.label()),
                        preference.value(),
                        setup_message(language, "switch-preference")
                    )
                }
                Row::Heading(key) => setup_message(language, key),
                Row::Component {
                    index,
                    indent,
                    label,
                } => {
                    let cursor = if preferences.len() + index == focus {
                        ">"
                    } else {
                        " "
                    };
                    let mark = if selected[index] { "x" } else { " " };
                    format!(
                        "{cursor} {indent}[{mark}] {}",
                        setup_message(language, label)
                    )
                }
            };
            queue!(
                out,
                MoveTo(0, line_number as u16),
                Print(clip(&line, width))
            )?;
        }
        if footer != 0 {
            queue!(
                out,
                MoveTo(0, height - 1),
                Print(clip(&setup_message(language, "controls"), width))
            )?;
        }
        out.flush()?;
        if let Event::Key(key) = event::read()?
            && key.kind != KeyEventKind::Release
        {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => return Ok(None),
                (KeyCode::Char('c'), modifiers) if modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(None);
                }
                (KeyCode::Up, _) => focus = focus.saturating_sub(1),
                (KeyCode::Down, _) => {
                    focus = (focus + 1).min((preferences.len() + selected.len()).saturating_sub(1));
                }
                (KeyCode::Tab | KeyCode::Left | KeyCode::Right, _) => {
                    // From the checklist, the shortcut edits the first preference.
                    let index = if focus < preferences.len() { focus } else { 0 };
                    if let Some(preference) = preferences.get_mut(index) {
                        preference.switch();
                    }
                }
                (KeyCode::Char(' '), _) if key.kind == KeyEventKind::Press => {
                    if let Some(checked) = focus
                        .checked_sub(preferences.len())
                        .and_then(|index| selected.get_mut(index))
                    {
                        *checked = !*checked;
                    }
                }
                (KeyCode::Enter, _) => return Ok(Some(selected)),
                _ => {}
            }
        }
    }
}

fn agent_group(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "group-claude",
        Agent::Codex => "group-codex",
    }
}
