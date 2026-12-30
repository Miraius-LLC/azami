use std::{
    io::{self, IsTerminal as _, Write},
    time::Duration,
};

use azami_cli::{Language, setup_message, skills::Agent};
use azami_plugin::input_closed;
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::{Attribute, Print, SetAttribute},
    terminal::{Clear, ClearType},
};
use unicode_width::UnicodeWidthChar;

use super::{
    Component, Step, antigravity_setting_label,
    preferences::{self, Preference},
};
use crate::{
    brand_logo::{Background, Logo, Style},
    terminal_screen::{Screen, clip, wrap},
};

const SETUP_LOGO: Logo = Logo::new(include_str!(
    "../../../../assets/brand/terminal-horizontal-setup.txt"
));

enum Row {
    Gap,
    Preference(usize),
    Unavailable(usize),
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
            Self::Gap | Self::Heading(_) | Self::Unavailable(_) => None,
            Self::Component { index, .. } => Some(preference_count + index),
        }
    }
}

pub(super) fn select(
    steps: &[Step],
    preferences: &mut [Preference],
    initial_language: Language,
) -> io::Result<Option<Vec<bool>>> {
    let mut screen = Screen::open(io::stderr())?;
    let style = Style::detect(io::stderr().is_terminal(), Background::Terminal);
    let mut selected = steps
        .iter()
        .map(Step::initially_selected)
        .collect::<Vec<_>>();
    let mut focus = if steps.is_empty() {
        0
    } else {
        preferences.len()
    };
    let mut top = 0;
    let mut rows = Vec::new();
    rows.extend((0..preferences.len()).map(Row::Preference));
    if !steps.is_empty() {
        if !preferences.is_empty() {
            rows.push(Row::Gap);
        }
        rows.push(Row::Heading("choose"));
    }
    let mut previous_group = None;
    for (index, step) in steps.iter().enumerate() {
        let (group, label) = match &step.component {
            Component::Skills(agent) => (Some(agent_group(*agent)), "skills"),
            Component::Hooks(agent) => (
                Some(agent.skill_agent().map_or("group-agy", agent_group)),
                "hooks",
            ),
            Component::Antigravity(setting) => {
                (Some("group-agy"), antigravity_setting_label(*setting))
            }
            Component::Plugin => (Some("plugins"), "plugin"),
            Component::WorkerService => (None, "autostart"),
        };
        if group != previous_group && index > 0 {
            rows.push(Row::Gap);
        }
        if let Some(group) = group.filter(|group| Some(*group) != previous_group) {
            rows.push(Row::Heading(group));
        }
        rows.push(Row::Component {
            index,
            indent: if group.is_some() { "  " } else { "" },
            label,
        });
        if !step.available() {
            rows.push(Row::Unavailable(index));
        }
        previous_group = group;
    }

    loop {
        let size = rustix::termios::tcgetwinsize(io::stderr())?;
        let width = size.ws_col;
        let height = size.ws_row;
        let language = preferences::display_language(preferences, initial_language);
        let controls = footer(
            &setup_message(language, "controls"),
            width,
            height.saturating_sub(1),
        );
        let available = usize::from(height).saturating_sub(controls.len());
        // Keep room for the language choice and the first checklist item.
        let logo_rows = available.saturating_sub(5).max(usize::from(available > 1));
        let logo = SETUP_LOGO.render(usize::from(width), logo_rows, style);
        let body = available.saturating_sub(logo.len()).max(1);
        let mut lines = Vec::new();
        let mut current_row = 0;
        let mut focus_height = 1;
        for row in &rows {
            if row.focus(preferences.len()) == Some(focus) {
                current_row = lines.len();
            }
            let line = match *row {
                Row::Gap => String::new(),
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
                Row::Unavailable(index) => {
                    let explanation = steps[index].reason(language).unwrap_or_default();
                    format!("      {explanation}")
                }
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
                    let name = if steps[index].component.is_plugin() {
                        steps[index].review_label(language)
                    } else {
                        setup_message(language, label)
                    };
                    if !steps[index].available() {
                        format!(
                            "{cursor} {indent}[-] {name}: {}",
                            setup_message(language, steps[index].outcome.key())
                        )
                    } else {
                        let mark = if selected[index] { "x" } else { " " };
                        format!("{cursor} {indent}[{mark}] {name}")
                    }
                }
            };
            let bold = matches!(row, Row::Heading(_));
            if let Row::Unavailable(index) = row {
                let explanation = fit_lines(&line, width);
                if preferences.len() + index == focus {
                    focus_height += explanation.len();
                }
                lines.extend(explanation.into_iter().map(|line| (line, bold)));
            } else {
                lines.push((clip(&line, width), bold));
            }
        }
        let focus_end = current_row + focus_height.min(body);
        if current_row < top {
            top = current_row;
        } else if focus_end > top + body {
            top = focus_end - body;
        }
        top = top.min(lines.len().saturating_sub(body));
        let out = screen.output();
        queue!(out, Clear(ClearType::All))?;
        for (row, line) in logo.iter().enumerate() {
            queue!(out, MoveTo(0, row as u16), Print(line))?;
        }
        for (row, (line, bold)) in lines.iter().skip(top).take(body).enumerate() {
            queue!(out, MoveTo(0, (logo.len() + row) as u16))?;
            if *bold {
                queue!(
                    out,
                    SetAttribute(Attribute::Bold),
                    Print(line),
                    SetAttribute(Attribute::Reset)
                )?;
            } else {
                queue!(out, Print(line))?;
            }
        }
        draw_footer(out, height, &controls)?;
        out.flush()?;
        if let Event::Key(key) = read_event()?
            && key.kind != KeyEventKind::Release
        {
            if cancelled(key.code, key.modifiers) {
                return Ok(None);
            }
            match (key.code, key.modifiers) {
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
                        .filter(|&index| steps.get(index).is_some_and(Step::available))
                        .and_then(|index| selected.get_mut(index))
                    {
                        checked.toggle();
                    }
                }
                (KeyCode::Enter, _) if key.kind == KeyEventKind::Press => {
                    match review(screen.output(), steps, &selected, preferences, language)? {
                        ReviewAction::Confirm => return Ok(Some(selected)),
                        ReviewAction::Cancel => return Ok(None),
                        ReviewAction::Edit => {}
                    }
                }
                _ => {}
            }
        }
    }
}

fn read_event() -> io::Result<Event> {
    loop {
        if input_closed(io::stdin())? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        // Crossterm does not report a disconnected PTY as a key event.
        // Its poll-based backend honors the timeout even after the PTY closes.
        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let event = event::read()?;
        if matches!(event, Event::Key(key)
            if key.code == KeyCode::Char('d')
                && key.modifiers.contains(KeyModifiers::CONTROL)
                && key.kind != KeyEventKind::Release)
        {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        return Ok(event);
    }
}

fn cancelled(code: KeyCode, modifiers: KeyModifiers) -> bool {
    code == KeyCode::Esc
        || (code == KeyCode::Char('c') && modifiers.contains(KeyModifiers::CONTROL))
}

enum ReviewAction {
    Confirm,
    Cancel,
    Edit,
}

fn review(
    output: &mut impl Write,
    steps: &[Step],
    selected: &[bool],
    preferences: &[Preference],
    language: Language,
) -> io::Result<ReviewAction> {
    let text = |key| setup_message(language, key);
    let mut rows = vec![text("review-install")];
    let mut plugins = Vec::new();
    let mut has_plugins = false;
    for (step, &checked) in steps.iter().zip(selected) {
        if step.component.is_plugin() {
            has_plugins |= step.available();
            if checked {
                plugins.push(format!("  {}", step.review_label(language)));
            }
        } else if checked {
            rows.push(format!("  {}", step.review_label(language)));
        }
    }
    if rows.len() == 1 {
        rows.push(format!("  {}", text("review-none")));
    }
    rows.push(String::new());
    let config_heading = rows.len();
    rows.push(text("review-config"));
    rows.extend(
        preferences
            .iter()
            .filter(|preference| preference.changed())
            .map(|preference| format!("  {}: {}", text(preference.label()), preference.value())),
    );
    if rows.len() == config_heading + 1 {
        rows.push(format!("  {}", text("review-none")));
    } else if let Ok(value) = std::env::var("AZAMI_LANG")
        && !value.trim().is_empty()
        && Language::from_locale(&value).unwrap_or_default() != language
    {
        rows.push(text("review-language-override"));
    }
    let (title, controls) = if has_plugins {
        ("Azami".into(), text("review-continue"))
    } else {
        (text("review-title"), text("review-controls"))
    };
    let first = review_page(output, &rows, &title, &controls, language)?;
    if !has_plugins || !matches!(first, ReviewAction::Confirm) {
        return Ok(first);
    }
    if plugins.is_empty() {
        plugins.push(format!("  {}", text("review-none")));
    }
    review_page(
        output,
        &plugins,
        &text("plugins"),
        &text("review-controls"),
        language,
    )
}

fn review_page(
    output: &mut impl Write,
    rows: &[String],
    title: &str,
    controls_text: &str,
    language: Language,
) -> io::Result<ReviewAction> {
    let minimum_width = rows
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(controls_text))
        .flat_map(|line| line.chars())
        .filter_map(UnicodeWidthChar::width)
        .max()
        .unwrap_or(1);
    let mut top = 0usize;
    loop {
        let size = rustix::termios::tcgetwinsize(io::stderr())?;
        let height = size.ws_row;
        let controls = fit_lines(controls_text, size.ws_col);
        let available = height.saturating_sub(controls.len() as u16);
        // Reserve a section heading and at least one item before allowing Apply.
        let ready = usize::from(size.ws_col) >= minimum_width && available >= 2;
        let header = u16::from(available > 2);
        let body = usize::from(available.saturating_sub(header));
        let lines = rows
            .iter()
            .flat_map(|line| fit_lines(line, size.ws_col))
            .collect::<Vec<_>>();
        let bottom = lines.len().saturating_sub(body);
        top = top.min(bottom);
        queue!(output, Clear(ClearType::All))?;
        if header != 0 {
            queue!(
                output,
                MoveTo(0, 0),
                SetAttribute(Attribute::Bold),
                Print(clip(title, size.ws_col)),
                SetAttribute(Attribute::Reset)
            )?;
        }
        if ready {
            for (row, line) in lines.iter().skip(top).take(body).enumerate() {
                queue!(output, MoveTo(0, header + row as u16), Print(line))?;
            }
            draw_footer(output, height, &controls)?;
        } else {
            for (row, line) in fit_lines(&setup_message(language, "review-resize"), size.ws_col)
                .iter()
                .take(usize::from(height))
                .enumerate()
            {
                queue!(output, MoveTo(0, row as u16), Print(line))?;
            }
        }
        output.flush()?;
        if let Event::Key(key) = read_event()?
            && key.kind != KeyEventKind::Release
        {
            if cancelled(key.code, key.modifiers) {
                return Ok(ReviewAction::Cancel);
            }
            match key.code {
                KeyCode::Up => top = top.saturating_sub(1),
                KeyCode::Down => top = (top + 1).min(bottom),
                KeyCode::Enter if key.kind == KeyEventKind::Press && ready => {
                    let current = rustix::termios::tcgetwinsize(io::stderr())?;
                    if (current.ws_row, current.ws_col) == (size.ws_row, size.ws_col) {
                        return Ok(ReviewAction::Confirm);
                    }
                }
                KeyCode::Backspace => return Ok(ReviewAction::Edit),
                _ => {}
            }
        }
    }
}

fn fit_lines(text: &str, width: u16) -> Vec<String> {
    let clipped = clip(text, width);
    if clipped == text {
        vec![clipped]
    } else {
        wrap(text, width)
    }
}

fn footer(text: &str, width: u16, available_rows: u16) -> Vec<String> {
    let mut lines = fit_lines(text, width);
    lines.truncate(usize::from(available_rows));
    lines
}

fn draw_footer(output: &mut impl Write, height: u16, lines: &[String]) -> io::Result<()> {
    let start = height.saturating_sub(lines.len() as u16);
    for (row, line) in lines.iter().enumerate() {
        queue!(output, MoveTo(0, start + row as u16), Print(line))?;
    }
    Ok(())
}

fn agent_group(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "group-claude",
        Agent::Codex => "group-codex",
    }
}
