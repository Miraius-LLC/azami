use std::{
    io::{self, IsTerminal as _, Write},
    path::Path,
    time::Duration,
};

use azami_cli::Language;
use azami_i18n::{Catalog, MessageValue};
use azami_message::formation as notice;
use azami_plugin_herdr::picker::{Activity, PickerAgent};
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyEventKind, KeyModifiers},
    queue,
    style::{Attribute, Color, ContentStyle, Print, PrintStyledContent},
    terminal::{self, Clear, ClearType},
};
use unicode_width::UnicodeWidthStr;

use super::{Closure, Edit, Outcome, PaneState, Popup, Tab, label};
use crate::{
    brand_logo::{Background, Layout, Logo, Style, Surface},
    terminal_screen::{Screen, clip, input_closed, plain, wrap},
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
        loop {
            if input_closed()? {
                return Ok(());
            }
            let loading = popup.pane_load.is_some() || popup.team_load.is_some();
            if event::poll(Duration::from_millis(if loading { 1 } else { 250 }))? {
                break;
            }
            if loading {
                tokio::select! {
                    update = poll_panes(&mut popup.pane_load) => {
                        popup.update_panes(update);
                        continue 'redraw;
                    }
                    read = poll_read(&mut popup.team_load) => {
                        popup.finish_teams(read);
                        continue 'redraw;
                    }
                    () = tokio::time::sleep(Duration::from_millis(35)) => {}
                }
            }
        }
        if input_closed()? {
            return Ok(());
        }
        if let Event::Key(key) = event::read()? {
            if input_closed()? {
                return Ok(());
            }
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
                    !review_fits(popup, width, height)
                        || !review_fits(popup, current_width, current_height)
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

async fn poll_panes(load: &mut Option<super::PaneLoad>) -> super::PaneUpdate {
    match load {
        Some(load) => load.next().await,
        None => std::future::pending().await,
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

fn body_height(height: u16) -> usize {
    usize::from(height.saturating_sub(10))
}

fn review_fits(popup: &Popup, width: u16, height: u16) -> bool {
    const MIN_REVIEW_WIDTH: u16 = 40;
    popup.tab != Tab::Picker
        || (popup.addition.as_ref().is_none_or(|addition| {
            width >= MIN_REVIEW_WIDTH && addition.rows.len() + 2 <= body_height(height)
        }) && popup.review.as_ref().is_none_or(|intent| {
            width >= MIN_REVIEW_WIDTH
                && intent.formation.roles.len() + intent.seats.len()
                    <= body_height(height).saturating_sub(2)
        }) && popup.closure.as_ref().is_none_or(|closure| {
            !matches!(closure, Closure::Review(review) if review.can_close())
                || (width >= MIN_REVIEW_WIDTH && body_height(height) >= 9)
        }))
}

#[derive(Clone, Copy)]
enum Ink {
    Text,
    Muted,
    Border,
    Title,
    Accent,
    Green,
    Yellow,
    Orange,
    Blue,
    FooterKey,
    FooterLabel,
}

struct Canvas<'a, W> {
    output: &'a mut W,
    colors: u16,
    light: bool,
    selected: bool,
}

#[derive(Clone, Copy)]
struct Panel {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
}

fn cells(text: &str) -> u16 {
    u16::try_from(text.width()).unwrap_or(u16::MAX)
}

fn count_label(
    catalog: &Catalog,
    key: &str,
    count: impl std::fmt::Display,
    shown: usize,
) -> String {
    catalog
        .render(
            key,
            &[
                ("n", MessageValue::Text(&count.to_string())),
                ("shown", MessageValue::Text(&shown.to_string())),
            ],
        )
        .unwrap_or_default()
}

fn shorten(text: &str, width: u16) -> String {
    if width == 0 {
        String::new()
    } else if cells(text) > width {
        format!("{}…", clip(text, width - 1))
    } else {
        plain(text)
    }
}

impl<W: Write> Canvas<'_, W> {
    fn ink(&self, ink: Ink) -> Option<Color> {
        let (indexed, dark, light) = match ink {
            Ink::Text if self.selected => (Color::White, (234, 237, 249), (31, 42, 65)),
            Ink::Text => return None,
            Ink::Muted => (Color::Grey, (163, 174, 193), (74, 87, 109)),
            Ink::Border => (Color::DarkGrey, (104, 94, 130), (127, 139, 156)),
            Ink::Title => (Color::Magenta, (215, 166, 250), (113, 56, 162)),
            Ink::Accent => (Color::Cyan, (182, 201, 255), (6, 93, 150)),
            Ink::Green => (Color::Green, (143, 216, 180), (18, 99, 66)),
            Ink::Yellow => (Color::Yellow, (255, 210, 140), (121, 80, 0)),
            Ink::Orange => (Color::DarkYellow, (255, 193, 160), (155, 66, 29)),
            Ink::Blue => (Color::Blue, (187, 209, 255), (54, 75, 170)),
            Ink::FooterKey => (Color::AnsiValue(75), (67, 171, 229), (67, 171, 229)),
            Ink::FooterLabel => (Color::AnsiValue(145), (166, 173, 200), (166, 173, 200)),
        };
        match self.colors {
            0 => None,
            u16::MAX => {
                let (r, g, b) = if self.light { light } else { dark };
                Some(Color::Rgb { r, g, b })
            }
            _ => Some(indexed),
        }
    }

    fn text(&mut self, x: u16, y: u16, value: &str, ink: Ink, attr: Attribute) -> io::Result<()> {
        let background_color = if self.selected && self.colors > 0 {
            Some(match self.colors {
                u16::MAX if self.light => Color::Rgb {
                    r: 225,
                    g: 233,
                    b: 253,
                },
                u16::MAX => Color::Rgb {
                    r: 53,
                    g: 44,
                    b: 81,
                },
                _ => Color::DarkGrey,
            })
        } else {
            None
        };
        let style = ContentStyle {
            foreground_color: self.ink(ink),
            background_color,
            attributes: {
                let mut attrs = crossterm::style::Attributes::default();
                if attr != Attribute::Reset {
                    attrs.set(attr);
                }
                if attr == Attribute::Underlined {
                    attrs.set(Attribute::Bold);
                }
                attrs
            },
            ..Default::default()
        };
        queue!(
            self.output,
            MoveTo(x, y),
            PrintStyledContent(style.apply(value))
        )
    }

    fn badge(&mut self, x: u16, y: u16, text: &str, ink: Ink) -> io::Result<()> {
        if self.colors != u16::MAX || matches!(ink, Ink::Muted) {
            return self.text(x + 1, y, text, ink, Attribute::Bold);
        }
        let (dark, light) = match ink {
            Ink::Orange => ([71, 45, 36], [250, 223, 208]),
            Ink::Green => ([35, 61, 54], [212, 239, 223]),
            Ink::Yellow => ([73, 56, 39], [251, 235, 200]),
            Ink::Title => ([60, 45, 86], [237, 223, 249]),
            _ => ([43, 52, 91], [220, 226, 252]),
        };
        // A terminal background fills the whole cell. Alternate its tint
        // so adjacent badges also have a visible edge at single-row density.
        let [r, g, b] = if self.light { light } else { dark };
        let shade = |channel| {
            if y.is_multiple_of(2) == self.light {
                channel - 9
            } else {
                channel
            }
        };
        let style = ContentStyle {
            foreground_color: self.ink(ink),
            background_color: Some(Color::Rgb {
                r: shade(r),
                g: shade(g),
                b: shade(b),
            }),
            attributes: Attribute::Bold.into(),
            ..Default::default()
        };
        queue!(
            self.output,
            MoveTo(x, y),
            PrintStyledContent(style.apply(format!(" {text} ")))
        )
    }

    fn panel(&mut self, p: Panel, title: &str, count: &str) -> io::Result<()> {
        let end = p.x + p.w - 1;
        let rule = "─".repeat(usize::from(p.w - 2));
        self.text(
            p.x,
            p.y,
            &format!("╭{rule}╮"),
            Ink::Border,
            Attribute::Reset,
        )?;
        for y in p.y + 1..p.y + p.h - 1 {
            self.text(p.x, y, "│", Ink::Border, Attribute::Reset)?;
            self.text(end, y, "│", Ink::Border, Attribute::Reset)?;
        }
        self.text(
            p.x,
            p.y + p.h - 1,
            &format!("╰{rule}╯"),
            Ink::Border,
            Attribute::Reset,
        )?;
        let count_w = cells(count).min(p.w / 2);
        let title_w = p.w.saturating_sub(count_w + 9);
        self.text(
            p.x + 2,
            p.y,
            &format!(" {} ", shorten(title, title_w)),
            Ink::Title,
            Attribute::Bold,
        )?;
        if count_w > 0 {
            self.text(
                end - count_w - 3,
                p.y,
                &format!(" {} ", shorten(count, count_w)),
                Ink::Muted,
                Attribute::Reset,
            )?;
        }
        Ok(())
    }

    fn line(&mut self, p: Panel, y: u16, text: &str, ink: Ink) -> io::Result<()> {
        self.text(p.x + 2, y, &shorten(text, p.w - 4), ink, Attribute::Reset)
    }
}

fn header(
    canvas: &mut Canvas<'_, impl Write>,
    popup: &Popup,
    width: u16,
    height: u16,
    style: Style,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let mark_height = if height >= 20 && width >= 48 { 3 } else { 1 };
    let logo = PICKER_LOGO.render(13, mark_height, style);
    for (y, line) in logo.iter().enumerate() {
        queue!(canvas.output, MoveTo(2, y as u16), Print(line))?;
    }
    let left = if logo.len() == 3 { 10 } else { 2 };
    let mut x = left;
    if width >= 52 {
        canvas.text(
            left + 7,
            0,
            concat!("v", env!("CARGO_PKG_VERSION")),
            Ink::Muted,
            Attribute::Reset,
        )?;
    }
    if width >= 60 {
        let context = match (popup.tab, popup.seats.get(popup.team_index)) {
            (Tab::Picker, _) => t(popup.place.key()),
            (Tab::Settings, _) => t("herdr-picker-settings-context"),
            (Tab::Teams, Some(seat)) => format!(
                "{}  {} · {}",
                t("herdr-picker-current-seat"),
                seat.team_name.as_deref().unwrap_or("—"),
                seat.role
            ),
            (Tab::Teams, None) => t("herdr-picker-active-teams"),
        };
        let limit = width.saturating_sub(
            left + 4 + current_machine(popup).map_or(0, |label| cells(label).min(width / 3) + 5),
        );
        canvas.text(
            left,
            1,
            &shorten(&context, limit),
            Ink::Muted,
            Attribute::Reset,
        )?;
    }
    if popup.enrolled.is_some() && !popup.loading() {
        let status = format!("● {}", t("herdr-picker-connected"));
        canvas.text(
            width.saturating_sub(cells(&status) + 3),
            0,
            &status,
            Ink::Green,
            Attribute::Bold,
        )?;
    }
    if width >= 60
        && let Some(label) = current_machine(popup)
    {
        let label = shorten(label, width / 3);
        canvas.text(
            width - cells(&label) - 3,
            1,
            &label,
            Ink::Muted,
            Attribute::Reset,
        )?;
    }
    for tab in Tab::ALL {
        let label = t(tab.key());
        let active = tab == popup.tab;
        let title = if active && canvas.colors == 0 {
            format!("[{label}]")
        } else {
            label
        };
        if x + cells(&title) >= width - 2 {
            break;
        }
        let attr = if active && canvas.colors > 0 {
            Attribute::Underlined
        } else if active {
            Attribute::Bold
        } else {
            Attribute::Reset
        };
        canvas.text(
            x,
            2,
            &title,
            if active { Ink::Accent } else { Ink::Muted },
            attr,
        )?;
        x += cells(&title) + 3;
    }
    Ok(())
}

fn current_machine(popup: &Popup) -> Option<&str> {
    let member = &popup.seats.get(popup.team_index)?.member_id;
    popup
        .team
        .as_ref()?
        .status
        .member_overview
        .as_option()?
        .members
        .iter()
        .find(|row| &row.member_id == member)?
        .seat
        .as_option()?
        .node_display_name
        .as_deref()
        .filter(|label| !label.is_empty())
}

fn footer(
    canvas: &mut Canvas<'_, impl Write>,
    popup: &Popup,
    help: &str,
    tabs: &str,
    width: u16,
    y: u16,
) -> io::Result<()> {
    let draft = popup.tab == Tab::Picker
        && popup.edit.is_none()
        && popup.review.is_none()
        && popup.addition.is_none()
        && popup.closure.is_none()
        && popup.outcome.is_none()
        && popup.addition_result.is_none();
    let team = popup.team.as_ref();
    let focused = popup.panes.get(popup.draft.focus);
    const ORDER: [&str; 9] = ["←→", "↑↓", "space", "e", "↵", "d", "l", "r", "q"];
    let mut shortcuts: Vec<_> = popup
        .edit
        .is_none()
        .then_some(tabs)
        .into_iter()
        .chain(help.split("  "))
        .filter_map(|item| item.split_once(' '))
        .filter(|(key, _)| match *key {
            "m" if popup.tab == Tab::Teams => !popup.teams.next.is_empty(),
            "↵" | "↑↓" if popup.tab == Tab::Teams => !popup.teams.rows.is_empty(),
            "t" => popup.seats.len() > 1 && !popup.loading(),
            "d" if draft => {
                !popup.loading() && team.is_some_and(super::seats::Team::is_coordinator)
            }
            "space" if draft => {
                !popup.loading()
                    && team.is_some_and(super::seats::Team::can_add)
                    && focused.is_some_and(|pane| pane.binding.is_some())
            }
            "n" if draft && !popup.seats.is_empty() => {
                !popup.loading()
                    && team
                        .zip(focused)
                        .is_some_and(|(team, pane)| team.can_name_role(pane))
            }
            "↵" if draft => {
                !popup.loading()
                    && (popup.seats.is_empty()
                        || team.is_some_and(|team| team.selected_bindings().next().is_some()))
            }
            "e" if draft => {
                !popup.loading()
                    && focused
                        .and_then(|pane| pane.binding.as_ref())
                        .is_some_and(|binding| {
                            if popup.seats.is_empty() {
                                popup.draft.formation.is_some()
                            } else {
                                team.is_some_and(|team| {
                                    team.selected(binding).is_some_and(|role| {
                                        team.status.vacant_role_ids.iter().any(|id| id == role)
                                    })
                                })
                            }
                        })
            }
            "↑↓" if draft => popup.visible().nth(1).is_some(),
            _ => true,
        })
        .collect();
    let width_of = |key: &str, label: &str| cells(key) + 1 + cells(label);
    let total = |items: &[(&str, &str)]| {
        items
            .iter()
            .map(|(key, label)| width_of(key, label) + 3)
            .sum::<u16>()
            .saturating_sub(3)
    };
    if draft && total(&shortcuts) > width.saturating_sub(4) {
        shortcuts.retain(|(key, _)| ORDER.contains(key));
    }
    shortcuts.sort_by_key(|(key, _)| {
        ORDER
            .iter()
            .position(|item| item == key)
            .map_or(15, |i| i * 2)
    });

    let close_width = shortcuts
        .iter()
        .find(|(key, _)| *key == "q")
        .map_or(0, |(key, label)| 3 + width_of(key, label));
    let mut x = 2;
    for (key, label) in shortcuts {
        let needed = width_of(key, label);
        let reserve = if key == "q" { 0 } else { close_width };
        if x + needed + reserve > width.saturating_sub(2) {
            continue;
        }
        canvas.text(x, y, key, Ink::FooterKey, Attribute::Bold)?;
        canvas.text(
            x + cells(key),
            y,
            &format!(" {label}"),
            Ink::FooterLabel,
            Attribute::Reset,
        )?;
        x += needed + 3;
    }

    Ok(())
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
    let mut output = io::BufWriter::new(output);
    queue!(output, Clear(ClearType::All))?;
    let mut canvas = Canvas {
        output: &mut output,
        colors: style.color_count(),
        light: std::env::var("COLORFGBG")
            .ok()
            .and_then(|value| value.rsplit(';').next()?.parse::<u8>().ok())
            .is_some_and(|background| matches!(background, 7 | 9..=15 | 250..=255)),
        selected: false,
    };
    if width < if popup.tab == Tab::Settings { 30 } else { 40 }
        || height < 8
        || !review_fits(popup, width, height)
    {
        if review_fits(popup, width, height) {
            queue!(output, MoveTo(2, 0), Print("Azami"))?;
            return output.flush();
        }
        for (row, text) in wrap(&t("herdr-picker-review-resize"), width.saturating_sub(4))
            .into_iter()
            .take(usize::from(height.saturating_sub(1)))
            .enumerate()
        {
            queue!(canvas.output, MoveTo(2, row as u16), Print(text))?;
        }
        footer(
            &mut canvas,
            popup,
            &t("herdr-picker-review-help"),
            &t("herdr-picker-tab-controls"),
            width,
            height.saturating_sub(1),
        )?;
        return output.flush();
    }

    header(&mut canvas, popup, width, height, style, &t)?;
    let margin = if width < 40 { 1 } else { 2 };
    let p = Panel {
        x: margin,
        y: 3,
        w: width - 2 * margin,
        h: height - 5,
    };
    let help = match popup.tab {
        Tab::Picker => {
            let warning: Vec<_> = popup
                .message
                .filter(|_| popup.closure.is_none())
                .into_iter()
                .flat_map(|key| wrap(&t(key), p.w - 4))
                .take(usize::from(p.h.saturating_sub(3)).min(2))
                .collect();
            let content_height = usize::from(p.h - 2) - warning.len();
            if let Some((mut lines, help)) = review(popup, &t, content_height, p.w - 4) {
                let title = t(if matches!(popup.closure, Some(Closure::Review(_))) {
                    "herdr-picker-close-review"
                } else if popup.review.is_some() {
                    "herdr-picker-review"
                } else if popup.addition.is_some() {
                    "herdr-picker-add-review"
                } else {
                    "herdr-picker-tab-picker"
                });
                let state = match &popup.closure {
                    Some(Closure::Review(review)) if review.can_close() => {
                        t("herdr-picker-close-ready")
                    }
                    Some(Closure::Review(_)) => t("herdr-picker-close-blocked"),
                    _ => String::new(),
                };
                canvas.panel(p, &title, &state)?;
                // A scrolled review keeps its leading detail in view.
                let skip = usize::from(popup.review_scroll == 0 && lines.first() == Some(&title));
                for (i, line) in lines.drain(skip..).take(content_height).enumerate() {
                    canvas.line(p, p.y + 1 + i as u16, &line, Ink::Text)?;
                }
                for (i, line) in warning.iter().enumerate() {
                    canvas.line(p, p.y + 1 + (content_height + i) as u16, line, Ink::Yellow)?;
                }
                help
            } else {
                picker(&mut canvas, p, popup, catalog, &t)?;
                t(picker_controls(popup))
            }
        }
        Tab::Teams => {
            teams(&mut canvas, p, popup, catalog, &t)?;
            t("herdr-picker-teams-help")
        }
        Tab::Settings => {
            settings(&mut canvas, p, popup, &t, language)?;
            t("herdr-picker-tabs-help")
        }
    };
    footer(
        &mut canvas,
        popup,
        &help,
        &t("herdr-picker-tab-controls"),
        width,
        height - 1,
    )?;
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

fn review(
    popup: &Popup,
    t: &impl Fn(&str) -> String,
    height: usize,
    width: u16,
) -> Option<(Vec<String>, String)> {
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
                let controls = if review.can_close() {
                    lines.push(format!("{}  0", t("herdr-picker-close-open-tasks")));
                    lines.push(String::new());
                    lines.push(t("herdr-picker-close-keeps-windows"));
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
                    lines.push(t("herdr-picker-close-keeps-windows"));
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
        return Some((
            review_window(lines, popup.review_scroll, height),
            t(controls),
        ));
    }
    if let Some(outcome) = &popup.outcome {
        return Some(match outcome {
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
        });
    }
    if let Some(edit) = &popup.edit {
        let field = match edit.field {
            Edit::File => "herdr-picker-file",
            Edit::Name => "herdr-picker-name",
            Edit::NewRole => "herdr-picker-add-role",
        };
        return Some((
            vec![t(field), format!("› {}▏", edit.value)],
            t("herdr-picker-edit-help"),
        ));
    }
    if let Some((_, status)) = &popup.addition_result {
        return Some((
            vec![
                t("herdr-picker-add-committed"),
                t(notice_status(status.as_deref())),
            ],
            t("herdr-picker-notice-result-help"),
        ));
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
        return Some((
            review_window(lines, popup.review_scroll, height),
            t(if addition.attempted {
                "herdr-picker-add-retry-help"
            } else {
                "herdr-picker-add-review-help"
            }),
        ));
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
        return Some((
            review_window(lines, popup.review_scroll, height),
            t(if popup.enrolled.is_some() {
                "herdr-picker-review-create-help"
            } else {
                "herdr-picker-review-help"
            }),
        ));
    }
    None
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

struct WindowRow<'a> {
    index: usize,
    pane: &'a super::Pane,
    heading: Option<&'a str>,
}

fn window_rows<'a>(windows: impl Iterator<Item = (usize, &'a super::Pane)>) -> Vec<WindowRow<'a>> {
    let mut last_group = None;
    windows
        .map(|(index, pane)| {
            let heading = pane.group.as_ref().and_then(|(id, name)| {
                (last_group.replace(id.as_str()) != Some(id.as_str())).then_some(name.as_str())
            });
            WindowRow {
                index,
                pane,
                heading,
            }
        })
        .collect()
}

fn picker(
    canvas: &mut Canvas<'_, impl Write>,
    area: Panel,
    popup: &Popup,
    catalog: &Catalog,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let visible = window_rows(popup.visible());
    let team = popup.seats.get(popup.team_index);
    let roster = popup
        .team
        .as_ref()
        .and_then(|team| team.status.member_overview.as_option());
    let warning = popup.message.or(popup.pane_message).or_else(|| {
        popup
            .panes
            .get(popup.draft.focus)
            .and_then(|pane| match pane.state {
                PaneState::Pending => Some("herdr-picker-pending-help"),
                PaneState::Stale => Some("herdr-picker-stale-help"),
                PaneState::Unavailable if popup.seats.is_empty() => {
                    Some("herdr-picker-unavailable-help")
                }
                PaneState::SessionChanged => Some("herdr-picker-session-changed-help"),
                PaneState::RepoUnverified => Some("herdr-picker-repo-unverified-help"),
                _ => None,
            })
    });
    let mut notes = warning.map_or_else(Vec::new, |key| wrap(&t(key), area.w - 4));
    notes.truncate(2);
    let seated_count = roster.map(|overview| {
        overview
            .members
            .iter()
            .filter(|row| row.seat.as_option().is_some())
            .count()
    });
    let lower = picker_team_height(area.h, &visible, notes.len(), seated_count, popup.loading());
    let p = Panel {
        h: area.h - lower,
        ..area
    };
    let lower_panel = Panel {
        y: p.y + p.h,
        h: lower,
        ..area
    };
    let compact_draft = lower == 0 && p.h >= 5;
    let available_rows = usize::from(p.h.saturating_sub(3));
    let reserved_window = usize::from(!visible.is_empty());
    notes.truncate(available_rows.saturating_sub(usize::from(compact_draft) + reserved_window));
    let note_rows = notes.len();
    let limit = available_rows.saturating_sub(note_rows + usize::from(compact_draft));
    let focus = visible
        .iter()
        .position(|window| window.index == popup.draft.focus)
        .unwrap_or_default();
    let mut start = focus;
    let mut required = visible
        .get(focus)
        .map_or(0, |window| 1 + usize::from(window.heading.is_some()));
    while start > 0 {
        let previous = &visible[start - 1];
        let extra = 1 + usize::from(previous.heading.is_some());
        // A viewport starting partway through a tab repeats its heading.
        let repeated_heading =
            usize::from(previous.heading.is_none() && previous.pane.group.is_some());
        // The focused window can use the last row without its heading.
        let optional_heading = usize::from(visible[focus].heading.is_some());
        if required + extra + repeated_heading > limit + optional_heading {
            break;
        }
        required += extra;
        start -= 1;
    }
    let mut rows = Vec::with_capacity(limit);
    for (offset, window) in visible[start..].iter().enumerate() {
        if rows.len() == limit {
            break;
        }
        let heading = if offset == 0 {
            window.pane.group.as_ref().map(|(_, name)| name.as_str())
        } else {
            window.heading
        };
        if let Some(name) = heading
            && limit - rows.len() > 1
        {
            rows.push(Err(if name.is_empty() {
                t("herdr-picker-untitled-tab")
            } else {
                name.to_owned()
            }));
        }
        rows.push(Ok((window.index, window.pane)));
    }
    let shown = rows.iter().filter(|row| row.is_ok()).count();
    let count = if popup.loading() || (popup.enrolled.is_none() && visible.is_empty()) {
        String::new()
    } else if shown == visible.len() {
        count_label(catalog, "herdr-picker-window-count", shown, 0)
    } else {
        count_label(
            catalog,
            "herdr-picker-window-position",
            visible.len(),
            shown,
        )
    };
    canvas.panel(p, &t(popup.place.key()), &count)?;

    if visible.is_empty() {
        let empty = if popup.loading() {
            "herdr-picker-loading"
        } else {
            "herdr-picker-no-panes"
        };
        if warning.is_none() {
            for (i, line) in wrap(&t(empty), p.w - 4).iter().take(2).enumerate() {
                canvas.line(p, p.y + 1 + i as u16, line, Ink::Muted)?;
            }
        }
    } else {
        let role_width = (p.w / 6).clamp(12, 25);
        let state_width = match p.w {
            76.. => 20,
            72.. => 18,
            _ => 11,
        };
        let agent_width = if p.w >= 68 { 16 } else { 0 };
        let role_x = p.x + p.w - role_width - 3;
        let state_x = role_x - state_width;
        let agent_x = state_x - agent_width;
        let name_x = p.x + 6;
        let columns = [
            (name_x, "herdr-picker-window"),
            (state_x, "herdr-picker-state"),
            (role_x, "herdr-picker-roles"),
        ];
        for (x, label) in columns {
            canvas.text(x, p.y + 1, &t(label), Ink::Muted, Attribute::Bold)?;
        }
        if agent_width != 0 {
            canvas.text(
                agent_x,
                p.y + 1,
                &t("herdr-picker-agent"),
                Ink::Muted,
                Attribute::Bold,
            )?;
        }
        for (offset, row) in rows.iter().enumerate() {
            let y = p.y + 2 + offset as u16;
            let &(index, pane) = match row {
                Ok(row) => row,
                Err(name) => {
                    canvas.line(p, y, name, Ink::Title)?;
                    continue;
                }
            };
            let focus = index == popup.draft.focus;
            let member = roster.and_then(|overview| {
                overview.members.iter().find(|member| {
                    member
                        .seat
                        .as_option()
                        .is_some_and(|seat| seat.node_id == pane.node && seat.pane_id == pane.id)
                })
            });
            let picked = pane.binding.as_ref().and_then(|binding| {
                popup
                    .team
                    .as_ref()
                    .and_then(|team| team.selected(binding))
                    .or_else(|| {
                        let role = popup.draft.choice(binding)?;
                        Some(
                            popup
                                .draft
                                .formation
                                .as_ref()?
                                .roles
                                .get(role)?
                                .id
                                .0
                                .as_str(),
                        )
                    })
            });
            let (marker, activity, ink) = match (pane.state, pane.activity) {
                (PaneState::Pending, _) => ("…", "herdr-picker-identity-pending", Ink::Title),
                (PaneState::SessionChanged, _) => ("?", "herdr-picker-session-badge", Ink::Yellow),
                (PaneState::RepoUnverified, _) => ("?", "herdr-picker-repo-badge", Ink::Yellow),
                (PaneState::Stale, _) => ("?", "herdr-picker-stale", Ink::Yellow),
                (_, Activity::Idle) => ("○", "herdr-picker-activity-idle", Ink::Green),
                (_, Activity::Working) => ("▶", "herdr-picker-activity-working", Ink::Blue),
                (_, Activity::Blocked) => ("△", "herdr-picker-blocked-badge", Ink::Yellow),
                (_, Activity::Unknown) => ("?", "herdr-picker-activity-unknown", Ink::Muted),
            };
            canvas.selected = focus;
            let attr = if focus {
                Attribute::Bold
            } else {
                Attribute::Reset
            };
            if focus {
                canvas.text(
                    p.x + 1,
                    y,
                    &" ".repeat(usize::from(p.w - 3)),
                    Ink::Text,
                    attr,
                )?;
                canvas.text(p.x + 2, y, "❯", Ink::Accent, Attribute::Bold)?;
            }
            if picked.is_some() {
                canvas.text(p.x + 4, y, "✚", Ink::Yellow, Attribute::Bold)?;
            }
            let name = if pane.label.is_empty() {
                "—"
            } else {
                &pane.label
            };
            let name_room = agent_x.saturating_sub(name_x + 1);
            let name = if pane.source {
                let caption = format!("◎ {name} ({})", t("herdr-picker-source-pane"));
                if cells(&caption) <= name_room {
                    caption
                } else {
                    format!("◎ {name}")
                }
            } else {
                name.to_owned()
            };
            canvas.text(
                name_x,
                y,
                &shorten(&name, name_room),
                if pane.source { Ink::Accent } else { Ink::Text },
                attr,
            )?;
            if agent_width != 0 {
                let (agent, color) = match pane.agent {
                    Some(PickerAgent::Claude) => ("◆ Claude Code".to_owned(), Ink::Orange),
                    Some(PickerAgent::Codex) => ("◇ Codex".to_owned(), Ink::Blue),
                    None => (t("herdr-picker-activity-unknown"), Ink::Muted),
                };
                canvas.badge(agent_x, y, &agent, color)?;
            }
            canvas.badge(
                state_x,
                y,
                &shorten(&format!("{marker} {}", t(activity)), state_width - 2),
                ink,
            )?;
            let (role, color) = if let Some(role) = picked {
                (
                    format!("{} {role}", t("herdr-picker-add-planned")),
                    Ink::Yellow,
                )
            } else if let Some(member) = member {
                role_label(&member.role_id, member.is_coordinator == Some(true))
            } else if pane.source
                && let Some(seat) = team
            {
                role_label(
                    &seat.role,
                    popup
                        .team
                        .as_ref()
                        .is_some_and(super::seats::Team::is_coordinator),
                )
            } else {
                (
                    t(if popup.loading() && roster.is_none() {
                        "herdr-picker-roles-loading"
                    } else if roster.is_none()
                        && (team.is_some() || popup.pane_message == Some(super::READ_TIMEOUT))
                    {
                        "herdr-picker-roles-unread"
                    } else if matches!(pane.state, PaneState::Ready) {
                        "herdr-picker-ready"
                    } else {
                        "herdr-picker-unavailable"
                    }),
                    Ink::Muted,
                )
            };
            canvas.text(role_x, y, &shorten(&role, role_width), color, attr)?;
            canvas.selected = false;
        }
        if shown > 0 && shown < visible.len() {
            let track = rows.len();
            let thumb = (track * shown / visible.len()).max(1);
            let from = (track - thumb) * start / (visible.len() - shown);
            for offset in 0..track {
                let active = (from..from + thumb).contains(&offset);
                canvas.text(
                    p.x + p.w - 2,
                    p.y + 2 + offset as u16,
                    if active { "┃" } else { "│" },
                    if active { Ink::Title } else { Ink::Muted },
                    Attribute::Reset,
                )?;
            }
        }
    }
    for (i, line) in notes.iter().enumerate() {
        canvas.line(
            p,
            p.y + p.h - 1 - note_rows as u16 + i as u16,
            line,
            Ink::Yellow,
        )?;
    }
    if lower != 0 {
        picker_team(canvas, lower_panel, popup, team, roster, catalog, t)?;
    } else if compact_draft {
        let summary = if let Some(seat) = team {
            let summary = format!(
                "{} {} · {}",
                t("herdr-picker-seat-team"),
                seat.team_name.as_deref().unwrap_or("—"),
                seat.role
            );
            match seated_count {
                Some(count) if count > 1 => {
                    let remainder = seats_more(catalog, count - 1);
                    let room = (p.w - 4).saturating_sub(cells(&remainder) + 3);
                    format!("{} · {remainder}", shorten(&summary, room))
                }
                _ => summary,
            }
        } else {
            let path = Path::new(&popup.draft.path);
            let path = popup
                .directory
                .as_ref()
                .map_or(path, |directory| path.trim_prefix(directory));
            format!("{}  {}", t("herdr-picker-file"), path.display())
        };
        canvas.line(p, p.y + p.h - 2 - note_rows as u16, &summary, Ink::Title)?;
    }
    Ok(())
}

fn picker_team_height(
    height: u16,
    windows: &[WindowRow<'_>],
    note_rows: usize,
    seated: Option<usize>,
    loading: bool,
) -> u16 {
    let default = if height >= 13 { 6 } else { 0 };
    let Some(seated) = seated.filter(|_| !loading) else {
        return default;
    };
    let groups = windows
        .iter()
        .filter(|window| window.heading.is_some())
        .count();
    let window_height = 3 + windows.len() + groups + note_rows;
    let spare = usize::from(height).saturating_sub(window_height);
    if spare >= 3 + seated || default > 0 {
        (spare as u16).max(default)
    } else {
        0
    }
}

fn role_label(role: &str, coordinator: bool) -> (String, Ink) {
    if coordinator {
        (format!("★ {role}"), Ink::Title)
    } else {
        (role.to_owned(), Ink::Accent)
    }
}

fn seats_more(catalog: &Catalog, omitted: usize) -> String {
    let omitted = u32::try_from(omitted).unwrap_or(u32::MAX);
    catalog
        .render(
            "herdr-picker-seats-more",
            &[("n", MessageValue::Number(f64::from(omitted)))],
        )
        .unwrap_or_default()
}

fn picker_team(
    canvas: &mut Canvas<'_, impl Write>,
    p: Panel,
    popup: &Popup,
    seat: Option<&azami_client::DiscoveredMemberSeat>,
    roster: Option<&azami_client::RunMemberOverview>,
    catalog: &Catalog,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let title = if let Some(seat) = seat {
        format!(
            "{} {} · {}",
            t("herdr-picker-seat-team"),
            seat.team_name.as_deref().unwrap_or("—"),
            seat.role
        )
    } else {
        t("herdr-picker-current-team")
    };
    let count = popup.team.as_ref().map_or_else(String::new, |team| {
        let seats = count_label(
            catalog,
            "herdr-picker-seat-count",
            team.status.seated_roles,
            0,
        );
        let planned = team.selected_bindings().count();
        if planned == 0 {
            seats
        } else {
            format!(
                "{seats} · {}",
                count_label(catalog, "herdr-picker-planned-count", planned, 0)
            )
        }
    });
    canvas.panel(p, &title, &count)?;
    if let Some(overview) = roster {
        let member = seat.map(|seat| seat.member_id.as_str());
        let x = p.x + p.w / 2;
        canvas.text(
            p.x + 2,
            p.y + 1,
            &t("herdr-picker-roles"),
            Ink::Muted,
            Attribute::Bold,
        )?;
        canvas.text(
            x,
            p.y + 1,
            &t("herdr-picker-window"),
            Ink::Muted,
            Attribute::Bold,
        )?;
        let capacity = usize::from(p.h - 3);
        let seats = overview
            .members
            .iter()
            .filter(|row| row.seat.as_option().is_some());
        let count = seats.clone().count();
        let shown = if count > capacity {
            capacity.saturating_sub(1)
        } else {
            count
        };
        for (i, row) in seats.take(shown).enumerate() {
            let (role, ink) = role_label(&row.role_id, row.is_coordinator == Some(true));
            let y = p.y + 2 + i as u16;
            let role = if member == Some(row.member_id.as_str()) {
                format!("{role} ({})", t("herdr-picker-self"))
            } else {
                role
            };
            canvas.text(
                p.x + 2,
                y,
                &shorten(&role, p.w / 2 - 3),
                ink,
                Attribute::Bold,
            )?;
            let name = row
                .seat
                .as_option()
                .and_then(|seat| {
                    popup
                        .panes
                        .iter()
                        .find(|pane| pane.node == seat.node_id && pane.id == seat.pane_id)
                })
                .map_or("—", |pane| pane.label.as_str());
            canvas.text(
                x,
                y,
                &shorten(name, p.w / 2 - 2),
                Ink::Text,
                Attribute::Reset,
            )?;
        }
        if count > shown {
            let more = seats_more(catalog, count - shown);
            canvas.line(p, p.y + p.h - 2, &more, Ink::Muted)?;
        }
    } else if popup.loading() || seat.is_some() || popup.pane_message == Some(super::READ_TIMEOUT) {
        let key = if popup.loading() {
            "herdr-picker-roles-loading"
        } else {
            "herdr-picker-roles-unread"
        };
        canvas.line(p, p.y + 1, &t(key), Ink::Muted)?;
    } else {
        let path = Path::new(&popup.draft.path);
        let displayed_path = popup
            .directory
            .as_ref()
            .map_or(path, |directory| path.trim_prefix(directory))
            .to_string_lossy();
        let rows = [
            format!(
                "{}  {}",
                t("herdr-picker-file"),
                if displayed_path.is_empty() {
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
        for (i, row) in rows.iter().enumerate() {
            canvas.line(p, p.y + 1 + i as u16, row, Ink::Text)?;
        }
        if let Some(formation) = &popup.draft.formation {
            let roles = formation
                .roles
                .iter()
                .map(|role| role.id.0.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            canvas.line(
                p,
                p.y + 3,
                &format!("{}  {roles}", t("herdr-picker-roles")),
                Ink::Muted,
            )?;
        }
    }
    Ok(())
}

fn teams(
    canvas: &mut Canvas<'_, impl Write>,
    p: Panel,
    popup: &Popup,
    catalog: &Catalog,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let teams = &popup.teams;
    let detail = match (&teams.detail, p.w >= 112, p.h >= 10) {
        (Some(_), true, _) => Some(Panel {
            x: p.x + p.w / 3,
            w: p.w - p.w / 3,
            ..p
        }),
        (Some(_), false, true) => Some(Panel {
            y: p.y + 5,
            h: p.h - 5,
            ..p
        }),
        _ => None,
    };
    let list = detail.map_or(p, |detail| {
        if detail.y == p.y {
            Panel {
                w: p.w / 3 - 1,
                ..p
            }
        } else {
            Panel { h: 5, ..p }
        }
    });
    let count = if teams.loaded {
        count_label(catalog, "herdr-picker-count", teams.rows.len(), 0)
    } else {
        String::new()
    };
    canvas.panel(list, &t("herdr-picker-active-teams"), &count)?;
    let warning: Vec<_> = popup
        .message
        .into_iter()
        .flat_map(|key| wrap(&t(key), list.w - 4))
        .take(usize::from(list.h - 2).min(2))
        .collect();
    if teams.rows.is_empty() && warning.is_empty() {
        let key = match (teams.loaded, popup.team_load.is_some()) {
            (true, _) => "herdr-picker-empty-teams",
            (_, true) => "herdr-picker-reading-teams",
            _ => "herdr-picker-teams-unavailable",
        };
        for (i, text) in wrap(&t(key), list.w - 4)
            .iter()
            .take(usize::from(list.h - 2))
            .enumerate()
        {
            canvas.line(list, list.y + 1 + i as u16, text, Ink::Muted)?;
        }
    }
    let header_rows = u16::from(list.h >= 5 && !teams.rows.is_empty());
    if header_rows != 0 {
        canvas.line(list, list.y + 1, &t("herdr-picker-name"), Ink::Muted)?;
    }
    let capacity = usize::from(list.h - 2 - header_rows).saturating_sub(warning.len());
    let start = teams.focus.saturating_sub(capacity.saturating_sub(1));
    for (i, team) in teams.rows.iter().enumerate().skip(start).take(capacity) {
        let y = list.y + 1 + header_rows + (i - start) as u16;
        let focus = i == teams.focus;
        canvas.selected = focus;
        if focus {
            canvas.text(
                list.x + 1,
                y,
                &" ".repeat(usize::from(list.w - 2)),
                Ink::Text,
                Attribute::Bold,
            )?;
            canvas.text(list.x + 2, y, "❯", Ink::Accent, Attribute::Bold)?;
        }
        let name = team.team_name.as_deref().unwrap_or(&team.team_id);
        let title = if popup.seats.iter().any(|seat| seat.run_id == team.team_id) {
            format!("{name} ({})", t("herdr-picker-own-team"))
        } else {
            name.to_owned()
        };
        canvas.text(
            list.x + 5,
            y,
            &shorten(&title, list.w - 7),
            Ink::Text,
            if focus {
                Attribute::Bold
            } else {
                Attribute::Reset
            },
        )?;
        canvas.selected = false;
    }
    for (i, line) in warning.iter().enumerate() {
        let y = list.y + list.h - 1 - warning.len() as u16 + i as u16;
        canvas.line(list, y, line, Ink::Yellow)?;
    }
    if let (Some(d), Some(status)) = (detail, &teams.detail) {
        let count = count_label(catalog, "herdr-picker-seat-count", status.seated_roles, 0);
        canvas.panel(
            d,
            status.team_name.as_deref().unwrap_or(&status.run_id),
            &count,
        )?;
        let state_x = d.x + d.w / 2;
        if d.h >= 4 {
            canvas.line(d, d.y + 1, &t("herdr-picker-roles"), Ink::Muted)?;
            canvas.text(
                state_x,
                d.y + 1,
                &t("herdr-picker-state"),
                Ink::Muted,
                Attribute::Reset,
            )?;
        }
        let roles = status
            .member_overview
            .as_option()
            .into_iter()
            .flat_map(|rows| &rows.members)
            .map(|member| {
                let state = match member.observation.as_option() {
                    Some(obs) if obs.continuity == "stale" => {
                        ("?", "herdr-picker-stale", Ink::Yellow)
                    }
                    Some(obs) if obs.available => match Activity::observed(obs.activity.as_deref())
                    {
                        Activity::Working => ("▶", "herdr-picker-activity-working", Ink::Blue),
                        Activity::Idle => ("○", "herdr-picker-activity-idle", Ink::Green),
                        Activity::Blocked => ("△", "herdr-picker-blocked-badge", Ink::Yellow),
                        Activity::Unknown => ("?", "herdr-picker-activity-unknown", Ink::Muted),
                    },
                    _ => ("?", "herdr-picker-unavailable", Ink::Muted),
                };
                (
                    role_label(&member.role_id, member.is_coordinator == Some(true)),
                    state,
                )
            })
            .chain(status.vacant_role_ids.iter().map(|role| {
                (
                    (role.clone(), Ink::Muted),
                    ("○", "herdr-picker-vacant", Ink::Green),
                )
            }));
        for (i, ((role, ink), (marker, state, state_ink))) in
            roles.take(usize::from(d.h.saturating_sub(3))).enumerate()
        {
            let y = d.y + 2 + i as u16;
            canvas.text(
                d.x + 2,
                y,
                &shorten(&role, d.w / 2 - 3),
                ink,
                Attribute::Bold,
            )?;
            canvas.text(
                state_x,
                y,
                &shorten(&format!("{marker} {}", t(state)), d.w / 2 - 2),
                state_ink,
                Attribute::Reset,
            )?;
        }
    }
    Ok(())
}

fn settings(
    canvas: &mut Canvas<'_, impl Write>,
    p: Panel,
    popup: &Popup,
    t: &impl Fn(&str) -> String,
    language: Language,
) -> io::Result<()> {
    let first = Panel { h: p.h.min(9), ..p };
    canvas.panel(
        first,
        &t("herdr-picker-settings-connection"),
        &t("herdr-picker-readonly"),
    )?;
    let value_x = first.x + first.w / 3;
    let source_x = first.x + (first.w / 3) * 2;
    let headers = [
        (first.x + 2, "herdr-picker-setting"),
        (value_x, "herdr-picker-value"),
        (source_x, "herdr-picker-setting-source"),
    ];
    for (x, key) in headers {
        canvas.text(
            x,
            first.y + 1,
            &shorten(&t(key), first.w / 3 - 2),
            Ink::Muted,
            Attribute::Bold,
        )?;
    }
    let mut rows = Vec::new();
    if let Ok(settings) = &popup.settings {
        let lang = t(match language {
            Language::English => "herdr-picker-language-en",
            Language::Japanese => "herdr-picker-language-ja",
        });
        rows.push((
            t("herdr-picker-endpoint"),
            settings.endpoint.clone().unwrap_or_else(|| "—".into()),
            settings
                .endpoint_source
                .as_deref()
                .unwrap_or("azami config explain"),
        ));
        rows.push((
            t("herdr-picker-language"),
            if canvas.colors == 0 {
                format!("[{lang}]")
            } else {
                lang
            },
            settings
                .language_source
                .as_deref()
                .unwrap_or("azami config explain"),
        ));
        if popup.operator_client().is_ok() {
            rows.push((t("herdr-picker-authority"), t("herdr-picker-operator"), ""));
        }
    }
    let diagnostic = popup.operator_client().as_ref().err().copied();
    let diagnostic_lines: Vec<_> = diagnostic
        .into_iter()
        .flat_map(|key| wrap(&t(key), first.w - 4))
        .collect();
    let row_capacity = usize::from(first.h.saturating_sub(3));
    let used = rows
        .len()
        .min(row_capacity.saturating_sub(diagnostic_lines.len()));
    for (i, (name, value, source)) in rows.iter().take(used).enumerate() {
        let y = first.y + 2 + i as u16;
        for (x, text, ink, attr) in [
            (first.x + 2, name.as_str(), Ink::Muted, Attribute::Reset),
            (value_x, value.as_str(), Ink::Accent, Attribute::Bold),
            (source_x, *source, Ink::Muted, Attribute::Reset),
        ] {
            canvas.text(x, y, &shorten(text, first.w / 3 - 2), ink, attr)?;
        }
    }
    for (i, line) in diagnostic_lines
        .iter()
        .take(row_capacity - used)
        .enumerate()
    {
        canvas.line(first, first.y + 2 + (used + i) as u16, line, Ink::Yellow)?;
    }
    if p.h >= 13 {
        let shortcut = Panel {
            y: first.y + first.h,
            h: (p.h - first.h).min(6),
            ..p
        };
        canvas.panel(shortcut, &t("herdr-picker-shortcuts"), "")?;
        match popup.open_shortcuts.as_deref() {
            Some(keys) if !keys.is_empty() => {
                canvas.text(
                    shortcut.x + 2,
                    shortcut.y + 1,
                    &shorten(&t("herdr-picker-open"), shortcut.w / 3 - 2),
                    Ink::Muted,
                    Attribute::Reset,
                )?;
                canvas.text(
                    value_x,
                    shortcut.y + 1,
                    &shorten(
                        &format!("{}  {}", t("herdr-picker-shortcut-set"), keys.join(", ")),
                        shortcut.w - shortcut.w / 3 - 2,
                    ),
                    Ink::Accent,
                    Attribute::Bold,
                )?;
            }
            keys => {
                let help = if keys.is_some() {
                    "herdr-picker-binding"
                } else {
                    "herdr-picker-shortcut-unknown"
                };
                let lines = [t("herdr-picker-keyless"), t(help)];
                for (i, line) in lines
                    .iter()
                    .flat_map(|line| wrap(line, shortcut.w - 4))
                    .take(usize::from(shortcut.h - 2))
                    .enumerate()
                {
                    canvas.line(shortcut, shortcut.y + 1 + i as u16, &line, Ink::Muted)?;
                }
            }
        }
        let explain_row = shortcut.y + shortcut.h;
        if explain_row < p.y + p.h {
            canvas.line(
                p,
                explain_row,
                &format!(
                    "{}  azami config explain",
                    t("herdr-picker-explain-settings")
                ),
                Ink::Muted,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr_picker::{Pane, Place, Settings, product_catalog};

    #[test]
    fn focused_window_keeps_preceding_windows_when_group_headings_fit() {
        let mut popup = Popup::start(Ok(Settings::default()));
        popup.panes = [
            ("window-one", Some(("a", "Tab A"))),
            ("window-two", None),
            ("window-three", Some(("b", "Tab B"))),
            ("window-four", None),
        ]
        .into_iter()
        .map(|(name, group)| Pane {
            node: String::new(),
            id: name.into(),
            label: name.into(),
            state: PaneState::Ready,
            binding: None,
            activity: Activity::Idle,
            agent: None,
            group: group.map(|(id, name)| (id.into(), name.into())),
            place: Place::Nearby,
            source: false,
        })
        .collect();
        popup.draft.focus = 3;
        let catalog = product_catalog(Language::English).unwrap();
        let frame = |popup: &Popup, height| {
            let mut output = Vec::new();
            let mut canvas = Canvas {
                output: &mut output,
                colors: 0,
                light: false,
                selected: false,
            };
            picker(
                &mut canvas,
                Panel {
                    x: 0,
                    y: 0,
                    w: 76,
                    h: height,
                },
                popup,
                &catalog,
                &|key| label(&catalog, key),
            )
            .unwrap();
            String::from_utf8(output).unwrap()
        };

        let full = frame(&popup, 10);
        for text in [
            "Tab A",
            "Tab B",
            "window-one",
            "window-two",
            "window-three",
            "window-four",
        ] {
            assert!(full.contains(text), "missing {text}");
        }
        popup.panes[2].group = Some(("a".into(), "Renamed Tab A".into()));
        let same_tab = frame(&popup, 9);
        for name in [
            "Tab A",
            "window-one",
            "window-two",
            "window-three",
            "window-four",
        ] {
            assert!(same_tab.contains(name), "missing {name}");
        }
        assert!(!same_tab.contains("Renamed Tab A"));

        popup.panes[2].group = Some(("b".into(), "Tab B".into()));
        popup.draft.focus = 2;
        let last_row = frame(&popup, 4);
        assert!(last_row.contains("window-three"));
        assert!(!last_row.contains("Tab B"));
    }

    #[test]
    fn team_panel_takes_spare_rows_once_the_read_finishes() {
        let panes: Vec<_> = (0..15)
            .map(|i| Pane {
                node: String::new(),
                id: String::new(),
                label: String::new(),
                state: PaneState::Ready,
                binding: None,
                activity: Activity::Idle,
                agent: None,
                group: Some(((i / 10).to_string(), String::new())),
                place: Place::Nearby,
                source: false,
            })
            .collect();
        let windows = window_rows(panes.iter().enumerate());

        assert_eq!(picker_team_height(44, &windows, 1, None, true), 6);
        assert_eq!(picker_team_height(44, &windows, 1, Some(19), true), 6);
        assert_eq!(picker_team_height(44, &windows, 1, Some(19), false), 23);
        assert_eq!(picker_team_height(19, &windows, 1, Some(19), false), 6);
        assert_eq!(picker_team_height(12, &windows, 1, Some(19), false), 0);
        assert_eq!(picker_team_height(12, &windows[..2], 1, Some(2), false), 5);
    }

    #[test]
    fn team_panel_counts_only_omitted_seated_members() {
        use azami_client::{MemberStatusSeat, RunMemberOverview, RunMemberStatus};

        let popup = Popup::start(Ok(Settings::default()));
        let roster = RunMemberOverview {
            members: (1..=5)
                .map(|i| RunMemberStatus {
                    role_id: format!("role-{i}"),
                    seat: (i != 2).then(MemberStatusSeat::default).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        for (language, remainder) in [
            (Language::English, "2 more seats"),
            (Language::Japanese, "ほか 2 席"),
        ] {
            let catalog = product_catalog(language).unwrap();
            for height in [6, 7] {
                let mut output = Vec::new();
                let mut canvas = Canvas {
                    output: &mut output,
                    colors: 0,
                    light: false,
                    selected: false,
                };
                picker_team(
                    &mut canvas,
                    Panel {
                        x: 0,
                        y: 0,
                        w: 76,
                        h: height,
                    },
                    &popup,
                    None,
                    Some(&roster),
                    &catalog,
                    &|key| label(&catalog, key),
                )
                .unwrap();
                let frame = String::from_utf8(output).unwrap();
                assert!(frame.contains("role-1") && frame.contains("role-3"));
                assert!(!frame.contains("role-2"));
                assert_eq!(frame.contains(remainder), height == 6, "{frame}");
                assert_eq!(frame.contains("role-5"), height == 7, "{frame}");
            }
        }
    }
}
