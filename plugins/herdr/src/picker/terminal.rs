//! Terminal presentation of the seating picker.

use azami_plugin::input_closed;
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::{Attribute, Color, ContentStyle, Print, PrintStyledContent},
    terminal::{self, Clear, ClearType},
};
use std::{
    future::Future,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use unicode_width::UnicodeWidthStr;

use super::{Activity, PickerAgent};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Picker,
    Teams,
    Settings,
}

impl Tab {
    pub const ALL: [Self; 3] = [Self::Picker, Self::Teams, Self::Settings];

    pub fn key(self) -> &'static str {
        match self {
            Self::Picker => "herdr-picker-tab-picker",
            Self::Teams => "herdr-picker-tab-teams",
            Self::Settings => "herdr-picker-tab-settings",
        }
    }

    pub fn switch(self, back: bool) -> Self {
        let index = self as usize;
        Self::ALL[(index + if back { 2 } else { 1 }) % 3]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaneState {
    Ready,
    Pending,
    Stale,
    Unavailable,
    SessionChanged,
    RepoUnverified,
}

impl PaneState {
    pub(super) fn selection_help(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::Pending => Some("herdr-picker-first-message-help"),
            Self::Stale => Some("herdr-picker-stale-help"),
            Self::Unavailable => Some("herdr-picker-unavailable-help"),
            Self::SessionChanged => Some("herdr-picker-session-changed-help"),
            Self::RepoUnverified => Some("herdr-picker-repo-unverified-help"),
        }
    }
}

pub struct Pane<'a> {
    pub node: &'a str,
    pub id: &'a str,
    pub label: &'a str,
    pub state: PaneState,
    pub activity: Activity,
    pub agent: Option<PickerAgent>,
    pub group: Option<(&'a str, &'a str)>,
    pub source: bool,
    pub visible: bool,
    pub planned_role: Option<&'a str>,
}

pub struct Seat<'a> {
    pub run_id: &'a str,
    pub member_id: &'a str,
    pub role: &'a str,
    pub team_name: Option<&'a str>,
}

pub struct MemberPlace<'a> {
    pub node_id: &'a str,
    pub pane_id: &'a str,
    pub node_display_name: Option<&'a str>,
}

#[derive(Clone, Copy, Default)]
pub enum MemberActivity {
    Stale,
    Available(Activity),
    NotReported,
    #[default]
    Unavailable,
}

pub struct Member<'a> {
    pub role_id: &'a str,
    pub member_id: &'a str,
    pub is_coordinator: bool,
    pub seat: Option<MemberPlace<'a>>,
    pub activity: MemberActivity,
}

pub struct Team<'a> {
    pub run_id: &'a str,
    pub team_name: Option<&'a str>,
    pub seated_roles: usize,
    pub members: Option<Vec<Member<'a>>>,
    pub vacant_roles: &'a [String],
}

pub struct ListedTeam<'a> {
    pub team_id: &'a str,
    pub team_name: Option<&'a str>,
}

pub struct Teams<'a> {
    pub rows: Vec<ListedTeam<'a>>,
    pub focus: usize,
    pub has_more: bool,
    pub detail: Option<Team<'a>>,
    pub loaded: bool,
    pub loading: bool,
}

pub struct Settings<'a> {
    pub readable: bool,
    pub endpoint: Option<&'a str>,
    pub endpoint_source: Option<&'a str>,
    pub language_source: Option<&'a str>,
    pub node_registered: bool,
    pub diagnostic: Option<&'static str>,
}

pub struct Draft<'a> {
    pub focus: usize,
    pub path: &'a str,
    pub name: &'a str,
    pub roles: Option<Vec<&'a str>>,
    pub can_pick: bool,
    pub can_name_role: bool,
    pub can_review: bool,
    pub can_edit: bool,
}

pub struct Review<'a> {
    pub active: bool,
    pub title: Option<&'static str>,
    pub status: Option<&'static str>,
    pub fits: bool,
    pub scroll: usize,
    pub editing: bool,
    pub show_message: bool,
    pub render: &'a dyn Fn(usize, u16) -> Option<(Vec<String>, String)>,
}

pub struct View<'a> {
    pub tab: Tab,
    pub header: &'static str,
    pub panes: Vec<Pane<'a>>,
    pub seats: Vec<Seat<'a>>,
    pub team_index: usize,
    pub team: Option<Team<'a>>,
    pub teams: Teams<'a>,
    pub settings: Settings<'a>,
    pub draft: Draft<'a>,
    pub review: Review<'a>,
    pub enrolled: bool,
    pub loading: bool,
    pub can_close: bool,
    pub can_add: bool,
    pub planned_count: usize,
    pub message: Option<&'static str>,
    pub pane_message: Option<&'static str>,
    pub open_shortcuts: Option<&'a [String]>,
    pub directory: Option<&'a PathBuf>,
}

impl View<'_> {
    fn visible(&self) -> impl Iterator<Item = (usize, &Pane<'_>)> {
        self.panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| pane.visible)
    }
}

/// Product catalog and shared terminal styling supplied by the application.
pub struct Display<'a> {
    pub label: &'a dyn Fn(&str) -> String,
    pub count: &'a dyn Fn(&str, usize, usize) -> String,
    pub more: &'a dyn Fn(usize) -> String,
    pub language: &'static str,
    pub colors: u16,
    pub logo: &'a dyn Fn(usize, usize) -> Vec<String>,
    pub clip: fn(&str, u16) -> String,
    pub plain: fn(&str) -> String,
    pub wrap: fn(&str, u16) -> Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
    display: &'a Display<'a>,
    colors: u16,
    light: bool,
    selected: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Panel {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
}

fn cells(text: &str) -> u16 {
    u16::try_from(text.width()).unwrap_or(u16::MAX)
}

fn shorten(display: &Display<'_>, text: &str, width: u16) -> String {
    if width == 0 {
        String::new()
    } else if cells(text) > width {
        format!("{}…", (display.clip)(text, width - 1))
    } else {
        (display.plain)(text)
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
            &format!(" {} ", shorten(self.display, title, title_w)),
            Ink::Title,
            Attribute::Bold,
        )?;
        if count_w > 0 {
            self.text(
                end - count_w - 3,
                p.y,
                &format!(" {} ", shorten(self.display, count, count_w)),
                Ink::Muted,
                Attribute::Reset,
            )?;
        }
        Ok(())
    }

    fn line(&mut self, p: Panel, y: u16, text: &str, ink: Ink) -> io::Result<()> {
        self.text(
            p.x + 2,
            y,
            &shorten(self.display, text, p.w - 4),
            ink,
            Attribute::Reset,
        )
    }
}

fn header(
    canvas: &mut Canvas<'_, impl Write>,
    popup: &View<'_>,
    width: u16,
    height: u16,
    display: &Display<'_>,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let mark_height = if height >= 20 && width >= 48 { 3 } else { 1 };
    let logo = (display.logo)(13, mark_height);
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
            (Tab::Picker, _) => t(popup.header),
            (Tab::Settings, _) => t("herdr-picker-settings-context"),
            (Tab::Teams, Some(seat)) => format!(
                "{}  {} · {}",
                t("herdr-picker-current-seat"),
                seat.team_name.unwrap_or("—"),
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
            &shorten(canvas.display, &context, limit),
            Ink::Muted,
            Attribute::Reset,
        )?;
    }
    if popup.enrolled && !popup.loading {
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
        let label = shorten(canvas.display, label, width / 3);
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

fn current_machine<'a>(popup: &View<'a>) -> Option<&'a str> {
    let member = &popup.seats.get(popup.team_index)?.member_id;
    popup
        .team
        .as_ref()?
        .members
        .as_ref()?
        .iter()
        .find(|row| &row.member_id == member)?
        .seat
        .as_ref()?
        .node_display_name
        .filter(|label| !label.is_empty())
}

fn footer(
    canvas: &mut Canvas<'_, impl Write>,
    popup: &View<'_>,
    help: &str,
    tabs: &str,
    width: u16,
    y: u16,
) -> io::Result<()> {
    let draft = popup.tab == Tab::Picker && !popup.review.editing && !popup.review.active;
    const ORDER: [&str; 9] = ["←→", "↑↓", "space", "e", "↵", "d", "l", "r", "q"];
    let mut shortcuts: Vec<_> = (!popup.review.editing)
        .then_some(tabs)
        .into_iter()
        .chain(help.split("  "))
        .filter_map(|item| item.split_once(' '))
        .filter(|(key, _)| match *key {
            "m" if popup.tab == Tab::Teams => popup.teams.has_more,
            "↵" | "↑↓" if popup.tab == Tab::Teams => !popup.teams.rows.is_empty(),
            "t" => popup.seats.len() > 1 && !popup.loading,
            "d" if draft => !popup.loading && popup.can_close,
            "space" if draft => !popup.loading && popup.draft.can_pick,
            "n" if draft && !popup.seats.is_empty() => !popup.loading && popup.draft.can_name_role,
            "↵" if draft => !popup.loading && popup.draft.can_review,
            "e" if draft => !popup.loading && popup.draft.can_edit,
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

pub fn draw(
    output: &mut impl Write,
    popup: &View<'_>,
    width: u16,
    height: u16,
    display: &Display<'_>,
) -> io::Result<()> {
    let t = |key: &str| (display.label)(key);
    let mut output = io::BufWriter::new(output);
    queue!(output, Clear(ClearType::All))?;
    let mut canvas = Canvas {
        output: &mut output,
        display,
        colors: display.colors,
        light: std::env::var("COLORFGBG")
            .ok()
            .and_then(|value| value.rsplit(';').next()?.parse::<u8>().ok())
            .is_some_and(|background| matches!(background, 7 | 9..=15 | 250..=255)),
        selected: false,
    };
    if width < if popup.tab == Tab::Settings { 30 } else { 40 } || height < 8 || !popup.review.fits
    {
        if popup.review.fits {
            queue!(output, MoveTo(2, 0), Print("Azami"))?;
            return output.flush();
        }
        for (row, text) in
            (canvas.display.wrap)(&t("herdr-picker-review-resize"), width.saturating_sub(4))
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

    header(&mut canvas, popup, width, height, display, &t)?;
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
                .filter(|_| popup.review.show_message)
                .into_iter()
                .flat_map(|key| (canvas.display.wrap)(&t(key), p.w - 4))
                .take(usize::from(p.h.saturating_sub(3)).min(2))
                .collect();
            let content_height = usize::from(p.h - 2) - warning.len();
            if let Some((mut lines, help)) = (popup.review.render)(content_height, p.w - 4) {
                let title = t(popup.review.title.unwrap_or("herdr-picker-tab-picker"));
                let state = popup.review.status.map_or_else(String::new, t);
                canvas.panel(p, &title, &state)?;
                // A scrolled review keeps its leading detail in view.
                let skip = usize::from(popup.review.scroll == 0 && lines.first() == Some(&title));
                for (i, line) in lines.drain(skip..).take(content_height).enumerate() {
                    canvas.line(p, p.y + 1 + i as u16, &line, Ink::Text)?;
                }
                for (i, line) in warning.iter().enumerate() {
                    canvas.line(p, p.y + 1 + (content_height + i) as u16, line, Ink::Yellow)?;
                }
                help
            } else {
                picker(&mut canvas, p, popup, &t)?;
                t(picker_controls(popup))
            }
        }
        Tab::Teams => {
            teams(&mut canvas, p, popup, &t)?;
            t("herdr-picker-teams-help")
        }
        Tab::Settings => {
            settings(&mut canvas, p, popup, &t)?;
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

fn picker_controls(popup: &View<'_>) -> &'static str {
    if popup.seats.is_empty() {
        "herdr-picker-draft-help"
    } else if popup.can_add {
        "herdr-picker-add-help"
    } else if popup.can_close {
        "herdr-picker-close-only-help"
    } else if popup.seats.len() > 1 {
        "herdr-picker-seated-teams-help"
    } else {
        "herdr-picker-seated-help"
    }
}

pub(super) fn window_reference(index: usize) -> String {
    format!("#{}", index + 1)
}

struct WindowRow<'a> {
    index: usize,
    pane: &'a Pane<'a>,
    heading: Option<&'a str>,
}

fn window_rows<'a>(windows: impl Iterator<Item = (usize, &'a Pane<'a>)>) -> Vec<WindowRow<'a>> {
    let mut last_group = None;
    windows
        .map(|(index, pane)| {
            let heading = pane
                .group
                .and_then(|(id, name)| (last_group.replace(id) != Some(id)).then_some(name));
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
    popup: &View<'_>,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let visible = window_rows(popup.visible());
    let team = popup.seats.get(popup.team_index);
    let roster = popup.team.as_ref().and_then(|team| team.members.as_deref());
    let warning = popup.message.or(popup.pane_message).or_else(|| {
        popup
            .panes
            .get(popup.draft.focus)
            .and_then(|pane| pane.state.selection_help())
    });
    let mut notes = warning.map_or_else(Vec::new, |key| (canvas.display.wrap)(&t(key), area.w - 4));
    notes.truncate(2);
    let seated_count = roster.map(|members| {
        members
            .iter()
            .filter(|row| row.seat.as_ref().is_some())
            .count()
    });
    let lower = picker_team_height(area.h, &visible, notes.len(), seated_count, popup.loading);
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
            window.pane.group.map(|(_, name)| name)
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
    let count = if popup.loading || (!popup.enrolled && visible.is_empty()) {
        String::new()
    } else if shown == visible.len() {
        (canvas.display.count)("herdr-picker-window-count", shown, 0)
    } else {
        (canvas.display.count)("herdr-picker-window-position", visible.len(), shown)
    };
    canvas.panel(p, &t(popup.header), &count)?;

    if visible.is_empty() {
        let empty = if popup.loading {
            "herdr-picker-loading"
        } else {
            "herdr-picker-no-panes"
        };
        if warning.is_none() {
            for (i, line) in (canvas.display.wrap)(&t(empty), p.w - 4)
                .iter()
                .take(2)
                .enumerate()
            {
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
        let name_x = p.x + 6 + popup.panes.len().max(1).ilog10() as u16;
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
            let member = roster.and_then(|members| {
                members.iter().find(|member| {
                    member
                        .seat
                        .as_ref()
                        .is_some_and(|seat| seat.node_id == pane.node && seat.pane_id == pane.id)
                })
            });
            let picked = pane.planned_role;
            let (marker, activity, ink) = match (pane.state, pane.activity) {
                (PaneState::Pending, _) => ("…", "herdr-picker-identity-pending", Ink::Title),
                (PaneState::SessionChanged, _) => ("?", "herdr-picker-session-badge", Ink::Yellow),
                (PaneState::RepoUnverified, _) => ("?", "herdr-picker-repo-badge", Ink::Yellow),
                (PaneState::Stale, _) => ("?", "herdr-picker-stale", Ink::Yellow),
                (_, activity) => activity_badge(activity),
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
            canvas.text(
                p.x + 3,
                y,
                &window_reference(index),
                if picked.is_some() {
                    Ink::Yellow
                } else {
                    Ink::Muted
                },
                attr,
            )?;
            let name = if pane.label.is_empty() {
                "—"
            } else {
                pane.label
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
                &shorten(canvas.display, &name, name_room),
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
                &shorten(
                    canvas.display,
                    &format!("{marker} {}", t(activity)),
                    state_width - 2,
                ),
                ink,
            )?;
            let (role, color) = if let Some(role) = picked {
                (
                    format!("{} {role}", t("herdr-picker-add-planned")),
                    Ink::Yellow,
                )
            } else if let Some(member) = member {
                role_label(member.role_id, member.is_coordinator)
            } else if pane.source
                && let Some(seat) = team
            {
                role_label(seat.role, popup.can_close)
            } else if pane.state == PaneState::Pending {
                (String::new(), Ink::Muted)
            } else {
                (
                    t(if popup.loading {
                        "herdr-picker-roles-loading"
                    } else if roster.is_none()
                        && (team.is_some()
                            || popup.pane_message == Some("herdr-picker-read-timeout"))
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
            canvas.text(
                role_x,
                y,
                &shorten(canvas.display, &role, role_width),
                color,
                attr,
            )?;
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
        picker_team(canvas, lower_panel, popup, team, roster, t)?;
    } else if compact_draft {
        let summary = if let Some(seat) = team {
            let summary = format!(
                "{} {} · {}",
                t("herdr-picker-seat-team"),
                seat.team_name.unwrap_or("—"),
                seat.role
            );
            match seated_count {
                Some(count) if count > 1 => {
                    let remainder = (canvas.display.more)(count - 1);
                    let room = (p.w - 4).saturating_sub(cells(&remainder) + 3);
                    format!("{} · {remainder}", shorten(canvas.display, &summary, room))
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

fn picker_team(
    canvas: &mut Canvas<'_, impl Write>,
    p: Panel,
    popup: &View<'_>,
    seat: Option<&Seat<'_>>,
    roster: Option<&[Member<'_>]>,
    t: &impl Fn(&str) -> String,
) -> io::Result<()> {
    let title = if let Some(seat) = seat {
        format!(
            "{} {} · {}",
            t("herdr-picker-seat-team"),
            seat.team_name.unwrap_or("—"),
            seat.role
        )
    } else {
        t("herdr-picker-current-team")
    };
    let count = popup.team.as_ref().map_or_else(String::new, |team| {
        let seats = (canvas.display.count)("herdr-picker-seat-count", team.seated_roles, 0);
        let planned = popup.planned_count;
        if planned == 0 {
            seats
        } else {
            format!(
                "{seats} · {}",
                (canvas.display.count)("herdr-picker-planned-count", planned, 0)
            )
        }
    });
    canvas.panel(p, &title, &count)?;
    if let Some(members) = roster {
        let member = seat.map(|seat| seat.member_id);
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
        let seats = members.iter().filter(|row| row.seat.as_ref().is_some());
        let count = seats.clone().count();
        let shown = if count > capacity {
            capacity.saturating_sub(1)
        } else {
            count
        };
        for (i, row) in seats.take(shown).enumerate() {
            let (role, ink) = role_label(row.role_id, row.is_coordinator);
            let y = p.y + 2 + i as u16;
            let role = if member == Some(row.member_id) {
                format!("{role} ({})", t("herdr-picker-self"))
            } else {
                role
            };
            canvas.text(
                p.x + 2,
                y,
                &shorten(canvas.display, &role, p.w / 2 - 3),
                ink,
                Attribute::Bold,
            )?;
            let name = row
                .seat
                .as_ref()
                .and_then(|seat| {
                    popup
                        .panes
                        .iter()
                        .find(|pane| pane.node == seat.node_id && pane.id == seat.pane_id)
                })
                .map_or("—", |pane| pane.label);
            canvas.text(
                x,
                y,
                &shorten(canvas.display, name, p.w / 2 - 2),
                Ink::Text,
                Attribute::Reset,
            )?;
        }
        if count > shown {
            let more = (canvas.display.more)(count - shown);
            canvas.line(p, p.y + p.h - 2, &more, Ink::Muted)?;
        }
    } else if popup.loading
        || seat.is_some()
        || popup.pane_message == Some("herdr-picker-read-timeout")
    {
        let key = if popup.loading {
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
        if let Some(formation) = &popup.draft.roles {
            let roles = formation.join(" · ");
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
    popup: &View<'_>,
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
        (canvas.display.count)("herdr-picker-count", teams.rows.len(), 0)
    } else {
        String::new()
    };
    canvas.panel(list, &t("herdr-picker-active-teams"), &count)?;
    let warning: Vec<_> = popup
        .message
        .into_iter()
        .flat_map(|key| (canvas.display.wrap)(&t(key), list.w - 4))
        .take(usize::from(list.h - 2).min(2))
        .collect();
    if teams.rows.is_empty() && warning.is_empty() {
        let key = match (teams.loaded, teams.loading) {
            (true, _) => "herdr-picker-empty-teams",
            (_, true) => "herdr-picker-reading-teams",
            _ => "herdr-picker-teams-unavailable",
        };
        for (i, text) in (canvas.display.wrap)(&t(key), list.w - 4)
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
        let name = team.team_name.unwrap_or(team.team_id);
        let title = if popup.seats.iter().any(|seat| seat.run_id == team.team_id) {
            format!("{name} ({})", t("herdr-picker-own-team"))
        } else {
            name.to_owned()
        };
        canvas.text(
            list.x + 5,
            y,
            &shorten(canvas.display, &title, list.w - 7),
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
        let count = (canvas.display.count)("herdr-picker-seat-count", status.seated_roles, 0);
        canvas.panel(d, status.team_name.unwrap_or(status.run_id), &count)?;
        let state_x = d.x + d.w / 2;
        if d.h >= 4 {
            let state = if status
                .members
                .iter()
                .flatten()
                .any(|member| matches!(member.activity, MemberActivity::NotReported))
            {
                "herdr-picker-team-state-unavailable"
            } else {
                "herdr-picker-state"
            };
            canvas.line(d, d.y + 1, &t("herdr-picker-roles"), Ink::Muted)?;
            canvas.text(
                state_x,
                d.y + 1,
                &shorten(canvas.display, &t(state), d.w / 2 - 2),
                Ink::Muted,
                Attribute::Reset,
            )?;
        }
        let roles = status
            .members
            .iter()
            .flatten()
            .map(|member| {
                let state = match member.activity {
                    MemberActivity::Stale => Some(("?", "herdr-picker-stale", Ink::Yellow)),
                    MemberActivity::Available(activity) => Some(activity_badge(activity)),
                    MemberActivity::Unavailable => {
                        Some(("?", "herdr-picker-unavailable", Ink::Muted))
                    }
                    MemberActivity::NotReported => None,
                };
                (role_label(member.role_id, member.is_coordinator), state)
            })
            .chain(status.vacant_roles.iter().map(|role| {
                (
                    (role.clone(), Ink::Muted),
                    Some(("○", "herdr-picker-vacant", Ink::Green)),
                )
            }));
        for (i, ((role, ink), state)) in roles.take(usize::from(d.h.saturating_sub(3))).enumerate()
        {
            let y = d.y + 2 + i as u16;
            canvas.text(
                d.x + 2,
                y,
                &shorten(canvas.display, &role, d.w / 2 - 3),
                ink,
                Attribute::Bold,
            )?;
            if let Some((marker, state, state_ink)) = state {
                canvas.text(
                    state_x,
                    y,
                    &shorten(
                        canvas.display,
                        &format!("{marker} {}", t(state)),
                        d.w / 2 - 2,
                    ),
                    state_ink,
                    Attribute::Reset,
                )?;
            }
        }
    }
    Ok(())
}

fn settings(
    canvas: &mut Canvas<'_, impl Write>,
    p: Panel,
    popup: &View<'_>,
    t: &impl Fn(&str) -> String,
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
            &shorten(canvas.display, &t(key), first.w / 3 - 2),
            Ink::Muted,
            Attribute::Bold,
        )?;
    }
    let mut rows = Vec::new();
    let settings = &popup.settings;
    if settings.readable {
        let lang = t(canvas.display.language);
        rows.push((
            t("herdr-picker-endpoint"),
            settings.endpoint.unwrap_or("—").to_owned(),
            settings.endpoint_source.unwrap_or("azami config show"),
        ));
        rows.push((
            t("herdr-picker-language"),
            if canvas.colors == 0 {
                format!("[{lang}]")
            } else {
                lang
            },
            settings.language_source.unwrap_or("azami config show"),
        ));
        if settings.node_registered {
            rows.push((t("herdr-picker-authority"), t("herdr-picker-node"), ""));
        }
    }
    let diagnostic = settings.diagnostic;
    let diagnostic_lines: Vec<_> = diagnostic
        .into_iter()
        .flat_map(|key| (canvas.display.wrap)(&t(key), first.w - 4))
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
            canvas.text(
                x,
                y,
                &shorten(canvas.display, text, first.w / 3 - 2),
                ink,
                attr,
            )?;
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
        match popup.open_shortcuts {
            Some(keys) if !keys.is_empty() => {
                canvas.text(
                    shortcut.x + 2,
                    shortcut.y + 1,
                    &shorten(canvas.display, &t("herdr-picker-open"), shortcut.w / 3 - 2),
                    Ink::Muted,
                    Attribute::Reset,
                )?;
                canvas.text(
                    value_x,
                    shortcut.y + 1,
                    &shorten(
                        canvas.display,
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
                    .flat_map(|line| (canvas.display.wrap)(line, shortcut.w - 4))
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
                &format!("{}  azami config show", t("herdr-picker-explain-settings")),
                Ink::Muted,
            )?;
        }
    }
    Ok(())
}

/// Operations needed by the terminal loop. The application owns the reviewed
/// write, its credentials and its Command ID.
pub trait Session {
    fn idle(&mut self) {}
    fn draw(&self, output: &mut impl Write, width: u16, height: u16) -> io::Result<()>;
    fn loading(&self) -> bool;
    fn apply_read(&mut self) -> impl Future<Output = ()>;
    fn confirm_fits(&self, width: u16, height: u16) -> bool;
    fn key(&mut self, key: KeyCode) -> impl Future<Output = bool>;
}

pub async fn run(output: &mut impl Write, session: &mut impl Session) -> io::Result<()> {
    'redraw: loop {
        let (width, height) = terminal::size()?;
        session.draw(output, width, height)?;
        loop {
            if input_closed(io::stdin())? {
                return Ok(());
            }
            session.idle();
            let loading = session.loading();
            if event::poll(Duration::from_millis(if loading { 1 } else { 250 }))? {
                break;
            }
            if loading
                && tokio::time::timeout(Duration::from_millis(35), session.apply_read())
                    .await
                    .is_ok()
            {
                continue 'redraw;
            }
        }
        if input_closed(io::stdin())? {
            return Ok(());
        }
        if let Event::Key(key) = event::read()? {
            if input_closed(io::stdin())? {
                return Ok(());
            }
            if matches!(key.kind, KeyEventKind::Release) {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                if key.code == KeyCode::Char('c') {
                    return Ok(());
                }
                continue;
            }
            if matches!(key.code, KeyCode::Char('c' | 'C')) {
                let (current_width, current_height) = terminal::size()?;
                if !session.confirm_fits(width, height)
                    || !session.confirm_fits(current_width, current_height)
                {
                    continue;
                }
            }
            if !session.key(key.code).await {
                return Ok(());
            }
        }
    }
}

fn activity_badge(activity: Activity) -> (&'static str, &'static str, Ink) {
    match activity {
        Activity::Idle => ("○", "herdr-picker-activity-idle", Ink::Green),
        Activity::Working => ("▶", "herdr-picker-activity-working", Ink::Blue),
        Activity::Blocked => ("△", "herdr-picker-blocked-badge", Ink::Yellow),
        Activity::Done => ("✓", "herdr-picker-activity-done", Ink::Green),
        Activity::Unknown => ("?", "herdr-picker-activity-unknown", Ink::Muted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane<'a>(name: &'a str, group: Option<(&'a str, &'a str)>) -> Pane<'a> {
        Pane {
            node: "",
            id: name,
            label: name,
            state: PaneState::Ready,
            activity: Activity::Idle,
            agent: None,
            group,
            source: false,
            visible: true,
            planned_role: None,
        }
    }

    fn empty_view() -> View<'static> {
        View {
            tab: Tab::Picker,
            header: "Windows",
            panes: Vec::new(),
            seats: Vec::new(),
            team_index: 0,
            team: None,
            teams: Teams {
                rows: Vec::new(),
                focus: 0,
                has_more: false,
                detail: None,
                loaded: false,
                loading: false,
            },
            settings: Settings {
                readable: false,
                endpoint: None,
                endpoint_source: None,
                language_source: None,
                node_registered: false,
                diagnostic: None,
            },
            draft: Draft {
                focus: 0,
                path: "",
                name: "",
                roles: None,
                can_pick: false,
                can_name_role: false,
                can_review: false,
                can_edit: false,
            },
            review: Review {
                active: false,
                title: None,
                status: None,
                fits: true,
                scroll: 0,
                editing: false,
                show_message: true,
                render: &|_, _| None,
            },
            enrolled: false,
            loading: false,
            can_close: false,
            can_add: false,
            planned_count: 0,
            message: None,
            pane_message: None,
            open_shortcuts: None,
            directory: None,
        }
    }

    fn panel_frame(
        more: &dyn Fn(usize) -> String,
        size: (u16, u16),
        draw_panel: impl FnOnce(&mut Canvas<'_, Vec<u8>>, Panel) -> io::Result<()>,
    ) -> String {
        let display = Display {
            label: &str::to_owned,
            count: &|_, count, _| count.to_string(),
            more,
            language: "",
            colors: 0,
            logo: &|_, _| Vec::new(),
            clip: |text, width| text.chars().take(usize::from(width)).collect(),
            plain: str::to_owned,
            wrap: |text, _| vec![text.to_owned()],
        };
        let mut output = Vec::new();
        let mut canvas = Canvas {
            output: &mut output,
            display: &display,
            colors: 0,
            light: false,
            selected: false,
        };
        draw_panel(
            &mut canvas,
            Panel {
                x: 0,
                y: 0,
                w: size.0,
                h: size.1,
            },
        )
        .unwrap();
        String::from_utf8(output).unwrap()
    }

    #[test]
    fn narrow_window_list_matches_the_references_in_addition_review() {
        use crate::picker::modal::{Modal, Placement, Text};

        let mut popup = empty_view();
        popup.panes = vec![
            pane("Same window name", None),
            pane("Same window name", None),
        ];
        let list = panel_frame(&|count| count.to_string(), (40, 12), |canvas, area| {
            picker(canvas, area, &popup, &str::to_owned)
        });
        let modal = Modal::Add {
            seats: (0..2)
                .map(|index| {
                    (
                        "reviewer",
                        Placement {
                            node: "long-machine-id-with-common-end",
                            pane: "long-pane-id-with-common-end",
                            label: "Same window name",
                            row: Some(index),
                        },
                    )
                })
                .collect(),
            failure_message: None,
            next_commands: Vec::new(),
            preview: None,
            attempted: false,
        };
        let (rows, _) = modal.render(
            &Text {
                label: &str::to_owned,
                plain: str::to_owned,
                wrap: |text, _| vec![text.into()],
            },
            10,
            32,
            0,
        );
        for index in 0..2 {
            let reference = window_reference(index);
            assert!(list.contains(&reference), "{list}");
            assert!(
                rows.iter().any(|row| row.starts_with(&reference)),
                "{rows:?}"
            );
        }
    }

    #[test]
    fn completed_turn_has_its_own_activity_badge() {
        let (marker, label, _) = activity_badge(Activity::observed(Some("done")));
        assert_eq!((marker, label), ("✓", "herdr-picker-activity-done"));
        let (marker, label, _) = activity_badge(Activity::observed(Some("idle")));
        assert_eq!((marker, label), ("○", "herdr-picker-activity-idle"));
        let (marker, label, _) = activity_badge(Activity::observed(Some("unreported")));
        assert_eq!((marker, label), ("?", "herdr-picker-activity-unknown"));
    }

    #[test]
    fn focused_window_keeps_preceding_windows_when_group_headings_fit() {
        let mut popup = empty_view();
        popup.panes = vec![
            pane("window-one", Some(("a", "Tab A"))),
            pane("window-two", None),
            pane("window-three", Some(("b", "Tab B"))),
            pane("window-four", None),
        ];
        popup.draft.focus = 3;
        let frame = |popup: &View<'_>, height| {
            panel_frame(&|_| String::new(), (76, height), |canvas, panel| {
                picker(canvas, panel, popup, &str::to_owned)
            })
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

        popup.panes[2].group = Some(("a", "Renamed Tab A"));
        let same_tab = frame(&popup, 9);
        for text in [
            "Tab A",
            "window-one",
            "window-two",
            "window-three",
            "window-four",
        ] {
            assert!(same_tab.contains(text), "missing {text}");
        }
        assert!(!same_tab.contains("Renamed Tab A"));

        popup.panes[2].group = Some(("b", "Tab B"));
        popup.draft.focus = 2;
        let last_row = frame(&popup, 4);
        assert!(last_row.contains("window-three"));
        assert!(!last_row.contains("Tab B"));
    }

    #[test]
    fn ready_is_shown_only_when_the_role_keys_are_enabled() {
        let mut popup = empty_view();
        popup.panes.push(pane("candidate", None));
        popup.team = Some(Team {
            run_id: "team",
            team_name: None,
            seated_roles: 1,
            members: Some(Vec::new()),
            vacant_roles: &[],
        });
        popup.seats.push(Seat {
            run_id: "team",
            member_id: "lead",
            role: "lead",
            team_name: None,
        });
        popup.draft.can_name_role = true;
        for (loading, expected) in [(true, "Loading"), (false, "Ready")] {
            popup.loading = loading;
            let frame = panel_frame(&|_| String::new(), (100, 18), |canvas, panel| {
                picker(canvas, panel, &popup, &|key| {
                    match key {
                        "herdr-picker-roles-loading" => "Loading",
                        "herdr-picker-ready" => "Ready",
                        _ => "",
                    }
                    .to_owned()
                })
            });
            assert!(frame.contains(expected), "{frame}");
            assert_eq!(frame.contains("Ready"), !loading, "{frame}");
        }
    }

    #[test]
    fn team_panel_takes_spare_rows_once_the_read_finishes() {
        let panes: Vec<_> = (0..15)
            .map(|i| pane("", Some((if i < 10 { "a" } else { "b" }, ""))))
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
        let popup = empty_view();
        let members: Vec<_> = ["role-1", "role-2", "role-3", "role-4", "role-5"]
            .into_iter()
            .map(|role| Member {
                role_id: role,
                member_id: role,
                is_coordinator: false,
                seat: (role != "role-2").then_some(MemberPlace {
                    node_id: "",
                    pane_id: "",
                    node_display_name: None,
                }),
                activity: MemberActivity::Unavailable,
            })
            .collect();
        for more in [
            (|count| format!("{count} more seats")) as fn(usize) -> String,
            |count| format!("ほか {count} 席"),
        ] {
            for height in [6, 7] {
                let frame = panel_frame(&more, (76, height), |canvas, panel| {
                    picker_team(canvas, panel, &popup, None, Some(&members), &str::to_owned)
                });
                assert!(frame.contains("role-1") && frame.contains("role-3"));
                assert!(!frame.contains("role-2"));
                assert_eq!(frame.contains(&more(2)), height == 6, "{frame}");
                assert_eq!(frame.contains("role-5"), height == 7, "{frame}");
            }
        }
    }
}
