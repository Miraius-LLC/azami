use std::{
    io::{self, IsTerminal as _, Write},
    path::Path,
};

use azami_cli::Language;
use azami_i18n::Catalog;
use azami_message::formation as notice;
use azami_plugin_herdr::picker::Activity;
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyEventKind, KeyModifiers},
    queue,
    style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor},
    terminal::{self, Clear, ClearType},
};
use unicode_width::UnicodeWidthChar;

use super::{Closure, Edit, Outcome, PaneState, Popup, Tab, label};
use crate::{
    brand_logo::{Background, Layout, Logo, Style, Surface},
    terminal_screen::{Screen, clip, plain, wrap},
};

const PICKER_LOGO: Logo = Logo::new(Layout::Horizontal, Surface::Picker);

pub(super) async fn run(
    popup: &mut Popup,
    catalog: &Catalog,
    language: Language,
) -> io::Result<()> {
    let mut screen = Screen::open(io::stdout())?;
    let style = Style::detect(io::stdout().is_terminal(), Background::Terminal);
    'redraw: loop {
        let (width, height) = terminal::size()?;
        draw(
            screen.output(),
            popup,
            catalog,
            language,
            width,
            height,
            style,
        )?;
        while popup.pane_load.is_some() || popup.team_load.is_some() {
            if event::poll(std::time::Duration::from_millis(1))? {
                break;
            }
            tokio::select! {
                read = poll_read(&mut popup.pane_load) => {
                    popup.finish_panes(read);
                    continue 'redraw;
                }
                read = poll_read(&mut popup.team_load) => {
                    popup.finish_teams(read);
                    continue 'redraw;
                }
                () = tokio::time::sleep(std::time::Duration::from_millis(35)) => {}
            }
        }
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
                && (popup.review.is_some() || popup.addition.is_some() || popup.closure.is_some())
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

async fn poll_read<T>(
    read: &mut Option<std::pin::Pin<Box<dyn std::future::Future<Output = T>>>>,
) -> T {
    match read {
        Some(read) => read.await,
        None => std::future::pending().await,
    }
}

fn body_height(height: u16, extra_header_rows: u16) -> usize {
    usize::from(height.saturating_sub(10 + extra_header_rows))
}

fn review_fits(popup: &Popup, width: u16, height: u16, extra_header_rows: u16) -> bool {
    const MIN_REVIEW_WIDTH: u16 = 40;
    popup.tab != Tab::Picker
        || (popup.addition.as_ref().is_none_or(|addition| {
            width >= MIN_REVIEW_WIDTH
                && addition.rows.len() + 2 <= body_height(height, extra_header_rows)
        }) && popup.review.as_ref().is_none_or(|intent| {
            width >= MIN_REVIEW_WIDTH
                && intent.formation.roles.len() + intent.seats.len()
                    <= body_height(height, extra_header_rows).saturating_sub(2)
        }) && popup.closure.as_ref().is_none_or(|closure| {
            !matches!(closure, Closure::Review(review) if review.can_close())
                || (width >= MIN_REVIEW_WIDTH && body_height(height, extra_header_rows) >= 9)
        }))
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
    let settings_lines = (popup.tab == Tab::Settings).then(|| {
        settings(popup, &t, language)
            .into_iter()
            .flat_map(|line| wrap(&line, available))
            .collect::<Vec<_>>()
    });
    let title_rows = if body_height(height, extra) >= MIN_BODY_ROWS_WITH_MARK
        && settings_lines
            .as_ref()
            .is_none_or(|lines| lines.len() <= usize::from(height.saturating_sub(7 + extra)))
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
    let draft_controls = (popup.tab == Tab::Picker
        && popup.edit.is_none()
        && popup.review.is_none()
        && popup.outcome.is_none()
        && popup.closure.is_none()
        && popup.addition_result.is_none())
    .then(|| t(picker_controls(popup)));
    let control_rows = draft_controls.as_deref().map_or(2, |help| {
        wrap(help, available)
            .len()
            .min(usize::from(height.saturating_sub(6)))
            .max(2)
    });
    let controls_start = height.saturating_sub(control_rows as u16 + 1);
    let body_height = if popup.tab == Tab::Settings {
        usize::from(height.saturating_sub(7 + extra))
    } else {
        body_height(height, extra).saturating_sub(control_rows - 2)
    };
    let mut colors = Vec::new();
    let (content, controls) = match popup.tab {
        Tab::Picker => picker(popup, &t, body_height, available, &mut colors),
        Tab::Teams => teams(popup, &t, body_height),
        Tab::Settings => (
            settings_lines.unwrap_or_default(),
            t("herdr-picker-tabs-help"),
        ),
    };
    for (index, line) in content.into_iter().take(body_height).enumerate() {
        let text = clip(&line, available);
        queue!(output, MoveTo(margin, 4 + extra + index as u16))?;
        if let Some((_, color)) = colors.iter().find(|(row, _)| *row == index) {
            queue!(output, SetForegroundColor(*color), Print(text), ResetColor)?;
        } else {
            queue!(output, Print(text))?;
        }
    }
    let pane_message = if popup.tab == Tab::Picker && popup.closure.is_none() {
        match &popup.outcome {
            Some(Outcome::Created { .. }) => None,
            Some(Outcome::Unknown(_)) => None,
            None => popup.pane_message,
        }
    } else {
        None
    };
    if let Some(message) = popup
        .message
        .filter(|_| popup.closure.is_none())
        .or(pane_message)
    {
        let lines = wrap(&t(message), available);
        for (row, text) in lines.iter().take(3).enumerate() {
            queue!(
                output,
                MoveTo(margin, controls_start.saturating_sub(3) + row as u16),
                SetForegroundColor(Color::Yellow),
                Print(text),
                ResetColor
            )?;
        }
    }
    for (row, text) in wrap(&controls, available)
        .iter()
        .take(control_rows)
        .enumerate()
    {
        queue!(
            output,
            MoveTo(margin, controls_start + row as u16),
            SetForegroundColor(Color::Grey),
            Print(text),
            ResetColor
        )?;
    }
    output.flush()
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

fn picker(
    popup: &Popup,
    t: &impl Fn(&str) -> String,
    height: usize,
    width: u16,
    colors: &mut Vec<(usize, Color)>,
) -> (Vec<String>, String) {
    if let Some(closure) = &popup.closure {
        let mut lines = Vec::new();
        let controls = match closure {
            Closure::Review(review) => {
                let status = &review.status;
                lines.push(t("herdr-picker-close-review"));
                lines.push(format!(
                    "{}  {}",
                    t("herdr-picker-name"),
                    status.team_name.as_deref().unwrap_or(&status.run_id)
                ));
                lines.push(format!(
                    "{}  {}",
                    t("herdr-picker-close-seats"),
                    status.seated_roles
                ));
                lines.push(t("herdr-picker-close-keeps-windows"));
                let controls = if review.can_close() {
                    lines.push(t("herdr-picker-close-announce"));
                    "herdr-picker-close-confirm-help"
                } else {
                    let overview = status
                        .member_overview
                        .as_option()
                        .expect("complete closure review");
                    let working = overview
                        .members
                        .iter()
                        .filter(|member| !member.open_tasks.is_empty())
                        .count();
                    lines.push(format!(
                        "{}  {}",
                        t("herdr-picker-close-open-members"),
                        working
                    ));
                    lines.push(format!(
                        "{}  {}",
                        t("herdr-picker-close-open-tasks"),
                        status.open_assignments
                    ));
                    if let Some(delivery) = &status.close_unresolved_input {
                        lines.push(t("herdr-picker-close-input"));
                        lines.push(delivery.clone());
                    }
                    for member in &overview.members {
                        for task in &member.open_tasks {
                            let summary = task.summary.as_deref().unwrap_or_default();
                            let state = t(if task.has_result {
                                "herdr-picker-close-result-open"
                            } else {
                                "herdr-picker-close-task-open"
                            });
                            lines.push(format!("{}  {}  ·  {state}", member.role_id, summary));
                        }
                    }
                    if status.open_assignments != 0 {
                        lines.push(t("herdr-picker-close-cancel-task"));
                    }
                    "herdr-picker-close-refresh-help"
                };
                if let Some(roles) = &review.previous_correction {
                    lines.push(t("herdr-picker-close-seats-changed"));
                    if !roles.is_empty() {
                        lines.push(t("herdr-picker-close-correction-unconfirmed"));
                        lines.extend(roles.iter().cloned());
                    }
                }
                controls
            }
            Closure::Unavailable => {
                lines.push(t("herdr-picker-close-unavailable"));
                "herdr-picker-close-refresh-help"
            }
            Closure::Finished(reported, roles) => {
                lines.push(t("herdr-picker-close-finished"));
                lines.push(t("herdr-picker-close-keeps-windows"));
                if reported == &Some(false) {
                    lines.push(t("herdr-picker-close-notice-replayed"));
                } else if reported.is_none() {
                    lines.push(t("herdr-picker-close-notice-unsupported"));
                } else if !roles.is_empty() {
                    lines.push(t("herdr-picker-close-unconfirmed"));
                    lines.extend(roles.iter().cloned());
                }
                "herdr-picker-close-back-help"
            }
            Closure::Refused(reason, roles) => {
                lines.push(t("herdr-picker-close-refused"));
                if *reason != "herdr-picker-close-refused" {
                    lines.push(t(reason));
                }
                if !roles.is_empty() {
                    lines.push(t("herdr-picker-close-correction-unconfirmed"));
                    lines.extend(roles.iter().cloned());
                }
                "herdr-picker-close-refresh-help"
            }
            Closure::Unknown(command) => {
                lines.push(t("herdr-picker-close-unknown"));
                lines.push(command.clone());
                "herdr-picker-close-back-help"
            }
        };
        let lines = lines
            .into_iter()
            .flat_map(|line| wrap(&line, width))
            .collect();
        return (
            review_window(lines, popup.review_scroll, height),
            t(controls),
        );
    }
    if let Some(outcome) = &popup.outcome {
        return match outcome {
            Outcome::Created { result, .. } => (
                vec![
                    t("herdr-picker-created"),
                    format!("{}  {}", t("herdr-picker-name"), result.team_name),
                    t("herdr-picker-team-id"),
                    result.run_id.clone(),
                    t(notice_status(result.formation_notice_status.as_deref())),
                ],
                t("herdr-picker-notice-result-help"),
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
            Edit::NewRole => "herdr-picker-add-role",
        };
        return (
            vec![t(field), format!("› {}▏", edit.value)],
            t("herdr-picker-edit-help"),
        );
    }
    if let Some((_, status)) = &popup.addition_result {
        return (
            vec![
                t("herdr-picker-add-committed"),
                t(notice_status(status.as_deref())),
            ],
            t("herdr-picker-notice-result-help"),
        );
    }
    if let Some(addition) = &popup.addition {
        let mut lines = vec![t("herdr-picker-add-review")];
        lines.extend(
            addition
                .rows
                .iter()
                .map(|(_, role, pane, _)| format!("{role}  →  {pane}")),
        );
        if let Some(seat) = popup.seats.get(popup.team_index) {
            let rows = addition
                .rows
                .iter()
                .map(|(member, role, window, activity_value)| notice::Seat {
                    member,
                    role,
                    window: Some(window),
                    activity: activity(*activity_value),
                })
                .collect::<Vec<_>>();
            let recorded = popup
                .team
                .as_ref()
                .and_then(|team| team.status.communication_tag.as_deref());
            let rendered = crate::formation_copy::coordinator(
                notice::language(recorded, popup.language.tag()),
                seat.team_name.as_deref().unwrap_or("—"),
                &seat.role,
                &rows,
                true,
            );
            if let Some(rendered) = rendered {
                append_preview(&mut lines, rendered, t, width);
            }
        }
        return (
            review_window(lines, popup.review_scroll, height),
            t(if addition.attempted {
                "herdr-picker-add-retry-help"
            } else {
                "herdr-picker-add-review-help"
            }),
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
        let rows = intent
            .seats
            .iter()
            .map(|seat| {
                let target = popup
                    .panes
                    .iter()
                    .find(|pane| pane.binding.as_ref() == Some(&seat.binding));
                notice::Seat {
                    member: &seat.member,
                    role: &seat.role,
                    window: target.map(|pane| pane.label.as_str()),
                    activity: target
                        .map_or(notice::Activity::Unknown, |pane| activity(pane.activity)),
                }
            })
            .collect::<Vec<_>>();
        let rendered = crate::formation_copy::coordinator(
            &intent.communication,
            &intent.name,
            &intent.formation.coordinator.0,
            &rows,
            false,
        );
        if let Some(rendered) = rendered {
            append_preview(&mut lines, rendered, t, width);
        }
        return (
            review_window(lines, popup.review_scroll, height),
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
        .map_or(path, |directory| path.trim_prefix(directory))
        .to_string_lossy();
    let mut lines = vec![t(popup.place.key())];
    if popup.seats.is_empty() {
        if height >= 3 {
            lines.push(format!(
                "{}  {}",
                t("herdr-picker-file"),
                if popup.draft.path.is_empty() {
                    "—"
                } else {
                    &displayed_path
                }
            ));
        }
        if height >= 4 {
            lines.push(format!(
                "{}  {}",
                t("herdr-picker-name"),
                if popup.draft.name.is_empty() {
                    "—"
                } else {
                    &popup.draft.name
                }
            ));
        }
        if height >= 10
            && let Some(formation) = &popup.draft.formation
        {
            let roles = formation
                .roles
                .iter()
                .map(|role| {
                    if role.id == formation.coordinator {
                        format!("{} ({})", role.id.0, t("herdr-picker-coordinator"))
                    } else {
                        role.id.0.clone()
                    }
                })
                .collect::<Vec<_>>();
            lines.push(format!(
                "{}  {}",
                t("herdr-picker-roles"),
                roles.join(" · ")
            ));
        }
    } else {
        lines.extend(popup.seats.get(popup.team_index).into_iter().map(|seat| {
            format!(
                "{} {}  ·  {}",
                t("herdr-picker-seat-team"),
                seat.team_name.as_deref().unwrap_or("—"),
                seat.role,
            )
        }));
    }

    let visible: Vec<_> = popup.visible().collect();
    if visible.is_empty() {
        if popup.pane_message.is_none() {
            lines.push(t("herdr-picker-no-panes"));
        }
    } else {
        let limit = height.saturating_sub(lines.len());
        let focus = visible
            .iter()
            .position(|(index, _)| *index == popup.draft.focus)
            .unwrap_or_default();
        let mut start = focus;
        let mut needed = 1 + usize::from(visible[focus].1.group.is_some());
        while start > 0 {
            let extra = 1 + usize::from(
                visible[start - 1].1.group.as_ref().map(|(id, _)| id)
                    != visible[start].1.group.as_ref().map(|(id, _)| id),
            );
            if needed + extra > limit {
                break;
            }
            needed += extra;
            start -= 1;
        }
        let mut group = None;
        for &(index, pane) in &visible[start..] {
            if lines.len() >= height {
                break;
            }
            if let Some((id, name)) = &pane.group
                && group != Some(id)
            {
                if height - lines.len() > 1 {
                    lines.push(if name.is_empty() {
                        t("herdr-picker-untitled-tab")
                    } else {
                        plain(name)
                    });
                }
                group = Some(id);
            }
            let (activity, color) = match pane.activity {
                Activity::Idle => ("herdr-picker-activity-idle", Color::Green),
                Activity::Working => ("herdr-picker-activity-working", Color::Blue),
                Activity::Blocked => ("herdr-picker-activity-blocked", Color::Yellow),
                Activity::Unknown => ("herdr-picker-activity-unknown", Color::Grey),
            };
            let state = match pane.state {
                PaneState::Ready => "herdr-picker-ready",
                PaneState::Pending => "herdr-picker-identity-pending",
                PaneState::Stale => "herdr-picker-stale",
                PaneState::Unavailable => "herdr-picker-unavailable",
                PaneState::SessionChanged => "herdr-picker-session-changed",
                PaneState::RepoUnverified => "herdr-picker-repo-unverified",
            };
            let role = pane
                .binding
                .as_ref()
                .and_then(|binding| popup.draft.choice(binding))
                .and_then(|role| popup.draft.formation.as_ref()?.roles.get(role));
            let picked = popup.team.as_ref().and_then(|team| {
                pane.binding
                    .as_ref()
                    .and_then(|binding| team.selected(binding))
            });
            let member = popup.team.as_ref().and_then(|team| {
                team.status
                    .member_overview
                    .as_option()?
                    .members
                    .iter()
                    .find(|member| {
                        member.seat.as_option().is_some_and(|seat| {
                            seat.node_id == pane.node && seat.pane_id == pane.id
                        })
                    })
            });
            let seat = if let Some(role) = picked {
                format!("{} {role}", t("herdr-picker-add-planned"))
            } else if let Some(member) = member {
                member.role_id.clone()
            } else if let Some(role) = role {
                role.id.0.clone()
            } else if pane.source && !popup.seats.is_empty() {
                popup
                    .seats
                    .iter()
                    .map(|seat| seat.role.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                t(state)
            };
            let name = if pane.label.is_empty() {
                "—".to_owned()
            } else {
                plain(&pane.label)
            };
            colors.push((lines.len(), color));
            lines.push(format!(
                "{} {}  ·  {}{}  ·  {}",
                if index == popup.draft.focus {
                    "›"
                } else {
                    " "
                },
                t(activity),
                name,
                if pane.source {
                    format!(" ({})", t("herdr-picker-source-pane"))
                } else {
                    String::new()
                },
                seat,
            ));
        }
    }
    if lines.len() < height
        && let Some(pane) = popup.panes.get(popup.draft.focus)
    {
        match pane.state {
            PaneState::Pending => lines.push(t("herdr-picker-pending-help")),
            PaneState::Stale => lines.push(t("herdr-picker-stale-help")),
            PaneState::Unavailable if popup.seats.is_empty() => {
                lines.push(t("herdr-picker-unavailable-help"))
            }
            PaneState::SessionChanged => lines.push(t("herdr-picker-session-changed-help")),
            PaneState::RepoUnverified => lines.push(t("herdr-picker-repo-unverified-help")),
            _ => {}
        }
    }
    (lines, t(picker_controls(popup)))
}

fn notice_status(status: Option<&str>) -> &'static str {
    match status {
        Some("received" | "turn_started") => "herdr-picker-notice-received",
        Some("pending" | "unknown" | "input_unknown") | None => "herdr-picker-notice-pending",
        _ => "herdr-picker-notice-unavailable",
    }
}

fn activity(value: Activity) -> notice::Activity {
    match value {
        Activity::Idle => notice::Activity::Idle,
        Activity::Working => notice::Activity::Working,
        Activity::Blocked => notice::Activity::Blocked,
        Activity::Unknown => notice::Activity::Unknown,
    }
}

fn append_preview(
    lines: &mut Vec<String>,
    rendered: String,
    t: &impl Fn(&str) -> String,
    width: u16,
) {
    lines.push(String::new());
    lines.push(t("herdr-picker-notice-preview"));
    lines.extend(rendered.lines().flat_map(|line| wrap(line, width)));
}

fn review_window(lines: Vec<String>, scroll: usize, height: usize) -> Vec<String> {
    let offset = scroll.min(lines.len().saturating_sub(height));
    lines.into_iter().skip(offset).collect()
}

fn picker_controls(popup: &Popup) -> &'static str {
    if popup.seats.is_empty() {
        "herdr-picker-draft-help"
    } else if popup.team.as_ref().is_some_and(super::seats::Team::can_add) {
        "herdr-picker-add-help"
    } else if popup
        .team
        .as_ref()
        .is_some_and(super::seats::Team::is_coordinator)
    {
        "herdr-picker-close-only-help"
    } else if popup.seats.len() > 1 {
        "herdr-picker-seated-teams-help"
    } else {
        "herdr-picker-seated-help"
    }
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
