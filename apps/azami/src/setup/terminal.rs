use std::io::{self, Write};

use azami_cli::{Language, setup_message, skills::Agent};
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::Print,
    terminal::{Clear, ClearType},
};

use super::Component;
use crate::terminal_screen::{Screen, clip};

pub(super) fn select(
    components: &[Component],
    mut language: Language,
    choose_language: bool,
) -> io::Result<Option<(Vec<bool>, Language)>> {
    let mut screen = Screen::open(io::stderr())?;
    let mut selected = vec![true; components.len()];
    let mut focus = 0;
    let mut top = 0;
    let mut rows = Vec::new();
    let mut previous_group = None;
    for (index, component) in components.iter().enumerate() {
        let (group, label) = match component {
            Component::Skills(agent) => (Some(agent_group(*agent)), "skills"),
            Component::Hooks(agent) => (Some(agent_group(*agent)), "hooks"),
            Component::HerdrPlugin => (Some("plugins"), "herdr-enable"),
            Component::WorkerService => (None, "autostart"),
        };
        if let Some(group) = group.filter(|group| Some(*group) != previous_group) {
            rows.push((None, "", group));
        }
        rows.push((Some(index), if group.is_some() { "  " } else { "" }, label));
        previous_group = group;
    }

    loop {
        let size = rustix::termios::tcgetwinsize(io::stderr())?;
        let width = size.ws_col;
        let height = size.ws_row;
        let header = if choose_language && height > 2 {
            2
        } else {
            u16::from(height > 1)
        };
        let footer = u16::from(height > header + 1);
        let body = usize::from(height.saturating_sub(header + footer).max(1));
        let current_row = rows
            .iter()
            .position(|(index, _, _)| *index == Some(focus))
            .unwrap_or(0);
        if current_row < top {
            top = current_row;
        } else if current_row >= top + body {
            top = current_row + 1 - body;
        }
        top = top.min(rows.len().saturating_sub(body));
        let out = screen.output();
        queue!(out, Clear(ClearType::All))?;
        if choose_language {
            let name = match language {
                Language::Japanese => "日本語",
                Language::English => "English",
            };
            let selector = format!(
                "{}  [ {name} ]  {}",
                setup_message(language, "language"),
                setup_message(language, "switch-language")
            );
            queue!(out, MoveTo(0, 0), Print(clip(&selector, width)))?;
        }
        if header > u16::from(choose_language) {
            queue!(
                out,
                MoveTo(0, header - 1),
                Print(clip(&setup_message(language, "choose"), width))
            )?;
        }
        for (row, (index, indent, key)) in rows.iter().skip(top).take(body).enumerate() {
            let label = setup_message(language, key);
            let line = match index {
                Some(index) => {
                    let cursor = if *index == focus { ">" } else { " " };
                    let mark = if selected[*index] { "x" } else { " " };
                    format!("{cursor} {indent}[{mark}] {label}")
                }
                None => label,
            };
            queue!(
                out,
                MoveTo(0, header + row as u16),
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
                (KeyCode::Down, _) => focus = (focus + 1).min(selected.len().saturating_sub(1)),
                (KeyCode::Tab | KeyCode::Left | KeyCode::Right, _) if choose_language => {
                    language = match language {
                        Language::English => Language::Japanese,
                        Language::Japanese => Language::English,
                    };
                }
                (KeyCode::Char(' '), _) if key.kind == KeyEventKind::Press => {
                    if let Some(checked) = selected.get_mut(focus) {
                        *checked = !*checked;
                    }
                }
                (KeyCode::Enter, _) => return Ok(Some((selected, language))),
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
