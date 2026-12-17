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
    language: Language,
) -> io::Result<Option<Vec<bool>>> {
    let mut screen = Screen::open(io::stderr())?;
    let mut selected = vec![true; components.len()];
    let mut focus = 0;
    let mut top = 0;
    let mut rows = Vec::new();
    let mut previous_group = None;
    for (index, component) in components.iter().enumerate() {
        let (group, label) = match component {
            Component::Skills(agent) => {
                (Some(agent_group(*agent)), setup_message(language, "skills"))
            }
            Component::Hooks(agent) => {
                (Some(agent_group(*agent)), setup_message(language, "hooks"))
            }
            Component::HerdrPlugin => (Some("plugins"), setup_message(language, "herdr-enable")),
            Component::WorkerService => (None, setup_message(language, "autostart")),
        };
        if let Some(group) = group.filter(|group| Some(*group) != previous_group) {
            rows.push((None, "", setup_message(language, group)));
        }
        rows.push((Some(index), if group.is_some() { "  " } else { "" }, label));
        previous_group = group;
    }

    loop {
        let size = rustix::termios::tcgetwinsize(io::stderr())?;
        let width = size.ws_col;
        let height = size.ws_row;
        let body = usize::from(height.saturating_sub(2).max(1));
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
        if height > 1 {
            queue!(
                out,
                MoveTo(0, 0),
                Print(clip(&setup_message(language, "choose"), width))
            )?;
        }
        for (row, (index, indent, label)) in rows.iter().skip(top).take(body).enumerate() {
            let line = match index {
                Some(index) => {
                    let cursor = if *index == focus { ">" } else { " " };
                    let mark = if selected[*index] { "x" } else { " " };
                    format!("{cursor} {indent}[{mark}] {label}")
                }
                None => label.clone(),
            };
            queue!(
                out,
                MoveTo(0, u16::from(height > 1) + row as u16),
                Print(clip(&line, width))
            )?;
        }
        if height > 2 {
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
                (KeyCode::Down, _) => focus = (focus + 1).min(selected.len() - 1),
                (KeyCode::Char(' '), _) if key.kind == KeyEventKind::Press => {
                    selected[focus] = !selected[focus]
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
