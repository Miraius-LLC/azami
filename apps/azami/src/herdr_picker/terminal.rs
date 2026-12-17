use std::{
    io::{self, IsTerminal as _, Write},
    path::Path,
};

use azami_cli::Language;
use azami_i18n::Catalog;
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use unicode_width::UnicodeWidthChar;

use super::{Edit, Outcome, PaneState, Popup, Tab, label};
use crate::brand_logo::{Background, Layout, Logo, Style, Surface};

const PICKER_LOGO: Logo = Logo::new(Layout::Horizontal, Surface::Picker);

struct Screen;

impl Screen {
    fn open() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Self;
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        Ok(screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

pub(super) async fn run(
    popup: &mut Popup,
    catalog: &Catalog,
    language: Language,
) -> io::Result<()> {
    let _screen = Screen::open()?;
    let style = Style::detect(io::stdout().is_terminal(), Background::Terminal);
    loop {
        let (width, height) = terminal::size()?;
        draw(
            &mut io::stdout().lock(),
            popup,
            catalog,
            language,
            width,
            height,
            style,
        )?;
        if let Event::Key(key) = event::read()? {
            if matches!(key.kind, KeyEventKind::Release) {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                if key.code == event::KeyCode::Char('c') {
                    return Ok(());
                }
                continue;
            }
            if popup.tab == Tab::Picker
                && popup.review.is_some()
                && matches!(key.code, event::KeyCode::Char('c' | 'C'))
                && ({
                    let (current_width, current_height) = terminal::size()?;
                    !review_fits(popup, width, height, 0)
                        || !review_fits(popup, current_width, current_height, 0)
                })
            {
                continue;
            }
            if !popup.key(key.code).await {
                return Ok(());
            }
        }
    }
}

fn plain(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '�'
            } else {
                character
            }
        })
        .collect()
}

fn clip(value: &str, max: u16) -> String {
    let mut columns = 0;
    plain(value)
        .chars()
        .take_while(|character| {
            columns += character.width().unwrap_or(0);
            columns <= usize::from(max)
        })
        .collect()
}

fn body_height(height: u16, extra_header_rows: u16) -> usize {
    usize::from(height.saturating_sub(10 + extra_header_rows))
}

fn review_fits(popup: &Popup, width: u16, height: u16, extra_header_rows: u16) -> bool {
    const MIN_REVIEW_WIDTH: u16 = 40;
    popup.tab != Tab::Picker
        || popup.review.as_ref().is_none_or(|intent| {
            // The title and Team name precede one row per Role and one identity row per assignment.
            width >= MIN_REVIEW_WIDTH
                && intent.formation.roles.len() + intent.seats.len()
                    <= body_height(height, extra_header_rows).saturating_sub(2)
        })
}

pub(super) fn draw(
    output: &mut impl Write,
    popup: &Popup,
    catalog: &Catalog,
    language: Language,
    width: u16,
    height: u16,
    style: Style,
) -> io::Result<()> {
    let t = |key: &str| label(catalog, key);
    let margin = u16::from(width > 8) * 2;
    let available = width.saturating_sub(margin * 2);
    if !review_fits(popup, width, height, 0) {
        queue!(output, Clear(ClearType::All))?;
        for (row, text) in wrap(&t("herdr-picker-review-resize"), available)
            .into_iter()
            .chain(wrap(&t("herdr-picker-review-help"), available))
            .take(usize::from(height))
            .enumerate()
        {
            queue!(output, MoveTo(margin, row as u16), Print(text))?;
        }
        return output.flush();
    }
    const MIN_BODY_ROWS_WITH_MARK: usize = 8;
    let mark_rows = PICKER_LOGO.height();
    let extra = (mark_rows - 1) as u16;
    let title_rows = if body_height(height, extra) >= MIN_BODY_ROWS_WITH_MARK
        && review_fits(popup, width, height, extra)
    {
        mark_rows
    } else {
        1
    };
    let title = PICKER_LOGO.render(usize::from(available), title_rows, style);
    let extra = title.len().saturating_sub(1) as u16;
    queue!(output, Clear(ClearType::All))?;
    for (row, line) in title.iter().enumerate() {
        queue!(output, MoveTo(margin, row as u16))?;
        if title.len() == 1 {
            queue!(
                output,
                SetAttribute(Attribute::Bold),
                Print(line),
                SetAttribute(Attribute::Reset)
            )?;
        } else {
            queue!(output, Print(line))?;
        }
    }
    if height < 5 {
        return output.flush();
    }
    let mut x = margin;
    for tab in Tab::ALL {
        let text = if tab == popup.tab {
            format!("[{}]", t(tab.key()))
        } else {
            format!(" {} ", t(tab.key()))
        };
        let text = clip(&text, width.saturating_sub(x));
        queue!(
            output,
            MoveTo(x, 2 + extra),
            SetForegroundColor(if tab == popup.tab {
                Color::Cyan
            } else {
                Color::Grey
            }),
            Print(&text)
        )?;
        x = x
            .saturating_add(
                text.chars()
                    .filter_map(UnicodeWidthChar::width)
                    .sum::<usize>() as u16,
            )
            .saturating_add(2);
        if x >= width {
            break;
        }
    }
    queue!(output, ResetColor)?;
    let body_height = if popup.tab == Tab::Settings {
        usize::from(height.saturating_sub(7 + extra))
    } else {
        body_height(height, extra)
    };
    let (content, controls) = match popup.tab {
        Tab::Picker => picker(popup, &t, body_height),
        Tab::Teams => teams(popup, &t, body_height),
        Tab::Settings => (
            settings(popup, &t, language)
                .into_iter()
                .flat_map(|line| wrap(&line, available))
                .collect(),
            t("herdr-picker-tabs-help"),
        ),
    };
    for (index, line) in content.into_iter().take(body_height).enumerate() {
        let text = clip(&line, available);
        queue!(
            output,
            MoveTo(margin, 4 + extra + index as u16),
            Print(text)
        )?;
    }
    let pane_message = if popup.tab == Tab::Picker {
        match &popup.outcome {
            Some(Outcome::Created { .. }) => Some("herdr-picker-prompt-unconfirmed"),
            Some(Outcome::Unknown(_)) => None,
            None => popup.pane_message,
        }
    } else {
        None
    };
    if let Some(message) = popup.message.or(pane_message) {
        let lines = wrap(&t(message), available);
        for (row, text) in lines.iter().take(3).enumerate() {
            queue!(
                output,
                MoveTo(margin, height.saturating_sub(6) + row as u16),
                SetForegroundColor(Color::Yellow),
                Print(text),
                ResetColor
            )?;
        }
    }
    for (row, text) in wrap(&controls, available).iter().take(2).enumerate() {
        queue!(
            output,
            MoveTo(margin, height - 3 + row as u16),
            SetForegroundColor(Color::Grey),
            Print(text),
            ResetColor
        )?;
    }
    output.flush()
}

fn wrap(value: &str, width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut columns = 0;
    for word in value.split_whitespace() {
        let length: usize = word.chars().filter_map(UnicodeWidthChar::width).sum();
        if !line.is_empty() && columns + 1 + length > usize::from(width) {
            lines.push(std::mem::take(&mut line));
            columns = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            columns += 1;
        }
        for character in plain(word).chars() {
            let size = character.width().unwrap_or(0);
            if columns + size > usize::from(width) && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                columns = 0;
            }
            if size <= usize::from(width) {
                line.push(character);
                columns += size;
            }
        }
    }
    lines.push(line);
    lines
}

fn pane_identity(index: Option<usize>, node: &str, pane: &str) -> String {
    fn compact(id: &str) -> String {
        let id = plain(id);
        if id.chars().count() <= 14 {
            return id;
        }
        let prefix: String = id.chars().take(4).collect();
        let mut tail: Vec<_> = id.chars().rev().take(8).collect();
        tail.reverse();
        format!("{prefix}…{}", tail.into_iter().collect::<String>())
    }
    let row = index
        .map(|index| format!("#{}  ", index + 1))
        .unwrap_or_default();
    format!("    {row}{} / {}", compact(node), compact(pane))
}

fn picker(popup: &Popup, t: &impl Fn(&str) -> String, height: usize) -> (Vec<String>, String) {
    if let Some(outcome) = &popup.outcome {
        return match outcome {
            Outcome::Created { result, .. } => (
                vec![
                    t("herdr-picker-created"),
                    format!("{}  {}", t("herdr-picker-name"), result.team_name),
                    t("herdr-picker-team-id"),
                    result.run_id.clone(),
                ],
                t("herdr-picker-tabs-help"),
            ),
            Outcome::Unknown(pending) => (
                vec![
                    t("herdr-picker-unknown"),
                    t("herdr-picker-team-id"),
                    azami_client::start_run_id(&pending.command),
                    t("herdr-picker-unknown-next"),
                ],
                t("herdr-picker-unknown-help"),
            ),
        };
    }
    if let Some(edit) = &popup.edit {
        let field = match edit.field {
            Edit::File => "herdr-picker-file",
            Edit::Name => "herdr-picker-name",
        };
        return (
            vec![t(field), format!("› {}▏", edit.value)],
            t("herdr-picker-edit-help"),
        );
    }
    if let Some(intent) = &popup.review {
        let mut lines = vec![
            t("herdr-picker-review"),
            format!("{}  {}", t("herdr-picker-name"), intent.name),
        ];
        let mut seated = intent.seats.iter().peekable();
        for role in &intent.formation.roles {
            let Some(seat) = seated.next_if(|seat| seat.role == role.id.0) else {
                lines.push(format!(
                    "{} — {}",
                    role.id.0,
                    t("herdr-picker-review-unseated")
                ));
                continue;
            };
            let target = popup
                .panes
                .iter()
                .enumerate()
                .find(|(_, pane)| pane.binding.as_ref() == Some(&seat.binding));
            let label = target
                .map(|(_, pane)| pane.label.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("—");
            lines.push(format!("{}  →  {}", seat.role, label));
            lines.push(pane_identity(
                target.map(|(index, _)| index),
                &seat.binding.node,
                &seat.binding.pane,
            ));
        }
        return (
            lines,
            t(if popup.enrolled.is_some() {
                "herdr-picker-review-create-help"
            } else {
                "herdr-picker-review-help"
            }),
        );
    }
    let path = Path::new(&popup.draft.path);
    let displayed_path = popup
        .directory
        .as_ref()
        .and_then(|directory| path.strip_prefix(directory).ok())
        .unwrap_or(path)
        .to_string_lossy();
    let mut lines = vec![
        format!(
            "{}  {}",
            t("herdr-picker-file"),
            if popup.draft.path.is_empty() {
                "—"
            } else {
                &displayed_path
            }
        ),
        format!(
            "{}  {}",
            t("herdr-picker-name"),
            if popup.draft.name.is_empty() {
                "—"
            } else {
                &popup.draft.name
            }
        ),
    ];
    if let Some(formation) = &popup.draft.formation {
        let roles: Vec<_> = formation
            .roles
            .iter()
            .map(|role| {
                if role.id == formation.coordinator {
                    format!("{} ({})", role.id.0, t("herdr-picker-coordinator"))
                } else {
                    role.id.0.clone()
                }
            })
            .collect();
        lines.push(format!(
            "{}  {}",
            t("herdr-picker-roles"),
            roles.join(" · ")
        ));
    }
    if popup.enrolled.is_some() && popup.pane_message.is_none() {
        lines.push(t("herdr-picker-source-hint"));
    } else if let Some(workspace) = &popup.workspace {
        lines.push(format!("{}  {}", t("herdr-picker-workspace"), workspace));
    }
    lines.push(String::new());
    if popup.panes.is_empty() && popup.pane_message.is_none() {
        lines.push(t("herdr-picker-no-panes"));
    }
    let limit = height.saturating_sub(lines.len()).saturating_sub(1) / 2;
    let start = popup.draft.focus.saturating_sub(limit.saturating_sub(1));
    for (index, pane) in popup.panes.iter().enumerate().skip(start).take(limit) {
        let state = match pane.state {
            PaneState::Ready => "herdr-picker-ready",
            PaneState::Pending => "herdr-picker-identity-pending",
            PaneState::Stale => "herdr-picker-stale",
            PaneState::Unavailable => "herdr-picker-unavailable",
        };
        let role = pane
            .binding
            .as_ref()
            .and_then(|binding| popup.draft.choice(binding))
            .and_then(|role| popup.draft.formation.as_ref()?.roles.get(role));
        let role = role.map_or_else(|| t("herdr-picker-unassigned"), |role| role.id.0.clone());
        let name = if pane.label.is_empty() {
            "—"
        } else {
            &pane.label
        };
        let source = popup.enrolled.as_ref().is_some_and(|enrolled| {
            pane.binding
                .as_ref()
                .is_some_and(|binding| enrolled.is_source(binding))
        });
        lines.push(format!(
            "{} {}. {}  ·  {}  ·  {}",
            if index == popup.draft.focus {
                "›"
            } else {
                " "
            },
            index + 1,
            name,
            t(if source {
                "herdr-picker-source-pane"
            } else {
                state
            }),
            role
        ));
        lines.push(pane_identity(Some(index), &pane.node, &pane.id));
    }
    if popup.pane_message.is_none()
        && let Some(pane) = popup.panes.get(popup.draft.focus)
    {
        match pane.state {
            PaneState::Pending => lines.push(t("herdr-picker-pending-help")),
            PaneState::Stale => lines.push(t("herdr-picker-stale-help")),
            PaneState::Unavailable => lines.push(t("herdr-picker-unavailable-help")),
            PaneState::Ready => {}
        }
    }
    (lines, t("herdr-picker-draft-help"))
}

fn teams(popup: &Popup, t: &impl Fn(&str) -> String, height: usize) -> (Vec<String>, String) {
    let teams = &popup.teams;
    let mut lines = Vec::new();
    if teams.rows.is_empty() {
        lines.push(t(if teams.loaded {
            "herdr-picker-empty-teams"
        } else {
            "herdr-picker-teams-unavailable"
        }));
    }
    let capacity = if teams.detail.is_some() {
        height / 2
    } else {
        height
    };
    let start = teams.focus.saturating_sub(capacity.saturating_sub(1));
    for (index, team) in teams.rows.iter().enumerate().skip(start).take(capacity) {
        let title = team.team_name.as_deref().map_or_else(
            || team.team_id.clone(),
            |name| format!("{name}  ·  {}", team.team_id),
        );
        lines.push(format!(
            "{} {}",
            if index == teams.focus { "›" } else { " " },
            title
        ));
    }
    if let Some(detail) = &teams.detail {
        lines.push(String::new());
        if let Some(name) = &detail.team_name {
            lines.push(format!("{name}  ·  {}", detail.run_id));
        } else {
            lines.push(format!("{}  {}", t("herdr-picker-team-id"), detail.run_id));
        }
        if let Some(overview) = detail.member_overview.as_option() {
            for member in &overview.members {
                let observation = member.observation.as_option();
                let state = match observation {
                    Some(observation) if observation.continuity == "stale" => {
                        t("herdr-picker-stale")
                    }
                    Some(observation) if observation.available => observation
                        .activity
                        .clone()
                        .unwrap_or_else(|| t("herdr-picker-observed")),
                    _ => t("herdr-picker-unavailable"),
                };
                lines.push(format!(
                    "{}  ·  {}  ·  {}",
                    member.role_id, member.member_id, state
                ));
            }
        }
        for role in &detail.vacant_role_ids {
            lines.push(format!("{}  ·  {}", role, t("herdr-picker-vacant")));
        }
    }
    (lines, t("herdr-picker-teams-help"))
}

fn settings(popup: &Popup, t: &impl Fn(&str) -> String, language: Language) -> Vec<String> {
    let mut lines = Vec::new();
    if let Err(message) = &popup.client {
        lines.push(t(message));
    }
    lines.push(t("herdr-picker-settings-readonly"));
    if let Ok(settings) = &popup.settings {
        let endpoint = settings.endpoint.as_deref().unwrap_or("—");
        let source = settings
            .endpoint_source
            .as_deref()
            .unwrap_or("azami config explain");
        let language_source = settings
            .language_source
            .as_deref()
            .unwrap_or("azami config explain");
        lines.extend([
            format!("{}  {}", t("herdr-picker-endpoint"), endpoint),
            format!("{}  {}", t("herdr-picker-source"), source),
            format!(
                "{}  {}  ·  {}",
                t("herdr-picker-language"),
                t(match language {
                    Language::English => "herdr-picker-language-en",
                    Language::Japanese => "herdr-picker-language-ja",
                }),
                language_source
            ),
        ]);
        if popup.client.is_ok() {
            lines.push(format!(
                "{}  {}",
                t("herdr-picker-authority"),
                t("herdr-picker-operator")
            ));
        }
    }
    match popup.open_shortcuts.as_deref() {
        Some([]) => lines.extend([t("herdr-picker-keyless"), t("herdr-picker-binding")]),
        Some(keys) => lines.push(format!(
            "{}  {}",
            t("herdr-picker-shortcut"),
            keys.join(", ")
        )),
        None => lines.extend([
            t("herdr-picker-shortcut-unknown"),
            t("herdr-picker-keyless"),
        ]),
    }
    lines
}
